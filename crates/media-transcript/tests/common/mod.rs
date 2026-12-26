#![allow(dead_code)]
use serde_json::Value;
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub const BIN: &str = env!("CARGO_BIN_EXE_media-transcript");

pub fn beep_engine() -> PathBuf {
    let file = Path::new(BIN).with_file_name("examples").join(format!("beep_engine{}", std::env::consts::EXE_SUFFIX));
    assert!(file.is_file(), "Run `cargo build --examples` first");
    file
}

pub fn start(preset: &str, output: &Path, config: &Value, env: &[(&str, &str)]) -> Child {
    let mut c = Command::new(BIN);
    c.arg(preset).arg(output).stdin(Stdio::piped()).stdout(Stdio::piped()).envs(env.iter().copied());
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(config.to_string().as_bytes()).unwrap();
    child
}

/// Run a job to the end. The answer must be exactly one JSON value.
pub fn run(preset: &str, output: &Path, config: &Value, env: &[(&str, &str)]) -> Result<Value, String> {
    let out = start(preset, output, config, env).wait_with_output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    match v["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(v),
    }
}

pub fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let out = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

pub fn alive(pid: u32) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).split_whitespace().any(|w| w == pid.to_string())
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// What a viewer sees: each decoded frame's time from the start of the file and the number drawn into its picture.
pub fn drawn_frames(video: &Path) -> Vec<(f64, u64)> {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-nostats", "-threads", "2", "-copyts", "-i", text(video), "-map", "0:v:0"])
        .args(["-vf", "scale=16:1:flags=area,format=gray,showinfo=checksum=0", "-fps_mode", "passthrough", "-f", "rawvideo", "-"])
        .output().unwrap();
    let probe = Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=start_time", "-of", "csv=p=0", text(video)]).output().unwrap();
    let zero: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    let times = log.lines().filter_map(|l| l.split_once("pts_time:")?.1.split_whitespace().next()?.parse::<f64>().ok()).map(|t| t - zero);
    let numbers = out.stdout.chunks_exact(16).map(|f| f.iter().enumerate().map(|(i, v)| u64::from(*v > 128) << i).sum());
    let list: Vec<_> = times.zip(numbers).collect();
    assert_eq!(list.len(), out.stdout.len() / 16);
    list
}

/// Draws each frame's number as 16 black or white bars.
pub const NUMBERED: &str = "geq=lum='255*mod(floor(N/pow(2,floor(X/8))),2)':cb=128:cr=128";

pub fn on_screen(frames: &[(f64, u64)], time: f64) -> u64 {
    frames.iter().take_while(|f| f.0 <= time + 1e-6).last().unwrap_or(&frames[0]).1
}
