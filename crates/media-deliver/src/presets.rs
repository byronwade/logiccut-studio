//! What each kind of delivery needs. Every value can be changed per target.
use crate::{number, only_keys, probe::Ratio, text, Result};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    /// Cover the frame and cut off what does not fit.
    Fill,
    /// Show the whole picture with black bars.
    Fit,
    /// Show the whole picture over a blurred copy of itself.
    Blur,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub preset: &'static str,
    /// None keeps the size of the master.
    pub size: Option<(u32, u32)>,
    pub fit: Fit,
    pub focus: (f64, f64),
    /// None keeps the frame rate of the master, up to `max_rate`.
    pub rate: Option<Ratio>,
    pub max_rate: f64,
    /// h264, hevc, prores, or empty for sound only.
    pub video: &'static str,
    pub quality: f64,
    /// aac, mp3 or pcm.
    pub audio: &'static str,
    pub audio_kbps: u32,
    pub lufs: Option<f64>,
    pub peak: f64,
    /// None means the first track, or every track in a master.
    pub track: Option<usize>,
    pub language: Option<String>,
}

pub struct Preset {
    pub name: &'static str,
    label: &'static str,
    about: &'static str,
    size: Option<(u32, u32)>,
    video: &'static str,
    quality: f64,
    audio: &'static str,
    kbps: u32,
    lufs: Option<f64>,
}

pub const PRESETS: &[Preset] = &[
    Preset { name: "youtube-1080p", label: "YouTube 1080p", about: "Widescreen video for YouTube and most sites",
        size: Some((1920, 1080)), video: "h264", quality: 18., audio: "aac", kbps: 384, lufs: Some(-14.) },
    Preset { name: "youtube-4k", label: "YouTube 4K", about: "Widescreen video in 4K",
        size: Some((3840, 2160)), video: "h264", quality: 19., audio: "aac", kbps: 384, lufs: Some(-14.) },
    Preset { name: "vertical", label: "Vertical short", about: "Shorts, Reels and TikTok",
        size: Some((1080, 1920)), video: "h264", quality: 18., audio: "aac", kbps: 256, lufs: Some(-14.) },
    Preset { name: "square", label: "Square", about: "Square video for feeds",
        size: Some((1080, 1080)), video: "h264", quality: 18., audio: "aac", kbps: 256, lufs: Some(-14.) },
    Preset { name: "podcast", label: "Podcast audio", about: "Sound only, at the usual podcast level",
        size: None, video: "", quality: 0., audio: "mp3", kbps: 192, lufs: Some(-16.) },
    Preset { name: "master", label: "High-quality copy", about: "Large 10-bit ProRes for more editing, with every sound track untouched in level",
        size: None, video: "prores", quality: 0., audio: "pcm", kbps: 0, lufs: None },
];

pub fn describe() -> Value {
    PRESETS.iter().map(|p| json!({
        "preset": p.name, "label": p.label, "about": p.about, "width": p.size.map(|s| s.0), "height": p.size.map(|s| s.1),
        "video_codec": Some(p.video).filter(|v| !v.is_empty()), "audio_codec": p.audio, "target_lufs": p.lufs,
        "file_type": extension(p.video, p.audio),
    })).collect()
}

pub fn extension(video: &str, audio: &str) -> &'static str {
    match (video, audio) {
        ("prores", _) => "mov",
        ("", "aac") => "m4a",
        ("", "mp3") => "mp3",
        ("", _) => "wav",
        _ => "mp4",
    }
}

fn one_of(config: &Value, key: &str, default: &'static str, allowed: &[&'static str]) -> Result<&'static str> {
    match text(config, key)? {
        None => Ok(default),
        Some(t) => allowed.iter().find(|a| **a == t).copied().ok_or_else(|| format!("{key} must be {}", allowed.join(", "))),
    }
}

const KEYS: &[&str] = &["preset", "name", "width", "height", "fit", "focus_x", "focus_y", "fps", "video_codec", "quality",
    "audio_codec", "audio_kbps", "target_lufs", "true_peak", "audio_track", "language"];

