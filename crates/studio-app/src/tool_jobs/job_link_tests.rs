//! A finished version, after one of the folders around it became a link.
use super::super::{storage, Desk, FORMAT, RECORD};
use super::*;
use crate::linked_media::LINKED;
use std::{fs, path::PathBuf, process::Command};

fn junction(link: &Path, to: &Path) {
    let slashes = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(slashes(link)).arg(slashes(to)).output().unwrap();
    assert!(made.status.success());
}
/// A job that finished in an earlier visit.
fn version(root: &Path) -> (String, PathBuf) {
    let id = uuid::Uuid::new_v4().to_string();
    let folder = storage(root).unwrap().join(&id);
    fs::create_dir_all(folder.join("files")).unwrap();
    fs::write(folder.join("files/film.mp4"), b"version").unwrap();
    let record = json!({"format":FORMAT,"id":id,"tool":"versions","project":"p","subject":"e","about":{"title":"Film","video":true,"audio":true},
        "asked":{"places":["square"],"framing":"fit"},"source":{},"status":"done","created":"2026-12-23T10:00:00.000Z","seconds":1.0,
        "result":{"files":[{"name":"film.mp4","bytes":7}]}});
    fs::write(folder.join(RECORD), record.to_string()).unwrap();
    (id, folder)
}
/// Moved somewhere else, with a link in its place.
fn moved(folder: &Path, to: &Path) {
    fs::rename(folder, to).unwrap();
    junction(folder, to);
}
/// Made an hour ago. A new folder without a record can be one that another Studio is making just now.
fn aged(folder: &Path) {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    let hour = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let folder = fs::File::options().access_mode(0x100).custom_flags(0x0200_0000).open(folder).unwrap();
    folder.set_times(fs::FileTimes::new().set_created(hour)).unwrap();
}

#[test]
fn a_version_behind_a_link_is_never_played_or_saved() {
    for level in 0..3 {
        let temp = tempfile::tempdir().unwrap();
        let root = &temp.path().join("Studio");
        let (id, folder) = version(root);
        let desk = Desk::default();
        let file = || desk.file(root, "p", &json!({"id":id,"index":0}));
        assert_eq!(file().unwrap().0, folder.join("files/film.mp4"));
        // Its own folder, the folder of all jobs, or only its files.
        let link = [folder.clone(), folder.parent().unwrap().to_owned(), folder.join("files")][level].clone();
        moved(&link, &temp.path().join("moved"));
        assert!(folder.join("files/film.mp4").is_file(), "the link itself works");
        assert_eq!(file().unwrap_err(), LINKED, "level {level}");
        fs::remove_dir(&link).unwrap();
        fs::rename(temp.path().join("moved"), &link).unwrap();
        assert!(file().is_ok(), "an ordinary folder again, level {level}");
    }
}

#[test]
fn a_job_folder_that_was_a_link_from_the_start_is_not_listed() {
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let (_, folder) = version(root);
    moved(&folder, &temp.path().join("moved"));
    let seen = Desk::default().list(root, "p").unwrap();
    assert_eq!((&seen["jobs"], &seen["lost"]["count"]), (&json!([]), &json!(0)));
}

#[test]
fn removing_a_version_never_reaches_behind_a_link() {
    for level in 0..2 {
        let temp = tempfile::tempdir().unwrap();
        let root = &temp.path().join("Studio");
        let (id, folder) = version(root);
        let desk = Desk::default();
        assert_eq!(desk.list(root, "p").unwrap()["jobs"].as_array().unwrap().len(), 1);
        let link = [folder.clone(), folder.parent().unwrap().to_owned()][level].clone();
        let to = temp.path().join("moved");
        moved(&link, &to);
        let answer = desk.remove(root, "p", &json!(id));
        assert_eq!(fs::read(folder.join("files/film.mp4")).ok().as_deref(), Some(&b"version"[..]), "nothing behind the link was removed, level {level}");
        assert_eq!(answer.unwrap_err(), LINKED, "level {level}");
        // An ordinary folder again: it can be removed.
        fs::remove_dir(&link).unwrap();
        fs::rename(&to, &link).unwrap();
        desk.remove(root, "p", &json!(id)).unwrap();
        assert!(!folder.exists());
    }
}

#[test]
fn a_finished_deliver_export_is_not_a_leftover() {
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let base = storage(root).unwrap();
    let made = base.join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&made).unwrap();
    for name in ["receipt.json", "master.mp4"] {
        fs::write(made.join(name), b"export").unwrap();
    }
    let left = base.join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(left.join("files")).unwrap();
    fs::write(left.join("files/a.mp4"), b"half").unwrap();
    aged(&made);
    aged(&left);
    let desk = Desk::default();
    assert_eq!(desk.list(root, "p").unwrap()["lost"], json!({"count":1,"bytes":4}));
    desk.remove_lost(root).unwrap();
    assert!(!left.exists() && made.join("master.mp4").is_file());
}

#[test]
fn no_job_starts_in_a_linked_jobs_folder() {
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let jobs = version(root).1.parent().unwrap().to_owned();
    // On another drive, or only next to where it was.
    for to in [temp.path().join("moved"), jobs.with_file_name("jobs-before")] {
        moved(&jobs, &to);
        assert!(storage(root).is_err(), "{}", to.display());
        fs::remove_dir(&jobs).unwrap();
        fs::rename(&to, &jobs).unwrap();
        assert!(storage(root).is_ok());
    }
}

#[test]
fn removing_leftovers_never_reaches_behind_a_link() {
    for level in 0..2 {
        let temp = tempfile::tempdir().unwrap();
        let root = &temp.path().join("Studio");
        let left = storage(root).unwrap().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(left.join("files")).unwrap();
        fs::create_dir(left.join("work")).unwrap();
        fs::write(left.join("files/film.mp4"), b"mine").unwrap();
        aged(&left);
        let desk = Desk::default();
        assert_eq!(desk.list(root, "p").unwrap()["lost"]["count"], 1);
        // Its own folder, or the folder of all jobs.
        let link = [left.clone(), left.parent().unwrap().to_owned()][level].clone();
        let to = temp.path().join("moved");
        moved(&link, &to);
        let answer = desk.remove_lost(root);
        assert_eq!(fs::read(left.join("files/film.mp4")).ok().as_deref(), Some(&b"mine"[..]), "level {level}");
        assert!(left.join("work").is_dir() && !left.join("job.lock").exists(), "nothing was written or removed, level {level}");
        assert_eq!(answer.is_err(), level == 1, "level {level}");
        // An ordinary folder again: a new visit lists it and can remove it.
        fs::remove_dir(&link).unwrap();
        fs::rename(&to, &link).unwrap();
        let desk = Desk::default();
        assert_eq!(desk.list(root, "p").unwrap()["lost"]["count"], 1);
        desk.remove_lost(root).unwrap();
        assert!(!left.exists());
    }
}

#[test]
fn a_library_that_is_itself_a_link_can_still_be_tidied() {
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let (id, folder) = version(root);
    let base = folder.parent().unwrap().parent().unwrap().to_owned();
    let left = folder.with_file_name(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(left.join("files")).unwrap();
    aged(&left);
    // The library was put on another drive before Studio opened.
    moved(&base, &temp.path().join("elsewhere"));
    let desk = Desk::default();
    assert_eq!(desk.list(root, "p").unwrap()["lost"]["count"], 1);
    desk.remove_lost(root).unwrap();
    assert!(!left.exists() && folder.exists());
    desk.remove(root, "p", &json!(id)).unwrap();
    assert!(!folder.exists());
}
