//! Stands in for FFmpeg. It passes everything on, but stops a hardware encode of a real video part way.
use std::process::{exit, Command};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let real = std::env::var("REAL_FFMPEG").unwrap();
    let hardware = args.iter().any(|a| a.contains("_nvenc") || a.contains("_amf") || a.contains("_qsv"));
    let breaks = hardware && args.iter().any(|a| a == "-filter_complex");
    if breaks {
        let last = args.len() - 1;
        args.splice(last..last, ["-frames:v".into(), "20".into()]);
    }
    let code = Command::new(real).args(&args).status().unwrap().code().unwrap_or(1);
    exit(if breaks { 187 } else { code });
}
