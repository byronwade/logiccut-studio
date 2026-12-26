//! Find a helper program by its full path. Prefer the copy that came with
//! Studio, then the folders in PATH. A relative PATH entry is never used.
use std::path::PathBuf;

pub fn find(name: &str) -> PathBuf {
    let bundled = crate::application_root()
        .ok()
        .map(|root| ["bin", "bin/ffmpeg", "ffmpeg/bin", ""].map(|p| root.join(p)))
        .into_iter()
        .flatten();
    let path = std::env::var_os("PATH").unwrap_or_default();
    first(name, bundled.chain(std::env::split_paths(&path))).unwrap_or_else(|| name.into())
}
fn first(name: &str, folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    folders
        .filter(|p| p.is_absolute())
        .map(|p| p.join(&file))
        .find(|p| p.is_file())
}
/// A program that is part of Windows.
#[cfg(windows)]
pub fn system(name: &str) -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("System32").join(name))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| name.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_relative_folder_is_never_searched() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join(format!("helper{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&file, "").unwrap();
        let folders = || vec![PathBuf::from("."), PathBuf::new(), d.path().to_owned()].into_iter();
        assert_eq!(first("helper", folders()), Some(file));
        assert_eq!(first("missing", folders()), None);
    }
    #[cfg(windows)]
    #[test]
    fn windows_tools_have_a_full_path() {
        assert!(system("icacls.exe").is_absolute());
    }
}
