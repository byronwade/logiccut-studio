//! Make the sound for a delivery at its loudness target, before any picture is encoded.
use crate::{ff, probe, round, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq)]
pub struct Want {
    pub track: usize,
    pub channels: u64,
    pub codec: &'static str,
    pub kbps: u32,
    pub lufs: Option<f64>,
    pub peak: f64,
    /// Exact length in samples, to match the picture.
    pub samples: Option<i64>,
    pub title: String,
    pub language: Option<String>,
}

pub struct Sound {
    pub file: PathBuf,
    pub report: Value,
    pub on_target: bool,
    /// Share of the track that could not be decoded.
    pub lost: f64,
}

struct Level {
    lufs: f64,
    peak: f64,
}

fn read(log: &str) -> Result<Level> {
    let summary = log.rsplit_once("Summary:").ok_or("No loudness measurement")?.1;
    let value = |key: &str| {
        let word = summary.lines().find_map(|l| l.trim().strip_prefix(key))?.split_whitespace().next()?;
        if word == "-inf" { Some(f64::NEG_INFINITY) } else { word.parse().ok() }
    };
    Ok(Level { lufs: value("I:").ok_or("No loudness measurement")?, peak: value("Peak:").ok_or("No peak measurement")? })
}

const METER: &str = "ebur128=peak=true:framelog=quiet";

pub fn encoder(codec: &str, kbps: u32) -> Vec<String> {
    let kbps = format!("{}k", if codec == "mp3" { kbps.min(320) } else { kbps });
    let list: &[&str] = match codec {
        "aac" => &["-c:a", "aac", "-b:a", &kbps],
        "mp3" => &["-c:a", "libmp3lame", "-b:a", &kbps, "-id3v2_version", "3"],
        _ => &["-c:a", "pcm_s24le"],
    };
    list.iter().map(|s| s.to_string()).collect()
}

/// Start at the same zero as the picture and end with it.
pub fn timing(samples: Option<i64>) -> String {
    let end = samples.map(|n| format!(",apad=whole_len={n},atrim=end_sample={n}")).unwrap_or_default();
    format!("aresample=48000:async=1:first_pts=0{end}")
}

/// FFmpeg turns mono down by 3 dB when it becomes stereo. This keeps its level.
pub fn stereo(channels: u64) -> &'static str {
    if channels == 1 { "pan=stereo|c0=c0|c1=c0" } else { "aformat=channel_layouts=stereo" }
}

