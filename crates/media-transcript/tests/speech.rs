//! The real speech engine on spoken fixtures with a known script. Not run by default,
//! because it needs an installed engine and model:
//!   set LOGICCUT_PYTHON=<python with faster-whisper>
//!   set LOGICCUT_SPEECH_MODEL=<name or folder>
//!   cargo test --test speech -- --ignored --nocapture --test-threads=1 <test name>
//! The voices are Windows' own synthetic ones. Real speech is harder than this.
mod common;
use common::*;
use serde_json::{json, Value};
use std::{
    net::TcpListener,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

const RATE: f64 = 16_000.;

struct Speech {
    sound: Vec<f64>,
    /// When each word starts, as the voice itself reports it.
    words: Vec<(f64, String)>,
}

fn speak(dir: &Path, script: &str, voice: &str) -> Speech {
    speak_at(dir, script, voice, 0)
}

fn speak_at(dir: &Path, script: &str, voice: &str, rate: i32) -> Speech {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let (wav, words) = (dir.join(format!("{script}.wav")), dir.join(format!("{script}.words")));
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(tests.join("speak.ps1"))
        .arg("-Text").arg(tests.join(format!("{script}.txt"))).args(["-Voice", voice])
        .arg("-Wav").arg(&wav).arg("-Words").arg(&words).args(["-Rate", &rate.to_string()]).status().unwrap();
    assert!(status.success(), "This Windows has no {voice} voice");
    let data = ffmpeg(&["-i", text(&wav), "-f", "s16le", "-ar", "16000", "-ac", "1", "-"]);
    let list = std::fs::read_to_string(words).unwrap();
    Speech {
        sound: data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.).collect(),
        words: list.lines().map(|l| l.split_once('\t').unwrap()).map(|(t, w)| (t.parse().unwrap(), w.into())).collect(),
    }
}

fn main_voice(dir: &Path) -> Speech {
    speak(dir, "script-main", "Microsoft David Desktop")
}

/// Loudness of the parts that are not silent.
fn level(sound: &[f64]) -> f64 {
    let loud: Vec<_> = sound.iter().filter(|s| s.abs() > 0.005).map(|s| s * s).collect();
    (loud.iter().sum::<f64>() / loud.len() as f64).sqrt()
}

/// Steady hiss with the top end rolled off, like a fan or an air conditioner.
fn noise(length: usize) -> Vec<f64> {
    let mut seed = 99u64;
    let white: Vec<f64> = (0..length + 8).map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as f64 / u64::MAX as f64 - 0.5
    }).collect();
    white.windows(8).take(length).map(|w| w.iter().sum()).collect()
}

fn mix(a: &[f64], b: &[f64], decibels: f64) -> Vec<f64> {
    let gain = level(a) / level(b) * 10f64.powf(-decibels / 20.);
    let sum: Vec<f64> = a.iter().zip(b.iter().cycle()).map(|(a, b)| a + b * gain).collect();
    let peak = sum.iter().fold(0.98f64, |m, s| m.max(s.abs()));
    sum.iter().map(|s| s * 0.98 / peak).collect()
}

fn save(file: &Path, sound: &[f64]) {
    let raw = file.with_extension("raw");
    let data: Vec<u8> = sound.iter().flat_map(|s| ((s * 32767.) as i16).to_le_bytes()).collect();
    std::fs::write(&raw, data).unwrap();
    ffmpeg(&["-f", "s16le", "-ar", "16000", "-ac", "1", "-i", text(&raw), text(file)]);
}

fn load(result: &Value) -> Value {
    serde_json::from_slice(&std::fs::read(result["transcript"].as_str().unwrap()).unwrap()).unwrap()
}

fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Word errors (changed + missing + added) by least edits, and the pairs of words that agree.
fn compare(truth: &[String], heard: &[String]) -> (usize, Vec<(usize, usize)>) {
    let mut cost = vec![vec![0usize; heard.len() + 1]; truth.len() + 1];
    for i in 0..=truth.len() {
        for j in 0..=heard.len() {
            cost[i][j] = match (i, j) {
                (0, n) | (n, 0) => n,
                _ => (cost[i - 1][j - 1] + usize::from(truth[i - 1] != heard[j - 1]))
                    .min(cost[i - 1][j] + 1).min(cost[i][j - 1] + 1),
            };
        }
    }
    let (mut i, mut j, mut pairs) = (truth.len(), heard.len(), Vec::new());
    while i > 0 && j > 0 {
        let same = truth[i - 1] == heard[j - 1];
        if cost[i][j] == cost[i - 1][j - 1] + usize::from(!same) {
            if same {
                pairs.push((i - 1, j - 1));
            }
            (i, j) = (i - 1, j - 1);
        } else if cost[i][j] == cost[i - 1][j] + 1 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    (cost[truth.len()][heard.len()], pairs)
}

/// Transcribe, print the measurements and return the share of words that were wrong.
/// SPEECH_PART_SECONDS sets how often the recording is cut, to see what cuts cost.
fn measure(name: &str, dir: &Path, sound: &[f64], truth: &[(f64, String)]) -> f64 {
    let file = dir.join(format!("{name}.wav"));
    save(&file, sound);
    let part = std::env::var("SPEECH_PART_SECONDS").map_or(120., |s| s.parse::<f64>().unwrap());
    let config = json!({ "source": file, "language": "en", "part_seconds": part });
    let result = run("transcribe", &dir.join(name), &config, &[]).unwrap();
    let transcript = load(&result);
    let words = transcript["words"].as_array().unwrap();
    let heard: Vec<_> = words.iter().map(|w| plain(w["text"].as_str().unwrap())).collect();
    let script: Vec<_> = truth.iter().map(|w| plain(&w.1)).collect();
    let (errors, pairs) = compare(&script, &heard);
    let mut late: Vec<f64> = pairs.iter().map(|&(i, j)| words[j]["start"].as_f64().unwrap() - truth[i].0).collect();
    late.sort_by(f64::total_cmp);
    let mut off: Vec<f64> = late.iter().map(|e| e.abs()).collect();
    off.sort_by(f64::total_cmp);
    let rate = errors as f64 / script.len() as f64;
    println!(
        "{name}: {} {} threads 4, {} part(s), {errors} errors in {} words = {:.1}% | start time error middle {:.0} ms, 95% within {:.0} ms, worst {:.0} ms, lean {:+.0} ms over {} words | {:.1}x real time",
        result["model"], result["device"], result["parts"], script.len(), rate * 100., off[off.len() / 2] * 1000., off[off.len() * 95 / 100] * 1000.,
        off[off.len() - 1] * 1000., late[late.len() / 2] * 1000., off.len(), result["times_real_time"].as_f64().unwrap(),
    );
    assert!(off[off.len() / 2] < 0.15);
    rate
}

#[test]
#[ignore = "needs a speech engine"]
fn clean() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    // Check the voice's own word times before trusting them: after a pause, sound must begin there.
    let gaps: Vec<f64> = voice.words.iter().filter_map(|(t, _)| {
        let at = (t * RATE) as usize;
        let quiet = |s: &[f64]| s.iter().all(|v| v.abs() < 0.004);
        (at > 3200 && quiet(&voice.sound[at - 3200..at - 400])).then(|| {
            voice.sound[at - 400..].iter().position(|v| v.abs() > 0.01).unwrap() as f64 / RATE - 0.025
        })
    }).collect();
    assert!(gaps.len() > 20 && gaps.iter().all(|g| g.abs() < 0.15), "{gaps:?}");
    assert!(measure("clean", dir.path(), &voice.sound, &voice.words) < 0.05);
}

#[test]
#[ignore = "needs a speech engine"]
fn noisy() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    let sound = mix(&voice.sound, &noise(voice.sound.len()), 10.);
    assert!(measure("noise-10dB-below", dir.path(), &sound, &voice.words) < 0.1);
}

#[test]
#[ignore = "needs a speech engine"]
fn very_noisy() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    let sound = mix(&voice.sound, &noise(voice.sound.len()), 0.);
    assert!(measure("noise-as-loud", dir.path(), &sound, &voice.words) < 0.2);
}

