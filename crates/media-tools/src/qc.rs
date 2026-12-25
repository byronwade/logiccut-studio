//! Flag technical faults with their times: black, frozen, silent, clipped, damaged or missing.
use crate::{ff, local_path, number, round, stated_sound, Originals, Result};
use serde_json::{json, Value};
use std::{io::{BufReader, Read}, path::Path, process::Stdio};

fn flag(kind: &str, start: f64, end: f64) -> Value {
    json!({"type": kind, "start": round(start), "end": round(end)})
}

fn after(line: &str, key: &str) -> Option<f64> {
    line.split_once(key)?.1.trim_start().split(|c: char| c.is_whitespace() || c == '|').next()?.parse().ok()
}

/// FFmpeg starts each line with who is speaking, if anyone, and then the level. Names and
/// titles inside the message can hold any text, so only that start is trusted.
fn parts(line: &str) -> (&str, &str, &str) {
    let (mut who, mut rest) = ("", line);
    while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once("] ")) {
        if !tag.contains(" @ ") {
            return (who, tag, tail);
        }
        (who, rest) = (tag, tail);
    }
    (who, "", rest)
}

/// An optional yes or no. Anything else is an error.
fn switch(config: &Value, key: &str) -> Result<bool> {
    match &config[key] {
        Value::Null => Ok(false),
        Value::Bool(on) => Ok(*on),
        _ => Err(format!("{key} must be true or false")),
    }
}

struct Sound {
    seconds: f64,
    clipped: Vec<(f64, f64, u64)>,
    silent: Vec<(f64, f64)>,
}

/// Read one track as it is, every channel at its own rate, since resampling moves the peaks.
/// Clipping is a flat top that the wave runs into at full scale, or a decoded sample beyond
/// it. The round top of a clean low tone is also nearly flat, but the wave slows down first.
fn listen(file: &Path, track: usize, quiet: f64, level: f64) -> Result<Sound> {
    let mut c = ff::command("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-v", "error"]);
    ff::input(&mut c, file);
    c.args(["-map", &format!("0:a:{track}"), "-af", "aresample=async=1:first_pts=0"]);
    // This small format starts with the rate and the number of channels.
    c.args(["-c:a", "pcm_f32be", "-f", "au", "-"]).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = c.spawn().map_err(ff::missing)?;
    let mut pipe = BufReader::with_capacity(1 << 16, child.stdout.take().unwrap());
    let mut sound = Sound { seconds: 0., clipped: Vec::new(), silent: Vec::new() };
    let mut head = [0u8; 24];
    if pipe.read_exact(&mut head).is_err() {
        child.wait().map_err(|e| e.to_string())?;
        return Ok(sound); // Nothing could be decoded. The main check reports why.
    }
    let field = |i: usize| u32::from_be_bytes(head[i..i + 4].try_into().unwrap()) as usize;
    let (start, rate, channels) = (field(4), field(16) as f64, field(20));
    if &head[..4] != b".snd" || start < 24 || channels == 0 || rate == 0. {
        return Err("Cannot read this sound".into());
    }
    std::io::copy(&mut pipe.by_ref().take(start as u64 - 24), &mut std::io::sink()).map_err(|e| e.to_string())?;
    let floor = 10f32.powf(level as f32 / 20.);
    let (mut last, mut into, mut run) = (vec![0f32; channels], vec![[0f32; 2]; channels], vec![0usize; channels]);
    let (mut frame, mut at, mut hush) = (vec![0u8; channels * 4], 0u64, None);
    let mut end_hush = |from: Option<u64>, to: u64| {
        sound.silent.extend(from.map(|a| (a as f64 / rate, to as f64 / rate)).filter(|s| s.1 - s.0 >= quiet));
    };
    while pipe.read_exact(&mut frame).is_ok() {
        let mut loud = false;
        for (ch, bytes) in frame.chunks_exact(4).enumerate() {
            let x = f32::from_be_bytes(bytes.try_into().unwrap());
            loud |= x.abs() > floor;
            let step = (x - last[ch]).abs();
            if x.abs() >= 0.999 && step < 4e-5 {
                run[ch] += 1;
            } else {
                (run[ch], into[ch]) = (0, [into[ch][1], step]);
            }
            last[ch] = x;
            if (run[ch] >= 3 && into[ch][0].max(into[ch][1]) > 1.5e-4) || x.abs() > 1.0001 {
                let t = at as f64 / rate;
                match sound.clipped.last_mut() {
                    Some(s) if t - s.1 < 0.25 => (s.1, s.2) = (t, s.2 + 1),
                    _ => sound.clipped.push((t, t, 1)),
                }
            }
        }
        if loud {
            end_hush(hush.take(), at);
        } else {
            hush.get_or_insert(at);
        }
        at += 1;
    }
    end_hush(hush, at);
    child.wait().map_err(|e| e.to_string())?;
    sound.seconds = at as f64 / rate;
    Ok(sound)
}

