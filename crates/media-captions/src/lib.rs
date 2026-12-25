//! Captions and subtitles: read, write, fit, attach and burn in.
pub mod ass;
pub mod attach;
pub mod burn;
pub mod fit;
pub mod markup;
pub mod model;
pub mod read;
pub mod video;
pub mod write;

pub(crate) use media_core::{ff, media_file, number, round, Result};

use fit::{Flag, Rules};
use model::{Format, Track};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use video::Grid;

pub const JOBS: &[(&str, media_core::Job)] = &[
    ("captions-read", read_job),
    ("captions-write", write_job),
    ("captions-fit", fit_job),
    ("captions-attach", attach::run),
    ("captions-burn", burn::run),
];

/// A private folder for unfinished files, removed when the job ends. A stopped job's folder
/// is never reused, because its FFmpeg may still be writing there.
pub(crate) struct Work(pub PathBuf);
impl Work {
    pub fn new(output: &Path) -> Result<Self> {
        for n in 1..1000 {
            let path = output.join(format!("unfinished-{n}"));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("Cannot write to the job folder: {e}")),
            }
        }
        Err("This job folder holds too many unfinished jobs. Use a new one.".into())
    }

    /// Move a finished file into the job folder, never over another file.
    pub fn finish(&self, name: &str, to: &Path) -> Result<()> {
        // Renaming replaces files on Windows, so take the name first.
        std::fs::File::create_new(to).map_err(|_| taken(to))?;
        std::fs::rename(self.0.join(name), to).map_err(|e| {
            let _ = std::fs::remove_file(to);
            format!("Cannot save the finished file: {e}")
        })
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn taken(path: &Path) -> String {
    format!("This job folder already holds {}. Use a new folder.", path.file_name().unwrap_or_default().to_string_lossy())
}

/// Refuse before the long work, not after it.
pub(crate) fn unused(path: &Path) -> Result<()> {
    if path.exists() { Err(taken(path)) } else { Ok(()) }
}

/// Captions from a caption file, a video's own caption track, an edited track, plain
/// cues, or timed words. Exactly one of them.
pub(crate) fn load(config: &Value, rules: &Rules, output: &Path, flags: &mut Vec<Flag>) -> Result<(Track, Value)> {
    let given: Vec<&str> = ["file", "track", "cues", "words"].into_iter().filter(|k| !config[*k].is_null()).collect();
    let [kind] = given[..] else { return Err("Give one of: file, track, cues or words".into()) };
    let language = match &config["language"] {
        Value::Null => None,
        v => Some(v.as_str().filter(|l| model::valid_language(l)).ok_or("language must be a tag such as en or pt-BR")?.to_string()),
    };
    let mut origin = json!({ "from": kind });
    let mut track = match kind {
        "file" => {
            let path = media_file(&config["file"])?;
            let name = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let media = matches!(name.as_str(), "mp4" | "m4v" | "mov" | "mkv" | "webm" | "mks" | "ts");
            let (text, tagged, note) = if media {
                let (text, tagged, note) = attach::extract(&path, number(config, "track_index", 0., 0., 99.)? as usize, output, "track")?;
                (text, tagged, Some(note))
            } else {
                (path.clone(), None, None)
            };
            let encoding = model::string(config, "encoding")?.filter(|_| !media);
            let (mut track, report) = read::file(&text, encoding.as_deref())?;
            if let Some(l) = tagged {
                track.language = Some(attach::two(&l));
            }
            origin = json!({ "from": path, "encoding": report.encoding, "bad": report.bad, "notes": report.notes, "extracted": note });
            track
        }
        "track" => Track::from_json(&config["track"])?,
        "cues" => Track::from_json(&json!({ "cues": config["cues"] }))?,
        _ => {
            let cues = fit::from_words(&config["words"], rules, language.as_deref(), flags)?;
            Track { format: Format::Vtt, cues, ..Default::default() }
        }
    };
    track.language = language.or(track.language);
    if track.cues.is_empty() {
        return Err("No readable captions were found. Every caption in it had a problem.".into());
    }
    Ok((track, origin))
}

/// An optional yes or no. A wrong type is an error, never a silent default.
pub(crate) fn flag(config: &Value, key: &str, default: bool) -> Result<bool> {
    match &config[key] {
        Value::Null => Ok(default),
        Value::Bool(b) => Ok(*b),
        _ => Err(format!("{key} must be true or false")),
    }
}

pub(crate) fn format(config: &Value, default: Format) -> Result<Format> {
    match &config["format"] {
        Value::Null => Ok(default),
        v => v.as_str().and_then(Format::from_name).ok_or_else(|| "format must be srt, vtt or ass".into()),
    }
}

/// Frame times and the first frame past the end, from a video or from plain settings.
fn timing(config: &Value) -> Result<(Grid, Option<i64>, Value)> {
    if !config["video"].is_null() {
        let v = video::probe(&media_file(&config["video"])?)?;
        let about = json!({ "fps": round(v.grid.fps()), "frames": v.frames, "variable_rate": v.grid.varies() });
        return Ok((v.grid, Some(v.frames), about));
    }
    let grid = if config["fps"].is_null() { Grid::new(1000, 1) } else { Grid::parse(&config["fps"])? };
    let total = match &config["duration"] {
        Value::Null => None,
        _ => Some(grid.nearest((number(config, "duration", 0., 0.001, 360_000.)? * 1000.).round() as i64)),
    };
    let fps = (!config["fps"].is_null()).then(|| round(grid.fps()));
    let about = json!({ "fps": fps, "frames": total.filter(|_| fps.is_some()), "variable_rate": false });
    Ok((grid, total, about))
}

/// Read and inspect. Nothing about the captions is changed.
fn read_job(output: &Path, config: &Value) -> Result<Value> {
    let rules = Rules::parse(config, 42., 2.)?;
    let mut flags = Vec::new();
    let (track, report) = load(config, &rules, output, &mut flags)?;
    let (grid, total, _) = timing(config)?;
    let languages = fit::languages(&track, &mut flags);
    fit::inspect(&track, &rules, &grid, total, &mut flags);
    Ok(json!({ "preset": "captions-read", "captions": track.cues.len(), "track": track.json(), "language": languages, "flags": flags, "report": report }))
}

fn write_job(output: &Path, config: &Value) -> Result<Value> {
    let mut flags = Vec::new();
    let (track, report) = load(config, &Rules::parse(config, 42., 2.)?, output, &mut flags)?;
    let format = format(config, track.format)?;
    let languages = fit::languages(&track, &mut flags);
    let written = write::save(&track, format, output)?;
    Ok(json!({
        "preset": "captions-write", "language": languages, "output": written.path, "format": format, "captions": track.cues.len(),
        "losses": written.losses, "max_shift_ms": written.shift, "flags": flags, "report": report,
    }))
}

fn fit_job(output: &Path, config: &Value) -> Result<Value> {
    let rules = Rules::parse(config, 42., 2.)?;
    let mut flags = Vec::new();
    let (mut track, report) = load(config, &rules, output, &mut flags)?;
    let (grid, total, about) = timing(config)?;
    let format = format(config, track.format)?;
    let changes = fit::fit(&mut track, &rules, &grid, total, &mut flags);
    let languages = fit::languages(&track, &mut flags);
    let written = write::save(&track, format, output)?;
    Ok(json!({
        "preset": "captions-fit", "output": written.path, "format": format, "track": track.json(), "video": about,
        "changes": changes, "losses": written.losses, "language": languages, "flags": flags, "report": report,
    }))
}