/// A target is a preset name, or an object that starts from a preset and changes some of it.
pub fn target(value: &Value) -> Result<Target> {
    let made;
    let config = if value.is_string() { made = json!({"preset": value}); &made } else { value };
    only_keys(config, KEYS)?;
    let name = text(config, "preset")?.ok_or("Each target needs a preset")?;
    let p = PRESETS.iter().find(|p| p.name == name).ok_or_else(|| {
        format!("Unknown preset: {name}. Use {}", PRESETS.iter().map(|p| p.name).collect::<Vec<_>>().join(", "))
    })?;
    let side = |key: &str| -> Result<Option<u32>> {
        match config.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(_) => number(config, key, 0., 64., 8192.).and_then(|n| {
                if n % 2. == 0. { Ok(Some(n as u32)) } else { Err(format!("{key} must be an even whole number")) }
            }),
        }
    };
    let size = match (side("width")?, side("height")?) {
        (None, None) => p.size,
        (Some(w), Some(h)) => Some((w, h)),
        _ => return Err("Set both width and height".into()),
    };
    let rate = match config.get("fps") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s == "source" => None,
        Some(v) => {
            let r = v.as_str().map(str::to_owned).or_else(|| v.as_f64().map(|n| format!("{}/1000", (n * 1000.).round())));
            let r = r.and_then(|t| Ratio::read(&t)).filter(|r| (1. ..=120.).contains(&r.value()))
                .ok_or("fps must be source, or a rate from 1 to 120 such as 25 or 30000/1001")?;
            Some(r.usual().filter(|u| (u.value() - r.value()).abs() < 0.01).unwrap_or(r))
        }
    };
    let video = if p.video.is_empty() { "" } else { one_of(config, "video_codec", p.video, &["h264", "hevc", "prores"])? };
    let audio = match (video, one_of(config, "audio_codec", if video == "prores" { "pcm" } else { p.audio }, &["aac", "mp3", "pcm"])?) {
        ("h264" | "hevc", a) if a != "aac" => return Err("MP4 deliveries use AAC sound. Choose ProRes for uncompressed sound".into()),
        (_, a) => a,
    };
    let lufs = match config.get("target_lufs") {
        None => p.lufs,
        Some(Value::Null) => None,
        Some(_) => Some(number(config, "target_lufs", 0., -31., -9.)?),
    };
    let track = match config.get("audio_track") {
        None | Some(Value::Null) => None,
        Some(_) => Some(number(config, "audio_track", 0., 0., 63.)? as usize),
    };
    let language = text(config, "language")?.map(str::to_owned);
    if language.as_ref().is_some_and(|l| l.len() > 35 || l.is_empty() || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return Err("language must be a code such as en, es or pt-BR".into());
    }
    Ok(Target {
        name: text(config, "name")?.unwrap_or(p.name).to_owned(),
        preset: p.name,
        size,
        fit: match one_of(config, "fit", "fill", &["fill", "fit", "blur"])? { "fit" => Fit::Fit, "blur" => Fit::Blur, _ => Fit::Fill },
        focus: (number(config, "focus_x", 0.5, 0., 1.)?, number(config, "focus_y", 0.5, 0., 1.)?),
        rate,
        max_rate: if video == "prores" { f64::MAX } else { 60. },
        video,
        // 0 would mean lossless, which the profile sites play cannot hold.
        quality: number(config, "quality", p.quality, 1., 40.)?,
        audio,
        audio_kbps: number(config, "audio_kbps", if p.kbps > 0 { p.kbps as f64 } else { 256. }, 32., 512.)? as u32,
        lufs,
        peak: number(config, "true_peak", -1., -9., -0.5)?,
        track,
        language,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_refused_not_ignored() {
        for bad in [json!("youtube"), json!({"preset": "square", "widht": 5}), json!({"preset": "square", "width": 500}),
            json!({"preset": "square", "width": 501, "height": 500}), json!({"preset": "square", "fps": 0}),
            json!({"preset": "square", "quality": 0}), json!({"preset": "square", "audio_codec": "mp3"}), json!({"preset": "square", "language": "../en"}), json!(3)] {
            assert!(target(&bad).is_err(), "{bad}");
        }
        for p in PRESETS {
            assert_eq!(target(&json!(p.name)).unwrap().preset, p.name);
        }
        assert_eq!(target(&json!({"preset": "square", "fps": 29.97})).unwrap().rate, Some(Ratio(30000, 1001)));
        assert_eq!(target(&json!({"preset": "square", "target_lufs": null})).unwrap().lufs, None);
    }
}
