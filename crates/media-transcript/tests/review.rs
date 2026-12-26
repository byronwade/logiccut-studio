//! Problems found by an independent review. Each test fails until its problem is repaired.
//! The ignored ones need a speech engine and Windows' Mark voice:
//!   cargo test --test review -- --ignored --nocapture --test-threads=1
mod common;
use common::*;
use media_transcript::{search::Index, Transcript, Word};
use serde_json::{json, Value};
use std::{path::Path, process::Command};

fn beeps(file: &Path) {
    ffmpeg(&["-f", "lavfi", "-i", "aevalsrc='0.5*sin(2*PI*600*t)*lt(mod(t,2),0.3)':s=16000:d=8", text(file)]);
}

fn spoken(words: &[&str]) -> Index {
    let words = words.iter().enumerate()
        .map(|(i, w)| Word { text: w.to_string(), start: i as f64, end: i as f64 + 0.5, confidence: 1. }).collect();
    Index::new(vec![Transcript { words, ..Default::default() }])
}

/// A recording named part.wav in the chosen folder was overwritten and then deleted.
#[test]
fn a_recording_in_the_output_folder_survives() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let source = dir.path().join("part.wav");
    beeps(&source);
    let before = std::fs::read(&source).unwrap();
    let _ = run("transcribe", dir.path(), &json!({ "source": source }), &[("LOGICCUT_SPEECH_ENGINE", text(&engine))]);
    assert!(std::fs::read(&source).is_ok_and(|now| now == before), "the person's recording was changed or deleted");
}

/// Files the job did not make must never be replaced, whatever they are called.
#[test]
fn other_files_in_the_output_folder_survive() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let source = dir.path().join("a.wav");
    beeps(&source);
    let job = dir.path().join("folder");
    std::fs::create_dir(&job).unwrap();
    let names = ["part.wav", "transcript.json", "transcript.tmp", "progress.json", "engine.log", "lock"];
    for name in names {
        std::fs::write(job.join(name), "mine").unwrap();
    }
    let _ = run("transcribe", &job, &json!({ "source": source }), &[("LOGICCUT_SPEECH_ENGINE", text(&engine))]);
    let lost: Vec<_> = names.into_iter().filter(|n| std::fs::read(job.join(n)).ok().as_deref() != Some(b"mine")).collect();
    assert!(lost.is_empty(), "changed or deleted: {lost:?}");
}

#[test]
fn continuing_a_finished_job_keeps_the_engine_name() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let env = [("LOGICCUT_SPEECH_ENGINE", text(&engine))];
    let source = dir.path().join("a.wav");
    beeps(&source);
    let (one, two) = (dir.path().join("one"), dir.path().join("two"));
    let first = run("transcribe", &one, &json!({ "source": source }), &env).unwrap();
    let second = run("transcribe", &two, &json!({ "source": source, "resume_from": one }), &env).unwrap();
    assert_eq!(second["engine"], first["engine"]);
}

/// Left and right that mirror each other cancel out when they are simply added.
#[test]
fn stereo_with_one_side_inverted_is_still_heard() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let (mono, stereo) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    beeps(&mono);
    ffmpeg(&["-i", text(&mono), "-af", "pan=stereo|c0=c0|c1=-1*c0", text(&stereo)]);
    let result = run("transcribe", &dir.path().join("job"), &json!({ "source": stereo }), &[("LOGICCUT_SPEECH_ENGINE", text(&engine))]).unwrap();
    assert!(result["words"].as_u64().unwrap() > 0, "{result}");
}

/// The search must do steady work per place, however often the words repeat.
#[test]
fn repeated_words_do_not_multiply_the_work() {
    let index = spoken(&["no"; 10_000]);
    let clock = std::time::Instant::now();
    index.search("no no no no no no no no no no no no no no no no", false, 50).unwrap();
    let time = clock.elapsed();
    assert!(time.as_millis() < 500, "{time:?}");
}

#[test]
fn an_accent_matches_however_it_is_stored() {
    assert_eq!(spoken(&["caf\u{e9}"]).search("cafe\u{301}", true, 5).unwrap().total, 1);
}

