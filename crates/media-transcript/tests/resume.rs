//! Interrupting and continuing, and what a creator is told when something is missing.
mod common;
use common::*;
use serde_json::{json, Value};
use std::{
    path::Path,
    time::{Duration, Instant, SystemTime},
};

fn beeps(file: &Path, seconds: u32) {
    let sound = format!("aevalsrc='0.5*sin(2*PI*600*t)*lt(mod(t*t/9+t,2.3),0.3)':s=16000:d={seconds}");
    ffmpeg(&["-f", "lavfi", "-i", &sound, text(file)]);
}

fn part_files(job: &Path) -> Vec<(String, SystemTime, Vec<u8>)> {
    let mut list: Vec<_> = std::fs::read_dir(job.join("parts")).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .map(|e| (e.file_name().into_string().unwrap(), e.metadata().unwrap().modified().unwrap(), std::fs::read(e.path()).unwrap()))
        .collect();
    list.sort();
    list
}

fn words(result: &Value) -> Value {
    let v: Value = serde_json::from_slice(&std::fs::read(result["transcript"].as_str().unwrap()).unwrap()).unwrap();
    json!([v["words"], v["segments"], v["language"], v["engine"]])
}

#[test]
fn a_killed_job_continues_without_redoing_finished_parts() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("long.wav");
    beeps(&source, 100);
    let engine = beep_engine();
    let config = json!({ "source": source, "part_seconds": 10 });
    let pid_file = dir.path().join("pid");
    let env = [("LOGICCUT_SPEECH_ENGINE", text(&engine)), ("BEEP_DELAY_MS", "400"), ("BEEP_PID_FILE", text(&pid_file))];

    let whole = run("transcribe", &dir.path().join("whole"), &config, &env).unwrap();
    assert_eq!(whole["resumed_parts"], 0);
    let total = whole["parts"].as_u64().unwrap() as usize;
    assert!(total >= 10);

    let job = dir.path().join("killed");
    let mut child = start("transcribe", &job, &config, &env);
    let limit = Instant::now() + Duration::from_secs(120);
    while part_files(&job).len() < 4 {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let engine_pid = std::fs::read_to_string(&pid_file).unwrap().parse().unwrap();
    assert!(!alive(engine_pid), "the speech engine kept running after the job was killed");
    let before = part_files(&job);
    assert!(before.len() >= 4 && before.len() < total);
    assert!(!job.join("receipt.json").exists());

    // Continue in a new folder, as the app would, and leave the old one as it was.
    let copy = dir.path().join("continued");
    let mut from = config.clone();
    from["resume_from"] = json!(job);
    let continued = run("transcribe", &copy, &from, &env).unwrap();
    assert_eq!(continued["resumed_parts"], before.len());
    assert_eq!(words(&continued), words(&whole));
    assert_eq!(part_files(&job), before);

    // Continue in the same folder.
    let resumed = run("transcribe", &job, &config, &env).unwrap();
    assert_eq!(resumed["resumed_parts"], before.len());
    assert_eq!(part_files(&job)[..before.len()], before[..], "finished parts were rewritten");
    assert_eq!(words(&resumed), words(&whole));
    println!("{total} parts, {} kept after the kill", before.len());
}

#[test]
fn damaged_or_foreign_parts_are_never_used() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.wav");
    beeps(&source, 40);
    let engine = beep_engine();
    let env = [("LOGICCUT_SPEECH_ENGINE", text(&engine))];
    let config = json!({ "source": source, "part_seconds": 10 });
    let first = run("transcribe", &dir.path().join("one"), &config, &env).unwrap();
    let job = dir.path().join("one");
    assert!(run("transcribe", &job, &config, &env).unwrap_err().contains("already holds a result"));

    std::fs::remove_file(job.join("receipt.json")).unwrap();
    std::fs::write(job.join("parts/00001.json"), "{\"from\": 12").unwrap();
    let again = run("transcribe", &job, &config, &env).unwrap();
    assert_eq!(again["resumed_parts"], 1);
    assert_eq!(words(&again), words(&first));

    std::fs::remove_file(job.join("receipt.json")).unwrap();
    beeps(&source, 41);
    let error = run("transcribe", &job, &config, &env).unwrap_err();
    assert!(error.contains("different recording"), "{error}");
}

#[test]
fn problems_are_explained_plainly() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.wav");
    beeps(&source, 5);
    let folder = |n: &str| dir.path().join(n);
    let empty = folder("empty");
    std::fs::create_dir(&empty).unwrap();
    let config = json!({ "source": source });
    let no_model = [("HF_HUB_CACHE", text(&empty)), ("LOGICCUT_SPEECH_MODEL", "small")];
    assert_eq!(run("transcribe", &folder("1"), &config, &no_model).unwrap_err(), "The speech model \"small\" is not installed");

    let mut c = std::process::Command::new(BIN);
    c.arg("transcribe").arg(folder("0")).env("HF_HUB_CACHE", &empty).env_remove("LOGICCUT_SPEECH_MODEL");
    let mut child = c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &config).unwrap();
    let said = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(said.contains("No speech model is installed"), "{said}");

    let model = folder("model");
    std::fs::create_dir(&model).unwrap();
    for f in ["model.bin", "config.json", "tokenizer.json"] {
        std::fs::write(model.join(f), "{}").unwrap();
    }
    let missing = folder("no-python.exe");
    let env = [("LOGICCUT_SPEECH_MODEL", text(&model)), ("LOGICCUT_PYTHON", text(&missing))];
    assert!(run("transcribe", &folder("2"), &config, &env).unwrap_err().starts_with("No speech engine is installed"));
    // A program that starts and says nothing useful, as the Windows Store's Python stub does.
    let env = [("LOGICCUT_SPEECH_MODEL", text(&model)), ("LOGICCUT_PYTHON", "where.exe")];
    assert!(run("transcribe", &folder("3"), &config, &env).unwrap_err().starts_with("No speech engine is installed"));

    let silent = folder("silent.mp4");
    ffmpeg(&["-f", "lavfi", "-i", "color=s=64x64:d=1", text(&silent)]);
    let error = run("transcribe", &folder("4"), &json!({ "source": silent }), &env).unwrap_err();
    assert_eq!(error, "This recording has no sound to transcribe");
    for (key, value) in [("language", json!("English")), ("device", json!("tpu")), ("track", json!(3)), ("part_seconds", json!(1))] {
        let mut bad = config.clone();
        bad[key] = value;
        run("transcribe", &folder(key), &bad, &env).unwrap_err();
    }
}
