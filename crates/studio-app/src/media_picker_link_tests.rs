//! Preview and Save a copy, with a library folder that is really a link.
use super::*;
use std::{fs, path::Path};

fn junction(link: &Path, to: &Path) {
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link.to_string_lossy().replace('/', "\\")).arg(to).output().unwrap();
    assert!(made.status.success());
}

#[test]
fn a_linked_library_folder_gives_no_access_to_the_files_behind_it() {
    let temp = tempfile::tempdir().unwrap();
    let (library, private) = (temp.path().join("Library"), temp.path().join("Private"));
    for folder in [library.join("recordings"), library.join("movies/job"), private.clone()] {
        fs::create_dir_all(folder).unwrap();
    }
    let outside = private.join("home.mp4");
    fs::write(&outside, b"private video").unwrap();
    // Ordinary recordings and exports work as before.
    for name in ["recordings/take.mkv", "movies/job/Film.mp4"] {
        let file = library.join(name);
        fs::write(&file, b"footage").unwrap();
        let real = file.canonicalize().unwrap();
        assert!(owned_media(&library, &real));
        assert_eq!(preview_target(&library, &file).unwrap(), real);
        assert_eq!(output_source(&library, &file).unwrap(), real);
    }
    // A link below an ordinary folder, and a whole library folder that is one.
    junction(&library.join("recordings/linked"), &private);
    junction(&library.join("takes"), &private);
    for name in ["recordings/linked/home.mp4", "takes/home.mp4"] {
        let file = library.join(name);
        assert_eq!(fs::read(&file).unwrap(), b"private video", "The link itself works");
        assert!(!owned_media(&library, &file.canonicalize().unwrap()));
        assert_eq!(preview_target(&library, &file).unwrap_err(), LINKED);
        assert_eq!(output_source(&library, &file).unwrap_err(), LINKED);
    }
    // A link to another place in the library resolves to a file Studio owns.
    junction(&library.join("shots"), &library.join("recordings"));
    let real = library.join("recordings/take.mkv").canonicalize().unwrap();
    assert_eq!(preview_target(&library, &library.join("shots/take.mkv")).unwrap(), real);
    let direct = preview_target(&library, &outside).unwrap_err();
    assert!(direct.contains("folder button"), "{direct}");
    assert_eq!(fs::read(&outside).unwrap(), b"private video");
    assert_eq!(fs::read_dir(&private).unwrap().count(), 1);
}