/// The voice detector used to cut whole sentences out of fast speech in loud noise, and nothing
/// said so. Some words are still lost here, so the person must be told.
#[test]
#[ignore = "needs a speech engine"]
fn fast_and_very_noisy() {
    let dir = tempfile::tempdir().unwrap();
    let voice = speak_at(dir.path(), "script-main", "Microsoft David Desktop", 3);
    let sound = mix(&voice.sound, &noise(voice.sound.len()), 0.);
    let rate = measure("fast-in-noise-as-loud", dir.path(), &sound, &voice.words);
    let receipt: Value = serde_json::from_slice(&std::fs::read(dir.path().join("fast-in-noise-as-loud/receipt.json")).unwrap()).unwrap();
    println!("warnings: {}", receipt["warnings"]);
    assert!(receipt["warnings"].to_string().contains("nearly as loud as the voice"));
    assert!(rate < 0.25);
}

/// Over music there is no quiet to measure, so words after a pause started up to 2 seconds early.
#[test]
#[ignore = "needs a speech engine"]
fn words_over_music_start_with_the_voice() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    let chords = [[220., 277., 330.], [196., 247., 294.], [175., 220., 262.], [165., 208., 247.]];
    let music: Vec<f64> = (0..voice.sound.len()).map(|i| {
        let t = i as f64 / RATE;
        let tone = |f: f64| [(1., 1.), (2., 0.4), (3., 0.2)].iter().map(|(n, g)| g * (std::f64::consts::TAU * f * n * t).sin()).sum::<f64>();
        chords[(t / 2.) as usize % 4].iter().map(|f| tone(*f)).sum()
    }).collect();
    measure("music-6dB-below", dir.path(), &mix(&voice.sound, &music, 6.), &voice.words);
    let v: Value = serde_json::from_slice(&std::fs::read(dir.path().join("music-6dB-below/transcript.json")).unwrap()).unwrap();
    let words = v["words"].as_array().unwrap();
    let heard: Vec<_> = words.iter().map(|w| plain(w["text"].as_str().unwrap())).collect();
    let script: Vec<_> = voice.words.iter().map(|w| plain(&w.1)).collect();
    let doubted = v["uncertain_times"].as_array().unwrap();
    let early: Vec<_> = compare(&script, &heard).1.into_iter()
        .filter(|&(i, j)| (words[j]["start"].as_f64().unwrap() - voice.words[i].0).abs() > 0.3)
        .map(|(_, j)| (heard[j].as_str(), doubted.contains(&json!(j)))).collect();
    println!("more than 0.3 s off, and whether marked as uncertain: {early:?}");
    assert!(early.is_empty());
}

/// Where a clean scene turned into a noisy one, the engine stopped early and skipped the rest of
/// its 30 seconds, so whole sentences were lost.
#[test]
#[ignore = "needs a speech engine"]
fn a_noisy_scene_after_a_clean_one_keeps_its_sentences() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    let loud = mix(&voice.sound, &noise(voice.sound.len()), 0.);
    for clean_seconds in [15., 40., 70.] {
        let clean: Vec<_> = voice.words.iter().filter(|w| w.0 < clean_seconds).cloned().collect();
        let end = voice.words[clean.len()].0 - 0.05;
        let sound = [&voice.sound[..(end * RATE) as usize], &loud[..]].concat();
        let length = (end * RATE).floor() / RATE;
        let truth: Vec<_> = clean.into_iter().chain(voice.words.iter().map(|w| (w.0 + length, w.1.clone()))).collect();
        let name = format!("{clean_seconds}-clean-then-noise");
        let rate = measure(&name, dir.path(), &sound, &truth);
        let receipt: Value = serde_json::from_slice(&std::fs::read(dir.path().join(name).join("receipt.json")).unwrap()).unwrap();
        println!("missed {}, noisy {}", receipt["missed"], receipt["noisy"]);
        assert!(rate < 0.06, "{rate}");
        assert!((receipt["noisy"][0][0].as_f64().unwrap() - length).abs() < 4.);
    }
}

fn other_voice(dir: &Path) -> Speech {
    let mut other = speak(dir, "script-other", "Microsoft Zira Desktop");
    other.sound.extend([0.; 16_000]);
    other
}

#[test]
#[ignore = "needs a speech engine"]
fn overlap() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, other) = (main_voice(dir.path()), other_voice(dir.path()));
    let sound = mix(&voice.sound, &other.sound, 6.);
    assert!(measure("second-voice-6dB-below", dir.path(), &sound, &voice.words) < 0.15);
}

