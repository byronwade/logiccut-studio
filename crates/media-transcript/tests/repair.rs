//! Sentences the engine lost, noise that clean sound hid, and folders left by a job stopped at once.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Beeps of 0.7 seconds, one every 2 seconds, with hiss between two times.
fn beeps(file: &Path, seconds: u32, hiss: [u32; 2]) {
    let sound = format!(
        "aevalsrc='0.4*sin(2*PI*600*t)*lt(mod(t,2),0.7)+0.35*(2*random(0)-1)*between(t,{},{})':s=16000:d={seconds}",
        hiss[0], hiss[1]
    );
    ffmpeg(&["-f", "lavfi", "-i", &sound, text(file)]);
}

fn transcript(result: &Value) -> Value {
    serde_json::from_slice(&std::fs::read(result["transcript"].as_str().unwrap()).unwrap()).unwrap()
}

fn starts(result: &Value) -> Vec<f64> {
    transcript(result)["words"].as_array().unwrap().iter().map(|w| w["start"].as_f64().unwrap()).collect()
}

struct Setup {
    dir: tempfile::TempDir,
    source: PathBuf,
    engine: PathBuf,
}

fn setup(seconds: u32, hiss: [u32; 2]) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.wav");
    beeps(&source, seconds, hiss);
    Setup { dir, source, engine: beep_engine() }
}

impl Setup {
    fn go(&self, name: &str, env: &[(&str, &str)]) -> Result<Value, String> {
        let mut all = vec![("LOGICCUT_SPEECH_ENGINE", text(&self.engine))];
        all.extend(env);
        run("transcribe", &self.dir.path().join(name), &json!({ "source": self.source }), &all)
    }
}

#[test]
fn a_lost_stretch_is_heard_again_on_its_own() {
    let s = setup(56, [0, 0]);
    let whole = s.go("whole", &[]).unwrap();
    // This engine hears 40 seconds of any recording, so the last 16 are lost at first.
    let lossy = s.go("lossy", &[("BEEP_LOSES_AFTER", "40")]).unwrap();
    assert_eq!(lossy["words"], 28);
    for (a, b) in starts(&whole).iter().zip(starts(&lossy)) {
        assert!((a - b).abs() < 0.01, "{a} became {b}");
    }
    assert_eq!(lossy["missed"], json!([]));
    assert_eq!(lossy["warnings"], json!([]));
}

#[test]
fn unsure_words_never_fill_a_gap() {
    let s = setup(56, [0, 0]);
    let unsure = s.go("unsure", &[("BEEP_LOSES_AFTER", "40"), ("BEEP_SURE", "0.36")]).unwrap();
    assert_eq!(unsure["words"], 20);
    assert_eq!(unsure["missed"].as_array().unwrap().len(), 8);
    assert!(unsure["warnings"][0].as_str().unwrap().contains("Listen at 0:40, 0:42"), "{}", unsure["warnings"]);
}

/// The engine's own second try within a recording follows the same rule.
#[test]
fn guesses_count_only_when_sure() {
    let s = setup(56, [0, 0]);
    let go = |name, guess| s.go(name, &[("BEEP_LOSES_AFTER", "40"), ("BEEP_SURE", "0.36"), ("BEEP_GUESSES", guess)]).unwrap();
    let poor = go("poor", "0.6");
    assert_eq!((&poor["words"], poor["missed"].as_array().unwrap().len()), (&json!(20), 8));
    let good = go("good", "0.8");
    assert_eq!((&good["words"], &good["missed"]), (&json!(28), &json!([])));
}

