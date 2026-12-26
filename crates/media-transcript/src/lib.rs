//! Turn speech into timed words, and find words again later. Nothing here uses the network.
pub mod audio;
pub mod clock;
pub mod engine;
pub mod numbers;
pub mod search;
pub mod timing;
pub mod transcribe;

use clock::Clock;
use media_core::{Job, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const JOBS: &[(&str, Job)] = &[("transcribe", transcribe::job), ("search", search::job)];

/// Times are seconds from the start of the recording, as a video player counts them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// The engine's own estimate, from 0 to 1, that the text is right. It says nothing about
    /// the times: see `Transcript::uncertain_times`.
    pub confidence: f64,
}

/// One spoken phrase. `words` is the range [first, after last] in the transcript's word list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub words: [usize; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub model: String,
    /// How time maps to frames. None for sound-only recordings.
    #[serde(default)]
    pub video: Option<Clock>,
    #[serde(default)]
    pub segments: Vec<Segment>,
    pub words: Vec<Word>,
    /// Places in `words`, in order, whose start or end is probably wrong. On test clips this
    /// caught about 8 in 10 words that start over 0.2 seconds off, so an unlisted word can still be off.
    #[serde(default)]
    pub uncertain_times: Vec<usize>,
    /// [start, end] of sound that is like speech but has no words.
    #[serde(default)]
    pub missed: Vec<[f64; 2]>,
    /// [start, end] where the background is nearly as loud as the voice.
    #[serde(default)]
    pub noisy: Vec<[f64; 2]>,
}

impl Transcript {
    pub fn load(file: &Path) -> Result<Self> {
        let data = std::fs::read(file).map_err(|e| format!("Cannot open this transcript: {e}"))?;
        serde_json::from_slice(&data).map_err(|_| "This file is not a LogicCut transcript".into())
    }
}

/// Save in one step, so a crash never leaves half a file under the real name.
pub(crate) fn save(file: &Path, value: &impl Serialize) -> Result<()> {
    let fail = |e: std::io::Error| format!("Cannot save {}: {e}", file.display());
    let temporary = file.with_extension("tmp");
    let data = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    let mut out = std::fs::File::create(&temporary).map_err(fail)?;
    std::io::Write::write_all(&mut out, &data).and_then(|_| out.sync_all()).map_err(fail)?;
    drop(out);
    std::fs::rename(&temporary, file).map_err(fail)
}