/// Two people equally loud, all the time. Reported, not judged: no engine here separates voices.
#[test]
#[ignore = "needs a speech engine"]
fn equal_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, other) = (main_voice(dir.path()), other_voice(dir.path()));
    let sound = mix(&voice.sound, &other.sound, 0.);
    measure("second-voice-as-loud", dir.path(), &sound, &voice.words);
}

#[test]
#[ignore = "needs a speech engine"]
fn silence_and_noise_hold_no_words() {
    let dir = tempfile::tempdir().unwrap();
    let hiss: Vec<f64> = noise(60 * 16_000).iter().map(|s| s * 0.1).collect();
    for (name, sound) in [("silence", vec![0.; 60 * 16_000]), ("hiss", hiss)] {
        let file = dir.path().join(format!("{name}.wav"));
        save(&file, &sound);
        let result = run("transcribe", &dir.path().join(name), &json!({ "source": file }), &[]).unwrap();
        println!("{name}: {} words, {}", result["words"], result["warnings"]);
        assert_eq!(result["words"], 0);
        assert_eq!(result["warnings"], json!(["No speech was found."]));
    }
}

/// Speech played backward is all voice and no words, so every second listen is in vain. Text here
/// would be invented.
#[test]
#[ignore = "needs a speech engine"]
fn voices_without_words_get_none() {
    let dir = tempfile::tempdir().unwrap();
    let backward = |mut s: Speech| { s.sound.reverse(); s.sound };
    let crowd = mix(&backward(main_voice(dir.path())), &backward(other_voice(dir.path())), 0.);
    let file = dir.path().join("crowd.wav");
    save(&file, &crowd[..60 * 16_000]);
    let result = run("transcribe", &dir.path().join("job"), &json!({ "source": file }), &[]).unwrap();
    println!("backward voices: {} words, missed {}", result["words"], result["missed"]);
    assert_eq!(result["words"], 0);
    assert!(!result["missed"].as_array().unwrap().is_empty());
}

/// Speak, film, transcribe, search, and look at which numbered picture is on screen.
#[test]
#[ignore = "needs a speech engine"]
fn found_words_seek_the_right_frame() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    let (wav, video) = (dir.path().join("voice.wav"), dir.path().join("video.mp4"));
    save(&wav, &voice.sound);
    ffmpeg(&["-f", "lavfi", "-i", "color=s=128x16:r=30000/1001", "-i", text(&wav), "-vf", NUMBERED, "-shortest",
        "-c:v", "libx264", "-crf", "8", "-c:a", "aac", text(&video)]);
    let result = run("transcribe", &dir.path().join("job"), &json!({ "source": video, "language": "en" }), &[]).unwrap();
    let frames = drawn_frames(&video);
    let script: Vec<_> = voice.words.iter().map(|w| plain(&w.1)).collect();
    let queries = ["lantern", "camera is level", "microphone", "keep your fingers", "sand the edges", "answer a question",
        "glue the frame", "leave it overnight", "brush on the oil", "candle inside", "garden bench", "micorphone"];
    let mut off = Vec::new();
    for (i, query) in queries.iter().enumerate() {
        let config = json!({ "transcripts": [result["transcript"]], "query": query });
        let found = run("search", &dir.path().join(format!("s{i}")), &config, &[]).unwrap();
        let hit = &found["hits"][0];
        let shown = on_screen(&frames, hit["frame"]["seek"].as_f64().unwrap());
        assert_eq!(hit["frame"]["number"], shown, "{query}");
        assert_eq!(shown, on_screen(&frames, hit["start"].as_f64().unwrap()), "{query}");
        let spoken: Vec<_> = if i == 11 { vec!["microphone".into()] } else { query.split(' ').map(String::from).collect() };
        let at = script.windows(spoken.len()).position(|w| w == spoken).unwrap();
        let truth = on_screen(&frames, voice.words[at].0);
        off.push(shown as i64 - truth as i64);
        println!("{query}: frame {shown}, word begins in frame {truth}");
    }
    println!("frames away from the true word start: {off:?}");
    assert!(off.iter().all(|o| o.abs() <= 15));
}

fn children(of: u32) -> Vec<u32> {
    let script = "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId) $($_.ParentProcessId)\" }";
    let out = Command::new("powershell.exe").args(["-NoProfile", "-Command", script]).output().unwrap();
    let all: Vec<(u32, u32)> = String::from_utf8_lossy(&out.stdout).lines()
        .filter_map(|l| l.trim().split_once(' ')).map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).collect();
    let mut found = vec![of];
    let mut i = 0;
    while i < found.len() {
        let parent = found[i];
        found.extend(all.iter().filter(|p| p.1 == parent).map(|p| p.0));
        i += 1;
    }
    found.split_off(1)
}

