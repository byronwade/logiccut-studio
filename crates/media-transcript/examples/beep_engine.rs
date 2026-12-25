//! A stand-in speech engine for tests: it "hears" one word per beep. It also shows how
//! small a replacement engine can be. Set LOGICCUT_SPEECH_ENGINE to a program like this.
//! With BEEP_LOSES_AFTER it goes deaf after that many seconds of each recording, but still says
//! where it noticed beeps. BEEP_SURE is how sure it is of words in recordings under 30 seconds.
//! With BEEP_GUESSES it tries the deaf stretch again, and is that sure of those words.
//! In recordings of 30 seconds or more, BEEP_BLURS makes the beep at that time and the next one a
//! single word that it is hardly sure of. BEEP_NEEDS is how many beeps a recording must have before it is sure of any.
use serde_json::{json, Value};
use std::io::{stdin, stdout, BufRead, Write};

fn main() {
    if let Some(file) = std::env::var_os("BEEP_PID_FILE") {
        std::fs::write(file, std::process::id().to_string()).unwrap();
    }
    let delay = std::env::var("BEEP_DELAY_MS").ok().and_then(|d| d.parse().ok()).unwrap_or(0);
    let setting = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<f64>().ok());
    let (deaf, sure, guesses) = (setting("BEEP_LOSES_AFTER"), setting("BEEP_SURE"), setting("BEEP_GUESSES"));
    let (blurs, needs) = (setting("BEEP_BLURS"), setting("BEEP_NEEDS"));
    let (send, requests) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in stdin().lock().lines().map_while(|l| l.ok()) {
            let _ = send.send(serde_json::from_str(&line).unwrap());
        }
        std::process::exit(0);
    });
    for request in requests {
        let answer = match request["audio"].as_str() {
            None => json!({ "ready": "beep engine" }),
            Some(file) => {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                let data = &std::fs::read(file).unwrap()[44..];
                let beeps = beeps(data);
                let short = data.len() < 30 * 32_000;
                let confidence = sure.filter(|_| short).unwrap_or(1.);
                let confidence = if needs.is_some_and(|n| (beeps.len() as f64) < n) { 0.5 } else { confidence };
                let blurred = blurs.filter(|_| !short).and_then(|t| beeps.iter().position(|b| (b[0]..b[1]).contains(&t)));
                let words: Vec<_> = beeps.iter().enumerate().filter_map(|(i, b)| {
                    if i > 0 && blurred == Some(i - 1) {
                        return None;
                    }
                    let end = if blurred == Some(i) { beeps[i + 1][1] } else { b[1] };
                    let again = deaf.is_some_and(|d| b[1] >= d);
                    let confidence = if again { guesses? } else { confidence };
                    let (text, confidence) = match (blurred == Some(i), deaf.or(blurs)) {
                        (true, _) => ("The".into(), 0.04),
                        // One short word over and over would pass for an engine that is stuck or lost.
                        (_, Some(_)) => (format!("beep-number-{i}"), confidence),
                        _ => ("beep".into(), confidence),
                    };
                    Some(json!({ "again": again, "words": [{ "text": text, "start": b[0], "end": end, "confidence": confidence }] }))
                }).collect();
                json!({ "language": "en", "segments": words, "voices": if deaf.or(blurs).is_some() { beeps } else { Vec::new() } })
            }
        };
        println!("{answer}");
        stdout().flush().unwrap();
    }
}

fn beeps(data: &[u8]) -> Vec<[f64; 2]> {
    let loud: Vec<usize> = data.chunks_exact(2).enumerate()
        .filter(|(_, b)| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 1500).map(|(i, _)| i).collect();
    loud.chunk_by(|a, b| b - a < 800).filter(|g| g.len() > 100)
        .map(|g| [g[0] as f64 / 16000., g[g.len() - 1] as f64 / 16000.]).collect()
}
