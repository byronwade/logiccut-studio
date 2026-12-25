#![allow(dead_code)]
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Write, path::{Path, PathBuf}, process::{Child, Command, Stdio}, time::{Duration, SystemTime}};

pub fn start_as(exe: &Path, preset: &str, out: &Path, config: &Value) -> Child {
    let mut child = Command::new(exe).arg(preset).arg(out).arg("--json-result")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(config.to_string().as_bytes()).unwrap();
    child
}
pub fn start(preset: &str, out: &Path, config: &Value) -> Child {
    start_as(env!("CARGO_BIN_EXE_media-deliver").as_ref(), preset, out, config)
}
pub fn finish(child: Child) -> Value {
    let done = child.wait_with_output().unwrap();
    serde_json::from_slice(&done.stdout).unwrap_or_else(|_| panic!("not one JSON result: {}", String::from_utf8_lossy(&done.stdout)))
}
pub fn job(preset: &str, out: &Path, config: Value) -> Value {
    finish(start(preset, out, &config))
}
pub fn error(v: &Value) -> &str {
    v["error"].as_str().unwrap_or_else(|| panic!("expected an error: {v}"))
}
pub fn ffmpeg(args: &[&str], file: &Path) {
    let done = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).arg(file).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}
/// Raw output of an FFmpeg command, for checks that do not use this crate.
pub fn raw(file: &Path, args: &[&str]) -> Vec<u8> {
    let done = Command::new("ffmpeg").args(["-v", "error", "-threads", "2", "-i"]).arg(file).args(args).arg("-").output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    done.stdout
}
pub fn show(file: &Path) -> Value {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_format", "-show_streams", "-count_packets", "-of", "json"]).arg(file).output().unwrap();
    serde_json::from_slice(&o.stdout).unwrap()
}
pub fn stream<'a>(v: &'a Value, kind: &str) -> &'a Value {
    v["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == kind).unwrap_or(&Value::Null)
}
/// Windows' own hashing, so the check does not reuse this crate's code.
pub fn certutil(p: &Path) -> String {
    let o = Command::new("certutil").arg("-hashfile").arg(p).arg("SHA256").output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().nth(1).unwrap().replace(' ', "").trim().to_owned()
}
/// Every file below a folder with its whole content and change time.
pub fn snapshot(dir: &Path) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
    fn go(top: &Path, dir: &Path, map: &mut BTreeMap<String, (Vec<u8>, std::time::SystemTime)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                go(top, &p, map);
            } else {
                let name = p.strip_prefix(top).unwrap().to_string_lossy().replace('\\', "/");
                map.insert(name, (std::fs::read(&p).unwrap(), p.metadata().unwrap().modified().unwrap()));
            }
        }
    }
    let mut map = BTreeMap::new();
    go(dir, dir, &mut map);
    map
}
/// A file last changed 90 days ago.
pub fn aged(p: PathBuf, data: &[u8]) -> PathBuf {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
    age(&p);
    p
}
pub fn age(p: &Path) {
    std::fs::File::options().write(true).open(p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(90 * 86400)).unwrap();
}
/// A project that shows a second of each file in turn.
pub fn listing(title: &str, files: &[&Path]) -> Value {
    let each = |f: &dyn Fn(usize, &Path) -> Value| files.iter().enumerate().map(|(i, p)| f(i, p)).collect::<Vec<_>>();
    json!({"format": "logiccut.project/1", "paths": files.iter().enumerate().map(|(i, f)| (format!("a{i}"), json!(f))).collect::<serde_json::Map<_, _>>(),
        "movie": {"format": "logiccut.movie/1", "title": title, "rate": "25", "width": 320, "height": 180, "tracks": [{"id": "t"}],
            "assets": each(&|i, p| json!({"id": format!("a{i}"), "name": p.file_name().unwrap().to_string_lossy()})),
            "clips": each(&|i, _| json!({"id": format!("c{i}"), "track": "t", "kind": "video", "asset": format!("a{i}"), "at": i * 25, "n": 25, "src": 1.0}))}})
}
/// The paths a cleanup plan would move, leaving out side files.
pub fn moving(plan: &Value) -> Vec<String> {
    plan["moves"].as_array().unwrap_or_else(|| panic!("{plan}")).iter().map(|m| m["path"].as_str().unwrap().replace('\\', "/")).collect()
}
pub fn movie(file: &Path, seconds: u32) {
    let s = seconds.to_string();
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25", "-f", "lavfi", "-i", "sine=r=48000", "-t", &s, "-c:v", "libx264", "-preset", "ultrafast",
        "-g", "25", "-c:a", "aac", "-movflags", "+faststart"], file);
}
