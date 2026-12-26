//! Finished exports, after their folder or the movies folder became a link.
//! Someone who moves a folder to another drive often leaves such a link behind.
use super::tests::{finished, turn};
use super::*;
use crate::linked_media::{LINKED, LINKED_MOVIES};

fn junction(link: &Path, to: &Path) {
    let slashes = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(slashes(link)).arg(slashes(to)).output().unwrap();
    assert!(made.status.success());
}
/// A name no other test uses, because the queue belongs to the whole program.
fn origin(saved: bool) -> Origin {
    Origin { project: saved.then(|| "links".to_owned()), visit: "links".into() }
}
/// The folder now is a link to one with a file of the same name.
fn relinked(folder: &Path, private: &Path) {
    fs::create_dir_all(private).unwrap();
    fs::write(private.join("film.mp4"), b"\0\0\0 private").unwrap();
    fs::remove_dir_all(folder).unwrap();
    junction(folder, private);
    assert!(folder.join("film.mp4").is_file(), "the link itself works");
}
fn untouched(private: &Path) {
    assert_eq!(fs::read(private.join("film.mp4")).unwrap(), b"\0\0\0 private");
    assert_eq!(fs::read_dir(private).unwrap().count(), 1, "Studio wrote nothing there");
}
/// As after a restart: Studio knows this export only from its folder.
fn forget(id: &str) {
    JOBS.lock().unwrap().retain(|j| j.id != id);
}
fn refused(root: &Path, id: &str, who: &Origin, why: &str) {
    let ask = json!({"id":id});
    assert_eq!(output_for_save(root, &ask).unwrap_err(), why, "saved as a copy");
    assert_eq!(find(root, id, who).unwrap_err(), why, "found for a tool");
    assert_eq!(handoff::export(root, id, who).err().unwrap(), why, "given to a tool");
}
fn row(root: &Path, id: &str, who: &Origin) -> Option<Value> {
    list(root, who).unwrap()["jobs"].as_array().unwrap().iter().find(|j| j["id"] == json!(id)).cloned()
}

#[test]
fn an_export_folder_that_became_a_link_is_not_offered_saved_or_given_to_a_tool() {
    let _turn = turn();
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let who = origin(true);
    let folder = |id: &str| storage(root).unwrap().join(id);

    // Exported in this visit. The row stays, like one whose file is gone.
    let now = finished(root, &who, "film.mp4", b"\0\0\0 film");
    assert!(!row(root, &now, &who).unwrap()["made"]["file"].is_null());
    relinked(&folder(&now), &temp.path().join("one"));
    refused(root, &now, &who, LINKED);
    assert!(row(root, &now, &who).unwrap()["made"]["file"].is_null(), "only a file that is there is opened to the page");
    untouched(&temp.path().join("one"));

    // Exported earlier, and linked after the list was read.
    let past_id = finished(root, &who, "film.mp4", b"\0\0\0 film");
    forget(&past_id);
    assert!(row(root, &past_id, &who).is_some());
    relinked(&folder(&past_id), &temp.path().join("two"));
    refused(root, &past_id, &who, LINKED);
    assert!(row(root, &past_id, &who).is_none());
    untouched(&temp.path().join("two"));
}

#[test]
fn an_export_file_that_became_a_link_is_not_opened_to_the_page() {
    let _turn = turn();
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let who = origin(true);
    let id = finished(root, &who, "film.mp4", b"\0\0\0 film");
    let (file, private) = (storage(root).unwrap().join(&id).join("film.mp4"), temp.path().join("private.mp4"));
    fs::write(&private, b"\0\0\0 private").unwrap();
    fs::remove_file(&file).unwrap();
    // Windows lets only an administrator or a developer make a link to a file.
    if let Err(e) = std::os::windows::fs::symlink_file(&private, &file) {
        return eprintln!("NOT RUN, Windows did not make a file link: {e}");
    }
    assert!(file.is_file(), "the link itself works");
    assert!(row(root, &id, &who).unwrap()["made"]["file"].is_null(), "in the same visit");
    assert!(output_for_save(root, &json!({"id":id})).is_err());
    forget(&id);
    assert!(row(root, &id, &who).is_none(), "after a restart");
    assert_eq!(fs::read(&private).unwrap(), b"\0\0\0 private");
}

#[test]
fn an_export_folder_that_was_a_link_from_the_start_is_not_listed() {
    let _turn = turn();
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let who = origin(true);
    let id = finished(root, &who, "film.mp4", b"\0\0\0 film");
    let folder = storage(root).unwrap().join(&id);
    forget(&id);
    let moved = temp.path().join("moved");
    fs::rename(&folder, &moved).unwrap();
    junction(&folder, &moved);
    assert!(row(root, &id, &who).is_none());
    assert!(output_for_save(root, &json!({"id":id})).is_err());
    assert!(handoff::export(root, &id, &who).is_err());
}

#[test]
fn the_first_save_and_a_released_preview_change_nothing_behind_a_link() {
    let _turn = turn();
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    // The first save writes the project into the exports made before it.
    let id = finished(root, &origin(false), "film.mp4", b"\0\0\0 film");
    relinked(&storage(root).unwrap().join(&id), &temp.path().join("one"));
    list(root, &origin(true)).unwrap();
    untouched(&temp.path().join("one"));

    let preview = finished(root, &origin(false), "film.mp4", b"\0\0\0 film");
    JOBS.lock().unwrap().iter_mut().find(|j| j.id == preview).unwrap().action = "preview".into();
    relinked(&storage(root).unwrap().join(&preview), &temp.path().join("two"));
    queue_action("release", &json!({"id":preview})).unwrap();
    untouched(&temp.path().join("two"));
}

#[test]
fn a_linked_movies_folder_still_answers_and_gives_nothing_away() {
    let _turn = turn();
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("Studio");
    let who = origin(true);
    let now = finished(root, &who, "film.mp4", b"\0\0\0 film");
    let past_id = finished(root, &who, "film.mp4", b"\0\0\0 film");
    forget(&past_id);
    assert!(row(root, &past_id, &who).is_some());

    let movies = storage(root).unwrap();
    // On another drive, or only next to where it was.
    for moved in [temp.path().join("moved"), movies.with_file_name("movies-before")] {
        fs::rename(&movies, &moved).unwrap();
        junction(&movies, &moved);
        // Closing Studio reads this list first. It names every export of this visit.
        let seen = list(root, &who).expect("the list still answers");
        assert_eq!(seen["problem"], json!(LINKED_MOVIES), "{}", moved.display());
        let find_row = |id: &str| seen["jobs"].as_array().unwrap().iter().find(|j| j["id"] == json!(id));
        assert_eq!(find_row(&now).unwrap()["status"], json!("done"));
        assert!(find_row(&now).unwrap()["made"]["file"].is_null());
        assert!(find_row(&past_id).is_none());
        refused(root, &now, &who, LINKED_MOVIES);
        refused(root, &past_id, &who, LINKED_MOVIES);
        // A new export makes no folder there.
        let count = fs::read_dir(&moved).unwrap().count();
        assert_eq!(fresh(root).unwrap_err(), LINKED_MOVIES);
        assert_eq!(fs::read_dir(&moved).unwrap().count(), count);
        // An ordinary folder again: everything is back without a restart.
        fs::remove_dir(&movies).unwrap();
        fs::rename(&moved, &movies).unwrap();
        assert!(list(root, &who).unwrap()["problem"].is_null());
        assert!(!row(root, &now, &who).unwrap()["made"]["file"].is_null());
        assert!(output_for_save(root, &json!({"id":past_id})).is_ok());
    }
}
