//! Choosing a video encoder. Hardware is used only after it has proved itself on this PC at the real size.
use crate::{ff, probe, probe::Ratio, Result};
use serde_json::{json, Value};
use std::{path::Path, process::Command};

#[derive(Clone, Debug)]
pub struct Job {
    /// h264, hevc or prores.
    pub codec: &'static str,
    pub width: u32,
    pub height: u32,
    pub rate: Ratio,
    pub quality: f64,
    /// Matrix, primaries and transfer.
    pub color: [String; 3],
}

/// In the order they are tried: maker, then the ending of its encoder names.
const MAKERS: &[(&str, &str)] = &[("nvidia", "nvenc"), ("amd", "amf"), ("intel", "qsv")];
pub const CHOICES: &[&str] = &["auto", "software", "nvidia", "amd", "intel"];

pub fn software(codec: &str) -> &'static str {
    match codec {
        "h264" => "libx264",
        "hevc" => "libx265",
        _ => "prores_ks",
    }
}

impl Job {
    pub fn pixels(&self) -> &'static str {
        if self.codec == "prores" { "yuv422p10le" } else { "yuv420p" }
    }

    /// Everything after the inputs and filters that decides how the picture is written.
    pub fn args(&self, c: &mut Command, encoder: &str, threads: usize) {
        let pixels = self.width as f64 * self.height as f64 * self.rate.value();
        // About 12 Mb/s for 1080p30, which leaves sites room to compress again.
        let peak = (pixels * 0.2).max(4e6) as u64;
        // Sites ask for a keyframe every half second, with nothing referring across it.
        let gop = (self.rate.value() / 2.).round().max(1.).to_string();
        let q = |n: f64| format!("{}", n.round());
        c.args(["-c:v", encoder, "-pix_fmt", self.pixels()]);
        let base = self.quality;
        match encoder {
            "libx264" => { c.args(["-preset", "medium", "-crf", &base.to_string(), "-x264-params", "open-gop=0"]); }
            "libx265" => {
                c.args(["-preset", "fast", "-crf", &(base + 2.).to_string()]);
                c.args(["-x265-params", &format!("open-gop=0:log-level=error:pools={threads}")]);
            }
            "h264_nvenc" | "hevc_nvenc" => { c.args(["-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", &q(base + 1.), "-b:v", "0", "-spatial-aq", "1", "-forced-idr", "1"]); }
            "h264_amf" | "hevc_amf" => {
                c.args(["-quality", "quality", "-rc", "cqp", "-qp_i", &q(base), "-qp_p", &q(base + 2.)]);
                if encoder == "h264_amf" {
                    c.args(["-qp_b", &q(base + 4.)]);
                }
            }
            "h264_qsv" | "hevc_qsv" => { c.args(["-preset", "slow", "-global_quality", &q(base + 1.)]); }
            _ => { c.args(["-profile:v", "3", "-vendor", "apl0"]); }
        }
        if self.codec != "prores" {
            c.args(["-g", &gop]);
            if !encoder.ends_with("_amf") {
                c.args(["-maxrate", &peak.to_string(), "-bufsize", &(peak * 2).to_string()]);
            }
        }
        match self.codec {
            "h264" => { c.args(["-profile:v", "high"]); }
            "hevc" => { c.args(["-tag:v", "hvc1"]); }
            _ => {}
        }
        c.args(["-threads:v", &threads.to_string(), "-color_range", "tv"]);
        for (key, value) in ["-colorspace", "-color_primaries", "-color_trc"].iter().zip(&self.color) {
            c.args([key, value.as_str()]);
        }
    }

    /// What is wrong with a finished picture, if anything.
    pub fn faults(&self, file: &Path, frames: i64) -> Result<Vec<String>> {
        let p = probe::read(file)?.picture.ok_or("The finished file has no picture")?;
        let mut wrong = Vec::new();
        let mut check = |what: &str, found: String, want: String| {
            if found != want {
                wrong.push(format!("{what} is {found}, not {want}"));
            }
        };
        check("codec", p.codec, self.codec.into());
        check("size", format!("{}x{}", p.width, p.height), format!("{}x{}", self.width, self.height));
        check("pixel shape", format!("{:.4}", p.sar), "1.0000".into());
        check("frame rate", p.rate.to_string(), self.rate.to_string());
        check("pixel format", p.pixels, self.pixels().into());
        check("color range", if p.range.is_empty() { "tv".into() } else { p.range }, "tv".into());
        check("color", format!("{} {} {}", p.matrix, p.primaries, p.transfer), self.color.join(" "));
        let found = probe::packets(file, p.index)?.iter().filter(|p| !p.2).count() as i64;
        check("frame count", found.to_string(), frames.to_string());
        Ok(wrong)
    }

    /// Encode a second of moving test picture at the real size, decode it and compare it with what went in.
    fn trial(&self, encoder: &str, folder: &Path, threads: usize) -> Result<f64> {
        let file = folder.join(format!("trial-{encoder}-{}x{}.mp4", self.width, self.height));
        let color = format!("setparams=range=tv:colorspace={}:color_primaries={}:color_trc={}", self.color[0], self.color[1], self.color[2]);
        let picture = format!("testsrc2=s={}x{}:r={},format={},{color}", self.width, self.height, self.rate, self.pixels());
        let result = probe::ffmpeg(threads, |c| {
            c.args(["-f", "lavfi", "-i", &picture, "-frames:v", "30"]);
            self.args(c, encoder, threads);
            c.arg(&file);
        }, |_| {}).and_then(|_| {
            let wrong = self.faults(&file, 30)?;
            if !wrong.is_empty() {
                return Err(format!("its test file was wrong: {}", wrong.join(", ")));
            }
            let log = probe::ffmpeg(threads, |c| {
                ff::input(c, &file);
                c.args(["-f", "lavfi", "-i", &picture, "-frames:v", "30", "-lavfi", "[0:v][1:v]psnr", "-f", "null", "-"]);
            }, |_| {})?;
            let word = log.rsplit_once("average:").and_then(|t| t.1.split_whitespace().next()).unwrap_or("");
            let score = if word == "inf" { 100. } else { word.parse().unwrap_or(0.) };
            if score < 35. { Err(format!("its test picture was poor ({score:.1} dB)")) } else { Ok(score) }
        });
        let _ = std::fs::remove_file(&file);
        result
    }
}

