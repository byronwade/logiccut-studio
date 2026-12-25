use media_core::{can_read, originals::Originals, run, Job};
use serde_json::{json, Value};
use std::fs;

const JOBS: &[(&str, Job)] = &[
    ("plain", |_, _| Ok(json!({"done": true}))),
    ("raced", |out, _| {
        fs::write(out.join("receipt.json"), "mine").unwrap();
        Ok(json!({"done": true}))
    }),
];

#[test]
fn a_result_is_saved_once() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("new/job");
    let made = run(JOBS, "plain", &out, &json!({})).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(out.join("receipt.json")).unwrap()).unwrap(), made);
    assert!(run(JOBS, "plain", &out, &json!({})).unwrap_err().contains("already holds a result"));
}

#[test]
fn a_receipt_that_appears_during_the_job_is_not_replaced() {
    let d = tempfile::tempdir().unwrap();
    let error = run(JOBS, "raced", d.path(), &json!({})).unwrap_err();
    assert!(error.contains("receipt.json") && error.contains("Use a new folder"), "{error}");
    assert_eq!(fs::read(d.path().join("receipt.json")).unwrap(), b"mine");
}

#[test]
fn no_job_folder_is_made_inside_a_source_folder() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    let mut ways = vec![card.join("jobs/1"), card.join("DCIM/../job"), d.path().join("CARD/job")];
    if !cfg!(windows) {
        ways.pop();
    }
    #[cfg(windows)]
    {
        // Another name for the same card.
        let link = d.path().join("link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&card).output().unwrap();
        assert!(made.status.success());
        ways.push(link.join("job"));
    }
    for out in ways {
        let error = run(JOBS, "plain", &out, &json!({"sources": ["C:/nowhere/a.mov", card]})).unwrap_err();
        assert!(error.contains("cannot be inside the source"), "{error}");
        assert_eq!(fs::read_dir(&card).unwrap().count(), 0, "{} left a folder on the card", out.display());
    }
    // Beside the card, or beside a single file, is fine.
    fs::write(card.join("a.mov"), "clip").unwrap();
    run(JOBS, "plain", &d.path().join("card 2"), &json!({"sources": [card]})).unwrap();
    run(JOBS, "plain", &card.join("job"), &json!({"sources": [card.join("a.mov")]})).unwrap();
}

#[test]
fn originals_are_only_called_preserved_when_they_look_the_same() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n);
    let verdict = |files: &[&str], change: &dyn Fn()| {
        for n in ["a", "b"] {
            fs::write(p(n), vec![7; 1 << 20]).unwrap();
        }
        fs::write(p("empty"), "").unwrap();
        let before = Originals::of(files.iter().map(|n| p(n)));
        change();
        let mut result = json!({});
        before.record(&mut result);
        assert!(result["original_checked"].as_str().unwrap().contains("size, date"));
        result["original_preserved"].clone()
    };
    // Change some bytes and put the date back, so only the content can tell.
    let edit = |at: usize| {
        let date = fs::metadata(p("b")).unwrap().modified().unwrap();
        let mut bytes = fs::read(p("b")).unwrap();
        bytes[at] = 8;
        fs::write(p("b"), bytes).unwrap();
        fs::File::options().write(true).open(p("b")).unwrap().set_modified(date).unwrap();
    };
    let all = ["a", "b", "empty"];
    assert_eq!(verdict(&all, &|| ()), true);
    for at in [0, 1 << 19, (1 << 20) - 1] {
        assert_eq!(verdict(&all, &|| edit(at)), false, "byte {at}");
    }
    assert_eq!(verdict(&all, &|| {
        fs::File::options().write(true).open(p("b")).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap()
    }), false, "new date");
    assert_eq!(verdict(&all, &|| fs::remove_file(p("b")).unwrap()), false, "gone");
    assert_eq!(verdict(&["a", "missing"], &|| ()), Value::Null, "never seen");
    assert_eq!(verdict(&["missing", "b"], &|| edit(0)), false);
    // The stated limit: a change between the samples that keeps size and date is not seen.
    assert_eq!(verdict(&all, &|| edit(200_000)), true);
}

#[test]
fn a_file_that_cannot_be_opened_says_why() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("take 1.mov");
    assert_eq!(can_read(&file).unwrap_err(), "take 1.mov is no longer there.");
    fs::write(&file, "clip").unwrap();
    can_read(&file).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Still open in a recorder that lets others read.
        let recorder = fs::OpenOptions::new().append(true).share_mode(1).open(&file).unwrap();
        can_read(&file).unwrap();
        drop(recorder);
        let _held = fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert!(can_read(&file).unwrap_err().starts_with("Another program is using take 1.mov."));
    }
}

/// The card can be written in many ways. None may leave a folder on it, whether the job is refused
/// because it is inside the card or because the source is not a proper path.
#[test]
fn no_way_of_writing_the_card_leaves_a_folder_on_it() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir_all(card.join("DCIM")).unwrap();
    let text = card.to_str().unwrap();
    let mut ways = vec![
        json!([card.join("DCIM/..")]), json!(text), json!([{"file": text}]), json!({"file": text}),
        json!([null]), json!([7]), json!(["card"]), json!([{"folder": text}]),
    ];
    if cfg!(windows) {
        ways.extend([json!([format!(r"\\?\{text}")]), json!([format!(r"\\localhost\{}${}", &text[..1], &text[2..])])]);
    }
    for sources in ways {
        let error = run(JOBS, "plain", &card.join("jobs/1"), &json!({"sources": sources})).unwrap_err();
        assert!(error.contains("cannot be inside the source") || error.contains("local path"), "{error}");
        assert_eq!(fs::read_dir(&card).unwrap().count(), 1, "{sources} left a folder on the card");
    }
    // The shapes that presets use still work beside the card.
    for (i, sources) in [json!(null), json!([]), json!(text), json!([text]), json!([{"file": text}])].into_iter().enumerate() {
        run(JOBS, "plain", &d.path().join(format!("job {i}")), &json!({"sources": sources})).unwrap();
    }
}

#[cfg(windows)]
#[test]
fn a_file_with_only_a_part_locked_says_why() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("take 1.mov");
    fs::write(&file, vec![7; 40 << 20]).unwrap();
    for at in [0, (40 << 20) - 1] {
        let _held = common::lock(&file, at, 1);
        assert_eq!(can_read(&file).unwrap_err(), "Another program is using take 1.mov. Close it there, then try again.");
    }
    can_read(&file).unwrap();
}

#[cfg(windows)]
mod common {
    use std::{fs::File, os::windows::io::AsRawHandle, path::Path};
    #[link(name = "kernel32")]
    extern "system" {
        fn LockFile(file: *mut std::ffi::c_void, at: u32, high: u32, len: u32, len_high: u32) -> i32;
    }
    /// Lock a part of a file, as some recorders do, until the returned file is dropped.
    pub fn lock(path: &Path, at: u32, len: u32) -> File {
        let file = File::options().read(true).write(true).open(path).unwrap();
        assert_ne!(unsafe { LockFile(file.as_raw_handle(), at, 0, len, 0) }, 0);
        file
    }
}
