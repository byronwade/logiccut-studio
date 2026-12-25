//! Cut a piece out of a recording without re-encoding, and prove its frames and samples are the original ones.
use crate::{
    ff,
    probe::{self, extension, Media, Picture, Ratio},
    Result,
};
use std::path::Path;

pub struct Cut {
    /// Take this from a time in the original, counted from its start, to find it in the piece.
    pub shift: f64,
    pub duration: f64,
    pub frames: Option<usize>,
    pub timecode: Option<String>,
    pub sound: Vec<probe::Sound>,
}

/// Why a file has to be kept whole, or None if it can be cut.
pub fn obstacle(file: &Path, media: &Media) -> Option<String> {
    let kind = extension(file);
    let why = if matches!(kind.as_str(), "mkv" | "webm") {
        // Its clock is too coarse for sound, so a cut can come out a few samples early or late.
        "Matroska files keep time only to the millisecond, so a cut could shift the sound. An MP4 or MOV copy can be trimmed"
    } else if !matches!(kind.as_str(), "mp4" | "mov" | "m4v" | "wav") {
        "This file type is kept whole"
    } else if media.other > 0 {
        "It holds extra tracks, such as camera data or subtitles, that a cut could damage"
    } else if kind == "wav" && ["time_reference", "timecode"].iter().any(|t| probe::tag(&media.tags, t).is_some()) {
        "It carries a recorder timecode that a cut would make wrong"
    } else {
        return None;
    };
    Some(why.into())
}

/// Keyframe times of the picture, in its own ticks. Empty for sound.
pub fn keyframes(file: &Path, media: &Media) -> Result<Vec<i64>> {
    let Some(p) = &media.picture else { return Ok(vec![]) };
    let mut keys: Vec<i64> = probe::packets(file, p.index)?.into_iter().filter(|k| k.1 && !k.2).map(|k| k.0).collect();
    keys.sort_unstable();
    Ok(keys)
}

/// Ticks in another clock, if they land on it exactly.
fn exact(ticks: i64, from: Ratio, to: Ratio) -> Option<i64> {
    let (top, bottom) = (ticks as i128 * from.0 as i128 * to.1 as i128, from.1 as i128 * to.0 as i128);
    (top % bottom == 0).then(|| (top / bottom) as i64)
}

fn pictures(file: &Path, p: &Picture, seek: f64, from: i64, to: i64, threads: usize) -> Result<Vec<(i64, String)>> {
    let out = crate::ff::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-noautorotate", "-threads", &threads.to_string(), "-copyts", "-noaccurate_seek", "-ss", &format!("{:.6}", seek.max(0.))])
        .args(["-protocol_whitelist", "file,pipe", "-i"]).arg(file)
        .args(["-map", &format!("0:{}", p.index), "-vf", &format!("trim=start_pts={from}:end_pts={}", to + 1)])
        .args(["-fps_mode", "passthrough", "-enc_time_base", "demux", "-f", "framehash", "-hash", "murmur3", "-"])
        .output().map_err(ff::missing)?;
    if !out.status.success() {
        return Err("The cut could not be compared with the original".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let mut parts = l.split(',').map(str::trim);
        Some((parts.nth(2)?.parse().ok()?, parts.next_back()?.to_owned()))
    }).collect())
}

