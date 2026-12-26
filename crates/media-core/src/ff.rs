//! Finding and running FFmpeg.
use crate::{can_read, in_use, Result};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Beside this program first, then on PATH.
fn tool(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| name.into())
}

pub fn command(name: &str) -> Command {
    let mut c = Command::new(tool(name));
    c.stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

pub fn missing(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        "FFmpeg is not installed. Put ffmpeg and ffprobe beside Studio or on PATH.".into()
    } else {
        format!("Cannot start FFmpeg: {e}")
    }
}

pub fn input(c: &mut Command, file: &Path) {
    c.args(["-protocol_whitelist", "file,pipe", "-i"]).arg(file);
}

/// Run FFmpeg to the end and return its log.
pub fn ffmpeg(build: impl FnOnce(&mut Command)) -> Result<String> {
    let mut c = command("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-nostats", "-n", "-threads", "4"]);
    build(&mut c);
    let out = c.output().map_err(missing)?;
    let log = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        Ok(log)
    } else {
        let tail: Vec<_> = log.lines().rev().take(4).collect();
        Err(format!("FFmpeg failed: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" ")))
    }
}

/// When a program locks part of a file, FFmpeg stops there, keeps what it has and reports
/// success. Only its log tells. Call this with the log of any job that has to read a whole file.
pub fn read_to_the_end(file: &Path, log: &str) -> Result<()> {
    if log.contains("Error during demuxing: Permission denied") { Err(in_use(file)) } else { Ok(()) }
}

pub struct Probe {
    pub duration: f64,
    pub video: Option<f64>,
    pub audio: Vec<Option<f64>>,
    pub start: f64,
}

pub fn probe(file: &Path) -> Result<Probe> {
    let mut c = command("ffprobe");
    c.args(["-v", "error", "-show_entries",
        "format=duration,start_time:stream=codec_type,duration:stream_disposition=attached_pic:stream_tags=DURATION",
        "-of", "json"]);
    input(&mut c, file);
    let out = c.output().map_err(missing)?;
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    if !out.status.success() || !v["streams"].is_array() {
        can_read(file)?;
        let error = String::from_utf8_lossy(&out.stderr);
        // It opens, and both ends can be read, so a program has locked a part in between.
        if error.trim_end().ends_with("Permission denied") {
            return Err(in_use(file));
        }
        return Err(format!("Cannot read this media: {}", error.trim()));
    }
    let secs = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    // Matroska keeps stream lengths in a tag such as 00:00:05.000000000.
    let length = |s: &Value| {
        secs(&s["duration"]).or_else(|| {
            s["tags"]["DURATION"].as_str()?.split(':').try_fold(0., |t, p| Some(t * 60. + p.parse::<f64>().ok()?))
        })
    };
    let streams = v["streams"].as_array().unwrap();
    Ok(Probe {
        duration: secs(&v["format"]["duration"]).unwrap_or(0.),
        start: secs(&v["format"]["start_time"]).unwrap_or(0.),
        video: streams
            .iter()
            .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
            .map(|s| length(s).unwrap_or(0.)),
        audio: streams.iter().filter(|s| s["codec_type"] == "audio").map(length).collect(),
    })
}