/// A word the engine is hardly sure of used to count as proof that its place was heard, so clean
/// speech was lost without a warning.
#[test]
fn a_word_that_is_hardly_sure_does_not_hide_lost_speech() {
    let s = setup(56, [0, 0]);
    let blurred = s.go("blurred", &[("BEEP_BLURS", "20.3")]).unwrap();
    let texts = transcript(&blurred)["words"].as_array().unwrap().iter().filter(|w| w["text"] == "The").count();
    assert_eq!((&blurred["words"], texts, &blurred["missed"]), (&json!(28), 0, &json!([])));
    // Heard no better the second time, it is kept and both beeps under it are listed.
    let poor = s.go("poor", &[("BEEP_BLURS", "20.3"), ("BEEP_SURE", "0.6")]).unwrap();
    let missed = poor["missed"].as_array().unwrap();
    assert_eq!((&poor["words"], missed.len()), (&json!(27), 2), "{missed:?}");
    assert!((missed[0][0].as_f64().unwrap() - 20.).abs() < 0.1, "{missed:?}");
    assert!(poor["warnings"][0].as_str().unwrap().contains("Listen at 0:20, 0:22."), "{}", poor["warnings"]);
}

/// Some sentences are heard only together with the words around them.
#[test]
fn a_short_stretch_is_heard_again_with_the_words_around_it() {
    let s = setup(56, [0, 0]);
    let result = s.go("job", &[("BEEP_BLURS", "20.3"), ("BEEP_NEEDS", "3")]).unwrap();
    assert!(transcript(&result)["words"].as_array().unwrap().iter().all(|w| w["text"] != "The"));
    assert_eq!((&result["words"], &result["missed"]), (&json!(28), &json!([])));
}

/// A stretch that stays silent on the second listen is listed, and is not tried for ever.
#[test]
fn a_stretch_that_stays_lost_is_listed() {
    let s = setup(56, [0, 0]);
    let deaf = s.go("deaf", &[("BEEP_LOSES_AFTER", "0")]).unwrap();
    assert_eq!(deaf["words"], 0);
    assert_eq!(deaf["missed"].as_array().unwrap().len(), 28);
}

/// Noise was judged over a whole part, so clean sound in the same part hid it.
#[test]
fn noise_after_clean_sound_is_reported_with_its_times() {
    let s = setup(100, [40, 70]);
    let result = s.go("job", &[]).unwrap();
    let noisy = transcript(&result)["noisy"].clone();
    assert_eq!(noisy, result["noisy"]);
    let [place] = &noisy.as_array().unwrap()[..] else { panic!("{noisy}") };
    let (from, to) = (place[0].as_f64().unwrap(), place[1].as_f64().unwrap());
    assert!((from - 40.).abs() <= 1.5 && (to - 70.).abs() <= 1.5, "{noisy}");
    let said = result["warnings"].to_string();
    assert!(said.contains("nearly as loud as the voice at 0:"), "{said}");

    // The same noise over a cut between two parts is still one place.
    let config = json!({ "source": s.source, "part_seconds": 60 });
    let cut = run("transcribe", &s.dir.path().join("cut"), &config, &[("LOGICCUT_SPEECH_ENGINE", text(&s.engine))]).unwrap();
    assert_eq!(cut["parts"], 2);
    assert_eq!(cut["noisy"].as_array().unwrap().len(), 1, "{}", cut["noisy"]);

    let clean = setup(100, [0, 0]).go("job", &[]).unwrap();
    assert_eq!((&clean["noisy"], &clean["warnings"]), (&json!([]), &json!([])));
}

