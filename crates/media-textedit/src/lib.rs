//! Edit a recording through its words. Nothing here changes the source: an edit is a list of
//! steps in a small file, and a preview is a new video made from it.
pub mod background;
pub mod edit;
pub mod fillers;
pub mod levels;
pub mod media;
pub mod preview;
pub mod silence;
pub mod timeline;
pub mod tone;

use media_core::{local_path, Job, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{io::Write, path::Path};

pub const JOBS: &[(&str, Job)] =
    &[("silence", silence::job), ("fillers", fillers::job), ("edit", edit::job), ("preview", preview::job)];

/// Times are seconds from the start of the recording, as a player counts them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

pub(crate) fn read_json(file: &Path, what: &str) -> Result<Value> {
    let data = std::fs::read(file).map_err(|e| format!("Cannot open this {what}: {e}"))?;
    serde_json::from_slice(&data).map_err(|_| format!("This file is not a {what}"))
}

/// Stop before any work when the job folder already holds a file with a name this job uses.
pub(crate) fn unused(output: &Path, names: &[&str]) -> Result<()> {
    match names.iter().find(|n| output.join(n).symlink_metadata().is_ok()) {
        Some(name) => Err(format!("The job folder already holds a file named {name}. Use a new, empty folder.")),
        None => Ok(()),
    }
}

/// Save a new file. One that is already there is never replaced.
pub(crate) fn save(file: &Path, data: &[u8]) -> Result<()> {
    std::fs::File::create_new(file).and_then(|mut f| f.write_all(data)).map_err(|e| format!("Cannot save {}: {e}", file.display()))
}

/// Words from `words` in the settings, or from the `words` list of a transcript file.
/// Also returns the transcript's language when it has one.
pub(crate) fn words(config: &Value) -> Result<Option<(Vec<Word>, Option<String>)>> {
    let transcript = match &config["transcript"] {
        Value::Null => Value::Null,
        path => read_json(&local_path(path)?, "transcript")?,
    };
    let list = if config["words"].is_null() { &transcript["words"] } else { &config["words"] };
    if list.is_null() {
        return if transcript.is_null() { Ok(None) } else { Err("This transcript has no words".into()) };
    }
    let mut words = Vec::<Word>::deserialize(list).map_err(|_| "Each word needs text, start and end in seconds")?;
    // Speech engines let neighbours overlap a little. A real mix-up in order is an error.
    let mut last = 0.0f64;
    for i in 0..words.len() {
        let next = words.get(i + 1).map_or(f64::MAX, |w| w.start);
        let w = &mut words[i];
        if !(w.start.is_finite() && w.end.is_finite()) || w.start < last - 0.5 || w.end < w.start - 0.001 {
            return Err(format!("Word {i} (\u{201c}{}\u{201d}) has a time that is out of order", w.text));
        }
        w.start = w.start.max(last);
        w.end = w.end.min(next).max(w.start);
        last = w.start;
    }
    Ok(Some((words, transcript["language"].as_str().map(str::to_string))))
}

/// A list of [first, second] pairs, such as time ranges.
pub(crate) fn pairs(value: &Value, name: &str) -> Result<Vec<(f64, f64)>> {
    if value.is_null() {
        return Ok(vec![]);
    }
    Vec::<(f64, f64)>::deserialize(value)
        .ok()
        .filter(|l| l.iter().all(|(a, b)| a.is_finite() && b.is_finite() && a <= b))
        .ok_or_else(|| format!("{name} must be a list of [start, end] times in seconds"))
}
