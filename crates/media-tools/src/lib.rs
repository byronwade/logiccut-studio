//! Verified copy, loudness, quality checks and shot detection.
pub mod files;
pub mod ingest;
pub mod loudness;
pub mod qc;
pub mod shots;

pub(crate) use media_core::{can_read, ff, local_path, locate, media_file, number, originals::Originals, plain, round, Result};

pub const JOBS: &[(&str, media_core::Job)] =
    &[("ingest", ingest::run), ("loudness", loudness::run), ("qc", qc::run), ("shots", shots::run)];

/// How long a sound track says it is, if the file really says so. Some formats carry no
/// length, and FFmpeg then guesses one from the bit rate, which proves nothing.
pub(crate) fn stated_sound(info: &ff::Probe, track: usize, log: &str) -> Option<f64> {
    if log.contains("Estimating duration from bitrate") {
        return None;
    }
    let alone = info.video.is_none() && info.audio.len() == 1;
    info.audio[track].or(alone.then_some(info.duration)).filter(|s| *s > 0.)
}