fn check(file: &Path, config: &Value) -> Result<Value> {
    let black = number(config, "black_seconds", 0.08, 0.02, 60.)?;
    let freeze = number(config, "freeze_seconds", 2., 0.1, 600.)?;
    let quiet = number(config, "silence_seconds", 1., 0.05, 600.)?;
    let level = number(config, "silence_db", -60., -90., -20.)?;
    let (want_video, want_audio) = (switch(config, "expect_video")?, switch(config, "expect_audio")?);
    if !file.is_file() {
        return Ok(json!({"file": file, "flags": [{"type": "missing_media"}]}));
    }
    let info = match ff::probe(file) {
        Ok(info) => info,
        Err(e) if e.starts_with("FFmpeg is not") => return Err(e),
        Err(e) => return Ok(json!({"file": file, "flags": [{"type": "unreadable_media", "detail": e}]})),
    };
    let mut flags = Vec::new();
    for (kind, wanted, found) in [("video", want_video, info.video.is_some()), ("audio", want_audio, !info.audio.is_empty())] {
        if wanted && !found {
            flags.push(json!({"type": format!("missing_{kind}")}));
        }
    }
    let mut c = ff::command("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "level+info", "-threads", "4"]);
    ff::input(&mut c, file);
    if info.video.is_some() {
        c.args(["-map", "0:V:0", "-vf", &format!("blackdetect=d={black}:pix_th=0.06:pic_th=0.98,freezedetect=n=-50dB:d={freeze}")]);
    }
    for i in 0..info.audio.len() {
        c.args(["-map", &format!("0:a:{i}")]);
    }
    c.args(["-f", "null", "-"]);
    let out = c.output().map_err(ff::missing)?;
    let log = String::from_utf8_lossy(&out.stderr);
    if let Err(e) = ff::read_to_the_end(file, &log) {
        return Ok(json!({"file": file, "flags": [{"type": "unreadable_media", "detail": e}]}));
    }
    let (mut frozen, mut blacks, mut freezes, mut faults) = (None, Vec::new(), Vec::new(), Vec::new());
    for line in log.lines() {
        let (who, rank, message) = parts(line);
        if matches!(rank, "error" | "fatal" | "panic") {
            faults.push(line);
        } else if who.contains("blackdetect") {
            blacks.extend(after(message, "black_start:").zip(after(message, "black_end:")));
        } else if who.contains("freezedetect") {
            frozen = after(message, "freeze_start:").or(frozen);
            if let Some(b) = after(message, "freeze_end:") {
                freezes.extend(frozen.take().map(|a| (a, b)));
            }
        }
    }
    freezes.extend(frozen.map(|a| (a, info.duration)));
    // A held black screen is one fault, not two.
    freezes.retain(|f| !blacks.iter().any(|b| b.0 <= f.0 + 0.1 && b.1 >= f.1 - 0.1));
    for (kind, list) in [("black", blacks), ("frozen", freezes)] {
        flags.extend(list.into_iter().map(|(a, b)| flag(kind, a, b)));
    }
    for i in 0..info.audio.len() {
        let sound = listen(file, i, quiet, level)?;
        let mut found: Vec<Value> = sound.silent.iter().map(|s| flag("silence", s.0, s.1)).collect();
        found.extend(sound.clipped.iter().map(|s| {
            let mut f = flag("clipping", s.0, s.1);
            f["samples"] = json!(s.2);
            f
        }));
        if let Some(stated) = stated_sound(&info, i, &log).filter(|s| s - sound.seconds > 0.5) {
            found.push(json!({"type": "cut_short", "stated_seconds": round(stated), "read_seconds": round(sound.seconds)}));
        }
        flags.extend(found.into_iter().map(|mut f| { f["audio_track"] = json!(i); f }));
    }
    if !faults.is_empty() || !out.status.success() {
        flags.push(json!({"type": "damaged_media", "errors": faults.len(), "detail": faults.first()}));
    }
    for (i, audio) in info.audio.iter().enumerate() {
        if let (Some(v), Some(a)) = (info.video.filter(|v| *v > 0.), audio) {
            if (v - a).abs() > 0.5 {
                flags.push(json!({"type": "length_mismatch", "audio_track": i, "video_seconds": round(v), "audio_seconds": round(*a)}));
            }
        }
    }
    Ok(json!({"file": file, "duration": round(info.duration), "flags": flags}))
}

pub fn run(_output: &Path, config: &Value) -> Result<Value> {
    let files = match &config["files"] {
        Value::Array(list) if !list.is_empty() => list.clone(),
        _ => vec![config["file"].clone()],
    };
    let files = files.iter().map(local_path).collect::<Result<Vec<_>>>()?;
    let originals = Originals::of(&files);
    let reports = files.iter().map(|f| check(f, config)).collect::<Result<Vec<_>>>()?;
    let count: usize = reports.iter().map(|r| r["flags"].as_array().map_or(0, Vec::len)).sum();
    let mut result = json!({"preset": "qc", "passed": count == 0, "flag_count": count, "files": reports,
        "review_required": count > 0});
    originals.record(&mut result);
    Ok(result)
}