/// Needs a Python, with or without the engine.
#[test]
#[ignore = "needs Python"]
fn the_helper_never_runs_code_from_the_working_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("wave.py"), "open('ran', 'w').close()\nraise ImportError('planted')").unwrap();
    let python = std::env::var_os("LOGICCUT_PYTHON").unwrap_or_else(|| "python".into());
    let _ = Command::new(python).args(["-B", "-X", "utf8", "-c", include_str!("../src/helper.py")])
        .current_dir(dir.path()).stdin(std::process::Stdio::null()).output().unwrap();
    assert!(!dir.path().join("ran").exists(), "a file in the working folder was run as code");
}

/// Even a folder that this job already owns must not hold the recording itself.
#[test]
fn a_recording_inside_the_job_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let source = dir.path().join("job").join("mine.wav");
    std::fs::create_dir(source.parent().unwrap()).unwrap();
    beeps(&source);
    let error = run("transcribe", source.parent().unwrap(), &json!({ "source": source }), &[("LOGICCUT_SPEECH_ENGINE", text(&engine))]).unwrap_err();
    assert!(error.contains("inside the job folder"), "{error}");
    assert_eq!(std::fs::read_dir(source.parent().unwrap()).unwrap().count(), 1, "nothing may be added either");
}

/// A job stopped right after it took the folder must not lock the person out of it.
#[test]
fn a_folder_with_only_an_empty_lock_can_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let (source, job) = (dir.path().join("a.wav"), dir.path().join("job"));
    beeps(&source);
    std::fs::create_dir(&job).unwrap();
    std::fs::write(job.join("lock"), "").unwrap();
    let env = [("LOGICCUT_SPEECH_ENGINE", text(&engine))];
    assert_eq!(run("transcribe", &job, &json!({ "source": source }), &env).unwrap()["words"], 4);
}

/// Finished parts were reused for a recording with other sound but the same size and date,
/// and when nothing said which recording they came from.
#[test]
fn parts_of_other_sound_are_never_reused() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let env = [("LOGICCUT_SPEECH_ENGINE", text(&engine))];
    let (source, job) = (dir.path().join("a.wav"), dir.path().join("job"));
    beeps(&source);
    run("transcribe", &job, &json!({ "source": source }), &env).unwrap();
    std::fs::remove_file(job.join("receipt.json")).unwrap();
    let file = std::fs::metadata(&source).unwrap();
    let mut data = std::fs::read(&source).unwrap();
    data[100..].fill(0);
    std::fs::write(&source, &data).unwrap();
    std::fs::File::options().write(true).open(&source).unwrap().set_modified(file.modified().unwrap()).unwrap();
    assert_eq!(std::fs::metadata(&source).unwrap().len(), file.len());
    let error = run("transcribe", &job, &json!({ "source": source }), &env).unwrap_err();
    assert!(error.contains("different recording"), "{error}");
    std::fs::remove_file(job.join("job.json")).unwrap();
    let error = run("transcribe", &job, &json!({ "source": source }), &env).unwrap_err();
    assert!(error.contains("already holds other files"), "{error}");
    let error = run("transcribe", &dir.path().join("new"), &json!({ "source": source, "resume_from": job }), &env).unwrap_err();
    assert!(error.contains("different recording"), "{error}");
}

#[test]
fn numbers_match_in_digits_and_in_words() {
    let found = |words: &[&str], query: &str| -> Vec<String> {
        spoken(words).search(query, true, 5).unwrap().hits.into_iter().map(|h| h.text).collect()
    };
    let engine = ["in", "20", "minutes,", "or", "twenty", "five", "minutes", "in", "1995", "for", "$10,000"];
    assert_eq!(found(&engine, "twenty minutes"), ["20 minutes,"]);
    assert_eq!(found(&engine, "20 minutes"), ["20 minutes,"]);
    assert_eq!(found(&engine, "25 minutes"), ["twenty five minutes"]);
    assert_eq!(found(&engine, "in nineteen ninety five"), ["in 1995"]);
    assert_eq!(found(&engine, "ten thousand"), ["$10,000"]);
    assert_eq!(found(&engine, "10000"), ["$10,000"]);
    // "twenty five" holds neither 20 nor 5.
    assert_eq!(found(&engine, "20"), ["20"]);
    assert!(found(&engine, "5").is_empty());
    assert!(found(&engine, "26 minutes").is_empty());
    assert_eq!(found(&["one", "two", "three"], "2"), ["two"]);
}