/// A job killed while it wrote its first file left job.tmp, and its folder was refused for good.
#[test]
fn a_folder_with_only_this_jobs_first_files_can_be_used() {
    let s = setup(8, [0, 0]);
    s.go("done", &[]).unwrap();
    let identity = std::fs::read(s.dir.path().join("done/job.json")).unwrap();
    let mut other = identity.clone();
    let last = other.len() - 3;
    other[last] ^= 1;
    let leave = |name: &str, lock: Option<&str>, data: &[u8]| {
        let job = s.dir.path().join(name);
        std::fs::create_dir(&job).unwrap();
        lock.inspect(|l| std::fs::write(job.join("lock"), l).unwrap());
        std::fs::write(job.join("job.tmp"), data).unwrap();
    };
    for (name, size) in [("empty", 0), ("half", identity.len() / 2), ("full", identity.len())] {
        leave(name, Some(""), &identity[..size]);
        assert_eq!(s.go(name, &[]).unwrap()["words"], 4, "{name}");
        assert!(!s.dir.path().join(name).join("job.tmp").exists());
    }
    // A power cut can leave zeros where the rest of the file, or all of it, should be.
    let zeros = vec![0; identity.len()];
    let half = [&identity[..40], &zeros[40..]].concat();
    for (name, data) in [("zeros", &zeros), ("half-zeros", &half)] {
        leave(name, Some(""), data);
        assert_eq!(s.go(name, &[]).unwrap()["words"], 4, "{name}");
    }
    let longer = [&identity[..], b" "].concat();
    let more_zeros = [&zeros[..], b"\0"].concat();
    let foreign = [b"mine", &zeros[4..]].concat();
    let cases: [(&str, Option<&str>, &[u8]); 8] = [
        ("more-zeros", Some(""), &more_zeros), ("foreign-zeros", Some(""), &foreign), ("unlocked-zeros", None, &zeros),
        ("mine", Some(""), b"mine"), ("other", Some(""), &other), ("longer", Some(""), &longer),
        ("unlocked", None, &identity), ("full-lock", Some("mine"), &identity),
    ];
    for (name, lock, data) in cases {
        leave(name, lock, data);
        assert!(s.go(name, &[]).unwrap_err().contains("already holds other files"), "{name}");
        let job = s.dir.path().join(name);
        assert_eq!(std::fs::read(job.join("job.tmp")).unwrap(), data, "{name}");
        assert_eq!(std::fs::read_dir(&job).unwrap().count(), 1 + usize::from(lock.is_some()), "{name}");
    }
    // One file that is not the job's own is enough to refuse.
    leave("mixed", Some(""), &identity);
    std::fs::write(s.dir.path().join("mixed/notes.txt"), "mine").unwrap();
    s.go("mixed", &[]).unwrap_err();
}

/// A power cut can leave job.json at its full length with nothing but zeros in it.
#[test]
fn a_folder_whose_job_file_is_zeros_can_be_used() {
    let s = setup(8, [0, 0]);
    s.go("done", &[]).unwrap();
    let done = s.dir.path().join("done");
    let identity = std::fs::read(done.join("job.json")).unwrap();
    let part = std::fs::read(done.join("parts/00000.json")).unwrap();
    let zeros = vec![0; identity.len()];
    let half = [&identity[..40], &zeros[40..]].concat();
    let leave = |name: &str, data: &[u8], lock: bool, parts: bool| {
        let job = s.dir.path().join(name);
        std::fs::create_dir(&job).unwrap();
        std::fs::write(job.join("job.json"), data).unwrap();
        if lock {
            std::fs::write(job.join("lock"), "").unwrap();
        }
        if parts {
            std::fs::create_dir(job.join("parts")).unwrap();
        }
        job
    };
    for (name, data, parts) in [("zeros", &zeros, false), ("zeros-parts", &zeros, true), ("half", &half, true)] {
        let job = leave(name, data, true, parts);
        assert_eq!(s.go(name, &[]).unwrap()["words"], 4, "{name}");
        assert_eq!(std::fs::read(job.join("job.json")).unwrap(), identity, "{name}");
    }
    let refused = |name: &str| {
        let job = s.dir.path().join(name);
        let files = || {
            let mut list: Vec<_> = std::fs::read_dir(&job).unwrap().map(|e| e.unwrap().path()).map(|p| (std::fs::read(&p).ok(), p)).collect();
            list.sort();
            list
        };
        let before = files();
        s.go(name, &[]).unwrap_err();
        assert_eq!(files(), before, "{name}");
    };
    let foreign = [b"mine", &zeros[4..]].concat();
    let longer = [&zeros[..], b"\0"].concat();
    for (name, data, lock) in [("foreign", &foreign, true), ("longer", &longer, true), ("unlocked", &zeros, false)] {
        leave(name, data, lock, true);
        refused(name);
    }
    // Nothing shows which recording a saved part is from, so it is neither used nor replaced.
    let job = leave("saved", &zeros, true, true);
    std::fs::write(job.join("parts/00000.json"), &part).unwrap();
    refused("saved");
    assert_eq!(std::fs::read(job.join("parts/00000.json")).unwrap(), part);
    std::fs::write(leave("mixed", &zeros, true, true).join("notes.txt"), "mine").unwrap();
    refused("mixed");
}
