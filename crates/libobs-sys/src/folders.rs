//! Where Studio keeps its files. Everything it writes stays beside the program,
//! so an unpacked folder works on any computer and any drive. The folder is found
//! when the program runs: a path fixed at build time only exists on the computer
//! that built it.
use std::{
    io,
    path::{Path, PathBuf},
};

/// The unpacked package that holds the program, or the source checkout during
/// development.
pub fn application_root() -> io::Result<PathBuf> {
    root_for(&std::env::current_exe()?, checkout())
}

/// Recordings, replays, settings and every other file Studio writes.
pub fn artifact_dir(root: &Path) -> PathBuf {
    // The override belongs to the source checkout. Caller-owned scratch roots keep
    // independent settings, vaults and media even when tests run concurrently.
    let development = checkout()
        .and_then(|source| source.canonicalize().ok())
        .zip(root.canonicalize().ok())
        .is_some_and(|(source, root)| source == root);
    match std::env::var_os("LOGICCUT_ARTIFACT_DIR") {
        Some(directory) if development => directory.into(),
        _ => root.join("target"),
    }
}

/// `artifact_dir` of the running program.
pub fn artifacts() -> io::Result<PathBuf> {
    Ok(artifact_dir(&application_root()?))
}

fn root_for(executable: &Path, checkout: Option<PathBuf>) -> io::Result<PathBuf> {
    let beside = executable
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Program folder unavailable"))?;
    if beside.join("obs-runtime/bin/64bit/obs.dll").is_file() {
        return Ok(plain(beside.to_path_buf()));
    }
    match checkout {
        Some(source) => source.canonicalize().map(plain),
        None => Ok(plain(beside.to_path_buf())),
    }
}

/// The source folder, while working on Studio itself. Only a development build
/// may remember where it was built; a shared program looks around itself instead.
fn checkout() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    let built = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    #[cfg(not(debug_assertions))]
    let built: Option<PathBuf> = None;
    built
        .filter(|path| is_checkout(path))
        .or_else(|| checkout_around(&std::env::current_exe().ok()?))
}

pub fn is_checkout(path: &Path) -> bool {
    path.join("studio-ui").is_dir() && path.join("crates/studio-app/Cargo.toml").is_file()
}

fn checkout_around(executable: &Path) -> Option<PathBuf> {
    executable
        .ancestors()
        .skip(1)
        .take(5)
        .find(|path| is_checkout(path))
        .map(Path::to_path_buf)
}

/// Neither the capture engine nor the output rules accept Windows' `\\?\C:\` form.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(text) if text.as_bytes().get(1) == Some(&b':') => text.into(),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(root: &Path) -> PathBuf {
        let runtime = root.join("obs-runtime/bin/64bit");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::write(runtime.join("obs.dll"), []).unwrap();
        root.join("logiccut-studio.exe")
    }

    #[test]
    fn a_shared_program_keeps_its_files_beside_itself() {
        let folder = tempfile::tempdir().unwrap();
        let here = folder.path().join("Studio für mich");
        let root = root_for(&package(&here), checkout()).unwrap();
        assert_eq!(root, here);
        // The build folder may still exist, as it does for the person who built it.
        assert_eq!(artifact_dir(&root), here.join("target"));
    }

    #[test]
    fn a_program_without_its_engine_never_falls_back_to_the_build_folder() {
        let folder = tempfile::tempdir().unwrap();
        let alone = folder.path().join("logiccut-studio.exe");
        assert_eq!(root_for(&alone, None).unwrap(), folder.path());
        assert_eq!(checkout_around(&alone), None);
    }

    #[test]
    fn a_program_built_from_source_finds_the_checkout_around_it() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("studio-ui")).unwrap();
        std::fs::create_dir_all(folder.path().join("crates/studio-app")).unwrap();
        std::fs::write(folder.path().join("crates/studio-app/Cargo.toml"), []).unwrap();
        let program = folder.path().join("target/release/logiccut-studio.exe");
        let found = checkout_around(&program).unwrap();
        assert_eq!(found, folder.path());
        let root = root_for(&program, Some(found)).unwrap();
        assert_eq!(root, plain(folder.path().canonicalize().unwrap()));
        assert!(!root.to_string_lossy().starts_with(r"\\?\"));
    }

    #[test]
    fn network_folders_keep_their_full_name() {
        for path in [r"\\?\UNC\server\share\Studio", r"\\server\share\Studio"] {
            assert_eq!(plain(path.into()), PathBuf::from(path));
        }
        assert_eq!(plain(r"\\?\V:\Studio".into()), PathBuf::from(r"V:\Studio"));
    }
}
