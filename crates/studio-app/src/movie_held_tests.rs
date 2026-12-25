//! A source file that another program is using while Studio checks it.
use super::*;
use std::os::windows::fs::OpenOptionsExt;

#[test]
fn work_that_is_finished_is_not_lost_because_a_source_is_in_use() {
    let temp = tempfile::tempdir().unwrap();
    let file = Path::new(&display_path(&temp.path().canonicalize().unwrap()).unwrap()).join("clip.mp4");
    fs::write(&file, b"clip").unwrap();
    let chosen = InputStamp::read(&file).unwrap();

    let held = OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
    assert!(File::open(&file).is_err(), "another program has it for itself");
    // The last check only asks whether it is still the same file.
    chosen.verify().unwrap();
    // A job cannot start with it. It says why, and never asks to relink it.
    let why = InputStamp::read(&file).unwrap_err();
    assert!(why.contains("in use by another program") && !why.to_lowercase().contains("relink"), "{why}");
    drop(held);
    assert_eq!(InputStamp::read(&file).unwrap(), chosen);

    // A file that was replaced is still noticed, also while it is in use.
    fs::write(temp.path().join("other.mp4"), b"clip").unwrap();
    fs::remove_file(&file).unwrap();
    fs::rename(temp.path().join("other.mp4"), &file).unwrap();
    let _held = OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
    assert_eq!(chosen.verify().unwrap_err(), RELINK_SOURCE);
}

#[test]
fn an_export_says_which_of_its_files_is_in_use() {
    let temp = tempfile::tempdir().unwrap();
    let folder = display_path(&temp.path().canonicalize().unwrap()).unwrap();
    let path = |name: &str| Path::new(&folder).join(name).to_str().unwrap().to_owned();
    for name in ["a.mp4", "b.mp4"] {
        fs::write(path(name), b"clip").unwrap();
    }
    let edit = json!({"movie":{"assets":[{"id":"a","name":"Wide camera"},{"id":"b","name":"Close camera"}]},
        "entries":[{"id":"a","path":path("a.mp4")},{"id":"b","path":path("b.mp4")}]});
    assert_eq!(sources(&edit, false).unwrap().len(), 2);
    let _held = OpenOptions::new().read(true).share_mode(0).open(path("b.mp4")).unwrap();
    let why = sources(&edit, false).unwrap_err();
    assert_eq!(why, "Close camera is in use by another program. Close it there, then try again.");
}

#[test]
fn a_file_that_windows_will_not_read_is_not_called_changed() {
    let temp = tempfile::tempdir().unwrap();
    let file = Path::new(&display_path(&temp.path().canonicalize().unwrap()).unwrap()).join("a.mp4");
    fs::write(&file, b"clip").unwrap();
    let rule = |how: &[&str]| assert!(Command::new("icacls").arg(&file).args(how).output().unwrap().status.success());
    let edit = json!({"movie":{"assets":[{"id":"a","name":"Wide camera"}]},"entries":[{"id":"a","path":file}]});
    rule(&["/deny", "*S-1-1-0:(RD)"]);
    let (one, many) = (InputStamp::read(&file), sources(&edit, false));
    rule(&["/remove:d", "*S-1-1-0"]);
    assert_eq!(one.unwrap_err(), "Windows could not read this file. Check that it opens elsewhere, then try again.");
    assert_eq!(many.unwrap_err(), "Windows could not read Wide camera. Check that it opens elsewhere, then try again.");
    assert_eq!(sources(&edit, false).unwrap().len(), 1);
}
