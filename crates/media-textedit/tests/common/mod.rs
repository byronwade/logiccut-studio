#![allow(dead_code)]
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const SR: usize = 48_000;

pub fn job(preset: &str, out: &Path, config: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_media-textedit"))
        .arg(preset).arg(out).arg("--json-result")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(config.to_string().as_bytes()).unwrap();
    serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
}
pub fn good(preset: &str, out: &Path, config: Value) -> Value {
    let r = job(preset, out, config);
    assert!(r["error"].is_null(), "{r}");
    r
}
pub fn load(path: &Value) -> Value {
    serde_json::from_slice(&std::fs::read(path.as_str().unwrap()).unwrap()).unwrap()
}

pub fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let done = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    done.stdout
}
pub fn text(p: &Path) -> &str {
    p.to_str().unwrap()
}

pub fn write_sound(file: &Path, sound: &[f32], channels: &str, codec: &str) {
    let raw = file.with_extension("raw");
    std::fs::write(&raw, sound.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()).unwrap();
    ffmpeg(&["-f", "f32le", "-ar", "48000", "-ac", channels, "-i", text(&raw), "-c:a", codec, text(file)]);
}
pub fn output(r: &Value) -> PathBuf {
    r["output"].as_str().unwrap().into()
}

/// Evenly spaced words from a line of text.
pub fn spaced(line: &str) -> Vec<Value> {
    line.split_whitespace().enumerate().map(|(i, w)| {
        let start = 0.5 + i as f64 * 0.3;
        json!({ "text": w, "start": start, "end": start + 0.25 })
    }).collect()
}

/// Two halves of 10 s in one stream file. The second half may have another size or channel count.
pub fn two_halves(dir: &Path, name: &str, size: &str, channels: &str) -> (PathBuf, Vec<f32>, Vec<Value>) {
    let whole = dir.join("whole.mp4");
    let (sound, words) = babble(20., 6);
    numbered(&whole, "30", 600, &sound, &["-c:a", "aac", "-b:a", "192k"]);
    let mut data = Vec::new();
    for (from, size, channels) in [("0", "128:72", "1"), ("10", size, channels)] {
        let part = dir.join("part.ts");
        ffmpeg(&["-ss", from, "-i", text(&whole), "-t", "10", "-vf", &format!("scale={size}"), "-c:v", "libx264", "-g", "30",
            "-c:a", "aac", "-b:a", "192k", "-ac", channels, "-output_ts_offset", from, text(&part)]);
        data.extend(std::fs::read(&part).unwrap());
    }
    let file = dir.join(name);
    std::fs::write(&file, data).unwrap();
    (file, sound, words)
}

/// The sound as FFmpeg decodes it in one pass from the start. One value per sample per channel.
pub fn samples(file: &Path, rate: usize, channels: usize) -> Vec<f32> {
    let (r, c) = (rate.to_string(), channels.to_string());
    ffmpeg(&["-i", text(file), "-map", "0:a:0", "-af", "aresample=async=1:first_pts=0", "-ar", &r, "-ac", &c, "-f", "f32le", "-"])
        .chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn between(&mut self, a: f64, b: f64) -> f64 {
        a + self.next() * (b - a)
    }
}

/// Made-up speech: each word is a burst of its own noise over a very quiet room.
pub fn babble(seconds: f64, seed: u64) -> (Vec<f32>, Vec<Value>) {
    let mut r = Random(seed);
    let mut sound: Vec<f32> = (0..(seconds * SR as f64) as usize).map(|_| (r.next() - 0.5) as f32 * 0.002).collect();
    let (mut at, mut words) = (0.4, Vec::new());
    loop {
        let length = r.between(0.12, 0.45);
        if at + length > seconds - 0.4 {
            break;
        }
        let (a, n) = ((at * SR as f64) as usize, (length * SR as f64) as usize);
        let mut low = 0.;
        for i in 0..n {
            low += ((r.next() - 0.5) - low) * 0.4;
            sound[a + i] += (low * 0.6 * (std::f64::consts::PI * i as f64 / n as f64).sin().sqrt()) as f32;
        }
        words.push(json!({ "text": format!("w{}", words.len()), "start": at, "end": at + length }));
        at += length + if r.next() < 0.25 { r.between(0.4, 0.9) } else { r.between(0.05, 0.2) };
    }
    (sound, words)
}

const W: usize = 128;
const H: usize = 72;

/// A video whose every frame shows its own number as 16 black or white blocks.
pub fn numbered(file: &Path, rate: &str, frames: usize, sound: &[f32], extra: &[&str]) {
    let raw = file.with_extension("f32");
    std::fs::write(&raw, sound.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()).unwrap();
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "128x72", "-framerate", rate, "-i", "pipe:0"])
        .args(["-f", "f32le", "-ar", "48000", "-ac", "1", "-i"]).arg(&raw)
        .args(["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-threads", "2"])
        .args(extra).arg(file).stdin(Stdio::piped()).spawn().unwrap();
    let mut pipe = child.stdin.take().unwrap();
    for n in 0..frames {
        let mut image = vec![0u8; W * H];
        for (i, p) in image.iter_mut().enumerate() {
            let block = (i / W) / (H / 4) * 4 + (i % W) / (W / 4);
            *p = if n >> block & 1 == 1 { 235 } else { 16 };
        }
        pipe.write_all(&image).unwrap();
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
    std::fs::remove_file(raw).unwrap();
}

/// Read the number back from each picture of a finished file.
pub fn numbers(file: &Path) -> Vec<i64> {
    let mut child = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-i"]).arg(file)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough", "-vf", "scale=128:72:flags=area", "-pix_fmt", "gray", "-f", "rawvideo", "-"])
        .stdout(Stdio::piped()).spawn().unwrap();
    let mut pipe = child.stdout.take().unwrap();
    let (mut image, mut list) = (vec![0u8; W * H], Vec::new());
    while pipe.read_exact(&mut image).is_ok() {
        list.push((0..16).map(|b| {
            let (x, y) = (b % 4 * (W / 4) + W / 8, b / 4 * (H / 4) + H / 8);
            i64::from(image[y * W + x] > 128) << b
        }).sum());
    }
    assert!(child.wait().unwrap().success());
    list
}

/// How far `sound` must move, in samples, to match `wanted` best, and how good that match is.
/// `sound` holds `reach` extra samples on each side.
pub fn lag(sound: &[f32], wanted: &[f32], reach: usize) -> (i64, f64) {
    let own: f64 = wanted.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
    (0..=2 * reach).map(|shift| {
        let part = &sound[shift..shift + wanted.len()];
        let (mut ab, mut bb) = (0., 1e-12);
        for (a, b) in part.iter().zip(wanted) {
            ab += (*a * *b) as f64;
            bb += (*a as f64).powi(2);
        }
        (shift as i64 - reach as i64, ab / (own * f64::sqrt(bb) + 1e-12))
    }).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}