fn samples(file: &Path, track: usize, seek: f64, from: i64, to: i64) -> Result<String> {
    let out = ff::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-copyts", "-noaccurate_seek", "-ss", &format!("{:.6}", seek.max(0.))])
        .args(["-protocol_whitelist", "file,pipe", "-i"]).arg(file)
        .args(["-map", &format!("0:a:{track}"), "-af", &format!("atrim=start_pts={from}:end_pts={to}"), "-f", "hash", "-hash", "murmur3", "-"])
        .output().map_err(ff::missing)?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Write the part from `from` to `to` seconds to a new file. An error means the caller should copy the whole file.
pub fn cut(source: &Path, media: &Media, keys: &[i64], (from, to): (f64, f64), out: &Path, threads: usize) -> Result<Cut> {
    let (from, to) = (media.start + from, media.start + to);
    // Sound decoders need a little run-up before their output is exact.
    let latest = from - 0.1;
    let begin = if let Some(p) = &media.picture {
        // Both picture and sound must move by a whole number of their own ticks, or one would drift by a fraction.
        let fits = |k: &i64| media.sound.iter().all(|a| exact(*k, p.base, a.base).is_some() && exact(*k, p.base, Ratio(1, a.rate.max(1) as i64)).is_some());
        let before: Vec<i64> = keys.iter().copied().filter(|k| *k as f64 * p.base.value() <= latest).collect();
        match before.iter().rev().find(|k| fits(k)) {
            Some(k) if latest - *k as f64 * p.base.value() < 60. => Some((*k as f64 * p.base.value(), Some(*k))),
            Some(_) => return Err("Its keyframes do not line up with its sound".into()),
            None if before.is_empty() || before.len() == 1 => None,
            None => return Err("Its keyframes do not line up with its sound".into()),
        }
    } else {
        Some((latest.floor(), None)).filter(|b| b.0 > media.start)
    };
    let begin = begin.filter(|b| b.0 > media.start);
    let code = media.picture.as_ref().and_then(|p| p.timecode.clone());
    let timecode = match (&media.picture, &code, begin) {
        (Some(p), Some(code), Some((_, Some(key)))) => {
            let frames = exact(key, p.base, Ratio(p.rate.1, p.rate.0)).filter(|_| p.steady).zip(exact((media.start / p.base.value()).round() as i64, p.base, Ratio(p.rate.1, p.rate.0)));
            Some(frames.and_then(|(k, zero)| probe::move_timecode(code, p.rate, k - zero)).ok_or("Its timecode could not be moved")?)
        }
        _ => code,
    };
    let clock = media.picture.as_ref().map_or(1000, |p| p.base.1).max(1);
    let clock = media.sound.iter().fold(clock, |all, a| {
        let (mut x, mut y) = (all, a.base.1);
        while y != 0 {
            (x, y) = (y, x % y);
        }
        all / x * a.base.1
    });
    let start = begin.map_or(media.start, |b| b.0);
    probe::ffmpeg(threads, |c| {
        if begin.is_some() {
            c.args(["-ss", &format!("{:.6}", start - media.start)]);
        }
        ff::input(c, source);
        c.args(["-t", &format!("{:.6}", to - start + 1.)]);
        if let Some(p) = &media.picture {
            c.args(["-map", &format!("0:{}", p.index)]);
        }
        c.args(["-map", "0:a?", "-c", "copy", "-map_chapters", "-1"]);
        if matches!(extension(out).as_str(), "mp4" | "mov" | "m4v") {
            c.args(["-movflags", "+faststart+use_metadata_tags"]);
            // Offsets between tracks are stored in this clock, so it has to hold both exactly.
            if clock < i32::MAX as i64 {
                c.args(["-movie_timescale", &clock.to_string()]);
            }
        }
        if extension(out) == "wav" {
            c.args(["-rf64", "auto"]);
        }
        if let Some(t) = &timecode {
            c.args(["-metadata", &format!("timecode={t}"), "-metadata:s:v:0", &format!("timecode={t}")]);
            if matches!(extension(out).as_str(), "mp4" | "mov" | "m4v") {
                c.args(["-timecode", t]);
            }
        }
        c.arg(out);
    }, |_| {})?;

    let made = probe::read(out)?;
    if made.sound.len() != media.sound.len() || made.picture.is_some() != media.picture.is_some() {
        return Err("The cut lost a track".into());
    }
    let (mut shift, mut frames) = (None, None);
    if let (Some(a), Some(b)) = (&media.picture, &made.picture) {
        let same = |p: &Picture| (p.codec.clone(), p.width, p.height, p.rotation, p.pixels.clone(), p.matrix.clone(), p.transfer.clone(), p.range.clone());
        if same(a) != same(b) || (a.sar - b.sar).abs() > 1e-6 || a.base != b.base || b.timecode != timecode {
            return Err("The cut changed how the picture is described".into());
        }
        let packets = probe::packets(out, b.index)?;
        let zero = packets.iter().filter(|p| p.1 && !p.2).map(|p| p.0).min().ok_or("The cut has no picture")?;
        let old = begin.and_then(|b| b.1).or(keys.first().copied()).ok_or("The cut has no picture")?;
        let moved = old - zero;
        let (lo, hi) = ((from / a.base.value()).floor() as i64, (to / a.base.value()).ceil() as i64);
        let want = pictures(source, a, start - media.start, lo, hi, threads)?;
        let got = pictures(out, b, 0., lo - moved, hi - moved, threads)?;
        if want.is_empty() || want.len() != got.len() || want.iter().zip(&got).any(|(w, g)| w.0 - moved != g.0 || w.1 != g.1) {
            return Err("The cut did not match the original frame for frame".into());
        }
        shift = Some((moved, a.base));
        frames = Some(packets.iter().filter(|p| !p.2).count());
    }
    for (n, a) in media.sound.iter().enumerate() {
        let base = Ratio(1, a.rate.max(1) as i64);
        let moved = match shift {
            Some((ticks, from)) => exact(ticks, from, base).ok_or("The cut moved its sound by part of a sample")?,
            None => {
                let first = |file: &Path, index| Ok::<_, String>(probe::packets(file, index)?.iter().map(|p| p.0).min().unwrap_or(0));
                if begin.is_some() { (start * a.rate as f64).round() as i64 - first(out, made.sound[n].index)? } else { 0 }
            }
        };
        shift = shift.or(Some((moved, base)));
        let (lo, hi) = ((from * a.rate as f64).floor() as i64, (to * a.rate as f64).ceil() as i64);
        let want = samples(source, n, start - media.start, lo, hi)?;
        if want.is_empty() || want != samples(out, n, 0., lo - moved, hi - moved)? {
            return Err("The cut did not match the original sound sample for sample".into());
        }
    }
    let (ticks, base) = shift.ok_or("The cut is empty")?;
    let absolute = ticks as f64 * base.0 as f64 / base.1 as f64;
    Ok(Cut { shift: absolute - media.start + made.start, duration: made.duration, frames, timecode, sound: made.sound })
}