const MARK: &str = r#"
$ErrorActionPreference='Stop'
[void][Windows.Media.SpeechSynthesis.SpeechSynthesizer,Windows.Media,ContentType=WindowsRuntime]
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$as=[System.WindowsRuntimeSystemExtensions].GetMethods()|?{$_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'}|select -First 1
$s=New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
$s.Voice=[Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices|?{$_.DisplayName -like '*Mark*'}|select -First 1
$s.Options.IncludeWordBoundaryMetadata=$true
$t=$as.MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]).Invoke($null,@($s.SynthesizeSsmlToStreamAsync($env:REVIEW_SSML)))
$r=$t.GetAwaiter().GetResult()
$f=[IO.File]::Create($env:REVIEW_WAV); [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($r).CopyTo($f); $f.Close()
foreach($k in $r.TimedMetadataTracks){ if($k.Id -match 'Word'){ foreach($c in $k.Cues){ $c.StartTime.TotalSeconds.ToString('F4',[cultureinfo]::InvariantCulture)+' '+$c.Text } } }
"#;

/// The engine glues speech together across long pauses, and the first word after a pause was
/// placed before it: 9.7 seconds early here, with a confidence of 0.94.
#[test]
#[ignore = "needs a speech engine and the Mark voice"]
fn words_after_long_pauses_stay_after_them() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("mark.wav");
    let ssml = r#"<speak version="1.0" xmlns="http://www.w3.org/2001/10/synthesis" xml:lang="en-US">Our little boat left the harbor before sunrise. <break time="1500ms"/> The water was calm, and the captain poured hot coffee for everyone on deck. We talked about the weather, the fish, and the long winter behind us. <break time="4000ms"/> Suddenly, a bell rang. <break time="700ms"/> Nobody moved. <break time="9000ms"/> Then the engine stopped and the whole crew looked at each other. I think it was the fuel pump, but I am not sure. Can you hand me the big wrench? No, not that one, the other one. <break time="2500ms"/> Okay. <break time="2500ms"/> We fixed the pump in twenty minutes and the engine started again. On the way home we saw three dolphins next to the boat, and my brother dropped his phone into the sea. <break time="6000ms"/> That is the story of our first trip. If you liked it, tell a friend, and come back on Friday for the next part.</speak>"#;
    let out = Command::new("powershell.exe").args(["-NoProfile", "-Command", MARK])
        .env("REVIEW_SSML", ssml).env("REVIEW_WAV", &wav).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let truth: Vec<(f64, String)> = String::from_utf8_lossy(&out.stdout).lines()
        .filter_map(|l| l.trim().split_once(' ')).map(|(t, w)| (t.parse().unwrap(), w.to_lowercase())).collect();
    let result = run("transcribe", &dir.path().join("job"), &json!({ "source": wav, "language": "en" }), &[]).unwrap();
    let v: Value = serde_json::from_slice(&std::fs::read(result["transcript"].as_str().unwrap()).unwrap()).unwrap();
    let mut wrong = Vec::new();
    // Words said only once in the script, so that no pairing is needed.
    for word in ["suddenly", "nobody", "then", "okay", "fixed", "story", "friday"] {
        let real: Vec<_> = truth.iter().filter(|t| t.1 == word).collect();
        assert_eq!(real.len(), 1, "{word}");
        let heard = v["words"].as_array().unwrap().iter()
            .find(|w| w["text"].as_str().unwrap().to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()) == word).unwrap();
        let off = heard["start"].as_f64().unwrap() - real[0].0;
        println!("{word}: {off:+.2} s, confidence {}", heard["confidence"]);
        if off.abs() > 0.4 {
            wrong.push(word);
        }
    }
    assert!(wrong.is_empty(), "more than 0.4 s off: {wrong:?}");
}