/// Encoders that already passed or failed in this job.
#[derive(Default)]
pub struct Bench {
    tried: Vec<(String, Result<f64>)>,
    listed: Option<String>,
}

pub struct Choice {
    /// Best first, always ending with software.
    pub order: Vec<String>,
    pub report: Vec<Value>,
}

impl Bench {
    pub fn choose(&mut self, job: &Job, wanted: &str, folder: &Path, threads: usize) -> Choice {
        let mut choice = Choice { order: vec![], report: vec![] };
        if job.codec != "prores" && wanted != "software" {
            let listed = self.listed.get_or_insert_with(|| {
                ff::command("ffmpeg").args(["-hide_banner", "-encoders"]).output().map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned())
            });
            for (maker, suffix) in MAKERS.iter().filter(|m| wanted == "auto" || wanted == m.0) {
                let name = format!("{}_{suffix}", job.codec);
                if !listed.split_whitespace().any(|w| w == name) {
                    choice.report.push(json!({"encoder": name, "maker": maker, "passed": false, "reason": "This FFmpeg does not include it"}));
                    continue;
                }
                let key = format!("{name} {}x{} {}", job.width, job.height, job.rate);
                if !self.tried.iter().any(|t| t.0 == key) {
                    self.tried.push((key.clone(), job.trial(&name, folder, threads)));
                }
                match &self.tried.iter().find(|t| t.0 == key).unwrap().1 {
                    Ok(score) => {
                        choice.report.push(json!({"encoder": name, "maker": maker, "passed": true, "test_picture_db": (score * 10.).round() / 10.}));
                        choice.order.push(name);
                        break; // One that works is enough. Software is the fallback.
                    }
                    Err(e) => {
                        // FFmpeg's own words help nobody choose, so keep only the last line.
                        choice.report.push(json!({"encoder": name, "maker": maker, "passed": false, "reason": e.chars().take(300).collect::<String>()}));
                    }
                }
            }
        }
        choice.order.push(software(job.codec).into());
        choice
    }
}
