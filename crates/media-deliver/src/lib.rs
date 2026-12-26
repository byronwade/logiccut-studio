//! Versioned deliveries, project archives that still render elsewhere, and cleanup that only ever moves files.
pub mod archive;
pub mod audio;
pub mod children;
pub mod cleanup;
pub mod deliver;
pub mod disk;
pub mod encoder;
pub mod names;
pub mod presets;
pub mod probe;
pub mod project;
pub mod render;
pub mod trim;

pub(crate) use media_core::{ff, local_path, media_file, number, round, Result};

/// A job that first makes sure its folder is new, so its working files can never replace anyone's.
macro_rules! fresh {
    ($job:path) => {
        |output, config| {
            if std::fs::read_dir(output).is_ok_and(|mut d| d.next().is_some()) {
                return Err("This job folder already holds files. Use a new one.".into());
            }
            $job(output, config)
        }
    };
}

pub const JOBS: &[(&str, media_core::Job)] = &[
    ("deliver", fresh!(deliver::run)),
    ("deliver-options", fresh!(deliver::options)),
    ("archive-make", fresh!(archive::make)),
    ("archive-verify", fresh!(archive::verify)),
    ("project-render", fresh!(render::run)),
    ("cleanup-plan", fresh!(cleanup::plan)),
    ("cleanup-apply", fresh!(cleanup::apply)),
    ("cleanup-restore", fresh!(cleanup::restore)),
];

use serde_json::Value;

pub(crate) fn flag(config: &Value, key: &str, default: bool) -> Result<bool> {
    match config.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_bool().ok_or_else(|| format!("{key} must be true or false")),
    }
}

pub(crate) fn text<'a>(config: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match config.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_str().map(Some).ok_or_else(|| format!("{key} must be text")),
    }
}

/// A list setting. Missing means empty.
pub(crate) fn list<'a>(config: &'a Value, key: &str) -> Result<&'a [Value]> {
    match config.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(v) => v.as_array().map(Vec::as_slice).ok_or_else(|| format!("{key} must be a list")),
    }
}

/// Spelling mistakes in settings are errors, never silently ignored.
pub(crate) fn only_keys(config: &Value, allowed: &[&str]) -> Result<()> {
    let map = config.as_object().ok_or("Settings must be a JSON object")?;
    match map.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!("Unknown setting: {k}. Use {}", allowed.join(", "))),
        None => Ok(()),
    }
}

/// How many threads FFmpeg may use. Half the machine, so Studio stays responsive.
pub(crate) fn threads(config: &Value) -> Result<usize> {
    let half = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(2));
    Ok(number(config, "threads", half.min(64) as f64, 1., 64.)? as usize)
}