pub fn make(source: &Path, folder: &Path, number: usize, want: &Want, threads: usize, mut say: impl FnMut(f64)) -> Result<Sound> {
    let head = format!("{},{}", timing(want.samples), stereo(want.channels));
    let map = format!("0:a:{}", want.track);
    let kind = match want.codec { "aac" => "m4a", "mp3" => "mp3", _ => "wav" };
    let write = |file: &Path, filter: &str, say: &mut dyn FnMut(f64)| {
        probe::ffmpeg(threads, |c| {
            c.args(probe::COUNT);
            ff::input(c, source);
            c.args(["-map", &map, "-af", &format!("{head}{filter}"), "-ar", "48000", "-map_metadata", "-1", "-map_chapters", "-1"]);
            c.args(encoder(want.codec, want.kbps)).args(["-metadata", &format!("title={}", want.title)]);
            if let Some(l) = &want.language {
                c.args(["-metadata:s:a:0", &format!("language={}", iso(l))]);
            }
            if kind == "m4a" {
                c.args(["-movflags", "+faststart"]);
            }
            if kind == "wav" {
                c.args(["-rf64", "auto"]);
            }
            c.arg(file);
        }, say)
    };
    let measure = |file: &Path, map: &str, head: &str| -> Result<Level> {
        read(&probe::ffmpeg(threads, |c| {
            ff::input(c, file);
            c.args(["-map", map, "-af", &format!("{head}{METER}"), "-f", "null", "-"]);
        }, |_| {})?)
    };
    let before = measure(source, &map, &format!("{head},"))?;
    let silent = before.lufs <= -69.9;
    let Some(target) = want.lufs.filter(|_| !silent) else {
        let file = folder.join(format!("sound-{number}.{kind}"));
        let lost = probe::unreadable(&write(&file, "", &mut say)?);
        return Ok(Sound { file, lost, on_target: want.lufs.is_none(), report: json!({
            "target_lufs": want.lufs, "lufs": if silent { Value::Null } else { before.lufs.into() }, "true_peak": before.peak.max(-120.),
            "method": "unchanged", "note": silent.then_some("The sound is silent or too short to measure, so its level was not changed") }) });
    };
    let (mut gain, mut limit, mut limited) = (target - before.lufs, want.peak - 0.3, before.peak + target - before.lufs > want.peak);
    let mut best: Option<(f64, PathBuf, Level, bool)> = None;
    let (mut passes, mut lost) = (0, 0.);
    // Each pass measures the finished, encoded sound and corrects what is left.
    for pass in 1..=6 {
        passes = pass;
        let mut filter = format!(",volume={gain:.3}dB:precision=double");
        if limited {
            // Limit at four times the rate so peaks between samples are caught.
            let ratio = 10f64.powf(limit / 20.);
            filter += &format!(",aresample=192000,alimiter=limit={ratio:.6}:attack=5:release=80:level=false:latency=true,aresample=48000");
            if let Some(n) = want.samples {
                filter += &format!(",apad=whole_len={n},atrim=end_sample={n}");
            }
        }
        let file = folder.join(format!("sound-{number}-{pass}.{kind}"));
        lost = probe::unreadable(&write(&file, &filter, &mut say)?);
        let level = measure(&file, "0:a:0", "")?;
        let (off, over) = (level.lufs - target, level.peak - want.peak);
        // A peak above the ceiling is worse than being a little off the loudness.
        let score = off.abs() + over.max(0.) * 10.;
        if best.as_ref().is_none_or(|b| score < b.0) {
            if let Some(old) = best.replace((score, file, level, limited)) {
                let _ = std::fs::remove_file(old.1);
            }
        } else {
            let _ = std::fs::remove_file(file);
        }
        if off.abs() <= 0.3 && over <= 0. {
            break;
        }
        gain -= off;
        if over > 0. {
            limit -= if limited { over + 0.1 } else { 0. };
            limited = true;
        }
    }
    let (_, file, level, limited) = best.unwrap();
    let on_target = (level.lufs - target).abs() <= 0.5 && level.peak <= want.peak + 0.05;
    Ok(Sound { file, on_target, lost, report: json!({
        "target_lufs": target, "true_peak_ceiling": want.peak, "before_lufs": before.lufs, "lufs": level.lufs, "true_peak": level.peak,
        "gain_db": round(target - before.lufs), "method": if limited { "gain and limiter" } else { "gain" }, "passes": passes,
        "note": (!on_target).then_some("This mix could not reach the loudness target cleanly. This is the closest version") }) })
}

/// The three letter code MP4 needs, for common languages. Others are passed through as they are.
pub fn iso(code: &str) -> String {
    let two = code.split('-').next().unwrap_or(code).to_lowercase();
    let table = [("en", "eng"), ("es", "spa"), ("fr", "fra"), ("de", "deu"), ("it", "ita"), ("pt", "por"), ("nl", "nld"), ("pl", "pol"),
        ("ru", "rus"), ("uk", "ukr"), ("tr", "tur"), ("ar", "ara"), ("he", "heb"), ("hi", "hin"), ("bn", "ben"), ("ja", "jpn"), ("ko", "kor"),
        ("zh", "zho"), ("vi", "vie"), ("th", "tha"), ("id", "ind"), ("sv", "swe"), ("no", "nor"), ("da", "dan"), ("fi", "fin"), ("cs", "ces"),
        ("el", "ell"), ("hu", "hun"), ("ro", "ron"), ("ta", "tam"), ("te", "tel"), ("ur", "urd"), ("fa", "fas"), ("tl", "tgl")];
    table.iter().find(|t| t.0 == two).map_or(two, |t| t.1.to_owned())
}
