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
