//! A folder inside the library can be turned into a link to somewhere else.
//! Files behind it are never treated as Studio's own. Say so plainly.
use std::path::Path;

pub const LINKED: &str = "This file is in a library folder that now points somewhere else, so Studio did not open it. No files were changed. Choose the file from its real folder to use it.";
pub const LINKED_MOVIES: &str = "The movies folder in your library now points somewhere else, so Studio did not use it. No files were changed. Put an ordinary movies folder back to edit and export. Recording still works.";

fn plain(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text).trim_end_matches('/');
    if cfg!(windows) { text.to_lowercase() } else { text.to_owned() }
}

/// The path names a file in the library, but the file itself is elsewhere.
pub fn linked(library: &Path, asked: &Path) -> bool {
    let Ok(base) = library.canonicalize() else { return false };
    let Ok(found) = asked.canonicalize() else { return false };
    let within = |folder: &Path| plain(asked).starts_with(&(plain(folder) + "/"));
    !found.starts_with(&base) && (within(library) || within(&base))
}
