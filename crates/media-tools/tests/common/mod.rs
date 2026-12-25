#![allow(dead_code)]
use serde_json::Value;
use std::{io::Write, path::Path, process::{Child, Command, Stdio}};

pub fn start(preset: &str, out: &Path, config: &Value) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_media-tools"))
        .arg(preset).arg(out).arg("--json-result")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(config.to_string().as_bytes()).unwrap();
    child
}
pub fn job(preset: &str, out: &Path, config: Value) -> Value {
    let done = start(preset, out, &config).wait_with_output().unwrap();
    serde_json::from_slice(&done.stdout).unwrap()
}
pub fn ffmpeg(args: &[&str], file: &Path) {
    let done = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).arg(file).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

pub const PICTURE: &str = "testsrc2=s=320x180:r=30:d=8";
pub const TONE: &str = "sine=f=300:d=8:r=48000,volume=0.3";
pub fn movie(file: &Path, codec: &[&str]) {
    let mut a = vec!["-f", "lavfi", "-i", PICTURE, "-f", "lavfi", "-i", TONE];
    a.extend(codec);
    ffmpeg(&a, file);
}

/// Lock the byte at this place, as another program can, until the returned file is dropped.
#[cfg(windows)]
pub fn lock(path: &Path, at: u64) -> std::fs::File {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn LockFile(file: *mut std::ffi::c_void, at: u32, high: u32, len: u32, len_high: u32) -> i32;
    }
    let file = std::fs::File::options().read(true).write(true).open(path).unwrap();
    assert_ne!(unsafe { LockFile(file.as_raw_handle(), at as u32, 0, 1, 0) }, 0);
    file
}