#[test]
#[ignore = "needs a speech engine"]
fn the_real_engine_continues_after_a_kill() {
    let dir = tempfile::tempdir().unwrap();
    let voice = main_voice(dir.path());
    let file = dir.path().join("voice.wav");
    save(&file, &voice.sound);
    let config = json!({ "source": file, "part_seconds": 20 });
    // Any attempt to reach the internet would also have to get past a proxy that is not there.
    let env = [("HTTPS_PROXY", "http://127.0.0.1:9"), ("HTTP_PROXY", "http://127.0.0.1:9")];
    let whole = run("transcribe", &dir.path().join("whole"), &config, &env).unwrap();

    let job = dir.path().join("killed");
    let mut child = start("transcribe", &job, &config, &env);
    let limit = Instant::now() + Duration::from_secs(60);
    while !job.join("parts/00001.json").exists() {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(20));
    }
    let helpers = children(child.id());
    assert!(!helpers.is_empty());
    child.kill().unwrap();
    child.wait().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(helpers.iter().all(|p| !alive(*p)), "speech helpers {helpers:?} outlived the job");
    let resumed = run("transcribe", &job, &config, &env).unwrap();
    let kept = resumed["resumed_parts"].as_u64().unwrap();
    assert!(kept >= 2 && kept < resumed["parts"].as_u64().unwrap());
    let (a, b) = (load(&whole), load(&resumed));
    assert_eq!(a["words"], b["words"], "an interrupted job must give the same words");
    println!("{kept} of {} parts kept, {} words, same as without the kill", resumed["parts"], resumed["words"]);
}

/// Python is there but the engine is not, the most likely gap on a new PC.
#[test]
#[ignore = "needs a speech engine"]
fn python_without_the_engine_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("faster_whisper.py"), "raise ImportError('not here')").unwrap();
    let file = dir.path().join("a.wav");
    save(&file, &[0.; 16_000]);
    let error = run("transcribe", &dir.path().join("job"), &json!({ "source": file }), &[("PYTHONPATH", text(dir.path()))]).unwrap_err();
    assert!(error.starts_with("No speech engine is installed"), "{error}");
}

/// A Python that cannot start, and models that are damaged, must be explained in plain words.
#[test]
#[ignore = "needs a speech engine"]
fn a_broken_engine_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.wav");
    save(&file, &[0.; 16_000]);
    let config = json!({ "source": file });
    let nowhere = dir.path().join("nowhere");
    let error = run("transcribe", &dir.path().join("1"), &config, &[("PYTHONHOME", text(&nowhere))]).unwrap_err();
    println!("{error}");
    assert!(error.starts_with("Python is installed but cannot start"), "{error}");
    let model = dir.path().join("model");
    std::fs::create_dir(&model).unwrap();
    for name in ["model.bin", "config.json", "tokenizer.json"] {
        std::fs::write(model.join(name), "{").unwrap();
    }
    let error = run("transcribe", &dir.path().join("2"), &config, &[("LOGICCUT_SPEECH_MODEL", text(&model))]).unwrap_err();
    println!("{error}");
    assert!(error.starts_with("The speech model cannot be loaded. It may be damaged."), "{error}");
    let log = std::fs::read_to_string(dir.path().join("2/engine.log")).unwrap();
    assert!(log.contains("Traceback"), "the technical reason is kept: {log}");
}

#[test]
#[ignore = "needs a speech engine"]
fn the_helper_cannot_open_a_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let helper = include_str!("../src/helper.py");
    let guard = helper.split("requests = queue.Queue()").next().unwrap();
    let attempt = format!("import socket\ntry:\n    socket.create_connection(('127.0.0.1', {port}), 2)\n    answer('connected')\nexcept OSError as e:\n    answer(str(e))\n");
    let python = std::env::var_os("LOGICCUT_PYTHON").unwrap_or_else(|| "python".into());
    let out = Command::new(python).args(["-B", "-c", &format!("{guard}{attempt}")]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(said.contains("may not use the network"), "{said}");
    assert!(listener.accept().is_err());
}
