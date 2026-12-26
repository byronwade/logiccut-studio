//! Movie sources and exports, with a library folder that is really a link.
use super::*;
use crate::linked_media::{LINKED, LINKED_MOVIES};

fn junction(link: &Path, to: &Path) {
    let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link.to_string_lossy().replace('/', "\\")).arg(to).output().unwrap();
    assert!(made.status.success());
}

#[test]
fn a_linked_library_folder_is_not_a_source_or_a_place_for_exports() {
    let temp = tempfile::tempdir().unwrap();
    let (library, private) = (temp.path().join("Library"), temp.path().join("Private"));
    fs::create_dir_all(library.join("recordings")).unwrap();
    fs::create_dir(&private).unwrap();
    let outside = private.join("home.mp4");
    fs::write(&outside, b"private video").unwrap();
    let resolve = |file: &Path| check_path(&display_path(file).unwrap(), false).unwrap().1;

    let movies = movie_folder(&library).unwrap();
    for file in [library.join("recordings/take.mkv"), movies.join("Film.mp4")] {
        fs::write(&file, b"footage").unwrap();
        assert!(generated(&library, &resolve(&file)));
    }
    junction(&library.join("recordings/linked"), &private);
    junction(&library.join("takes"), &private);
    for name in ["recordings/linked/home.mp4", "takes/home.mp4"] {
        let file = library.join(name);
        assert!(file.is_file(), "The link itself works");
        assert!(!generated(&library, &resolve(&file)));
        assert_eq!(unapproved(&library, &file.to_string_lossy()), LINKED);
    }
    // A file the person never chose is refused for its own reason.
    assert!(!generated(&library, &resolve(&outside)));
    assert!(unapproved(&library, &outside.to_string_lossy()).contains("media library"));

    fs::rename(&movies, library.join("movies-before")).unwrap();
    junction(&movies, &private);
    assert_eq!(movie_folder(&library).unwrap_err(), LINKED_MOVIES);
    assert_eq!(fs::read(&outside).unwrap(), b"private video");
    assert_eq!(fs::read_dir(&private).unwrap().count(), 1);
    assert_eq!(fs::read(library.join("movies-before/Film.mp4")).unwrap(), b"footage");
}

#[test]
fn a_file_on_a_network_drive_is_refused_for_its_real_reason() {
    // Windows resolves a mapped drive to one of these forms.
    for path in [r"\\?\UNC\nas\video\a.mkv", r"\\nas\video\a.mkv"] {
        assert_eq!(display_path(Path::new(path)).unwrap_err(), NETWORK);
    }
    assert_eq!(display_path(Path::new(r"\\?\C:\Lib\a.mkv")).unwrap(), r"C:\Lib\a.mkv");
}
