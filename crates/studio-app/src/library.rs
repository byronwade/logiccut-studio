//! The application folder is replaceable. Work belongs to the signed-in
//! desktop user. Test harnesses and explicitly supplied scratch roots have
//! their own data and never attempt the operator's first-run migration.
use crate::{storage, StudioResult};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

static ACTIVE: OnceLock<(PathBuf, PathBuf, Value)> = OnceLock::new();

fn plain(root: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(s) = root.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        return PathBuf::from(s);
    }
    root.to_path_buf()
}
fn user_directory() -> StudioResult<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("AppData/Local"))
        });
    #[cfg(target_os = "macos")]
    let base = env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join("Library/Application Support"));
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".local/share"))
        });
    base.filter(|p|p.is_absolute()).map(|p|plain(&p).join("LogicCut Studio/Library"))
        .ok_or_else(||"The current user’s local application data folder is unavailable. Sign in again before opening Studio.".into())
}
fn same(a: &Path, b: &Path) -> bool {
    plain(a) == plain(b)
        || a.canonicalize()
            .ok()
            .zip(b.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
}
/// The source folder of a development build. Release programs carry no path
/// from the computer that built them, so they look around themselves instead.
pub(crate) fn source_folder() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    {
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }
    #[cfg(not(debug_assertions))]
    {
        env::current_exe().ok().and_then(|exe| enclosing(&exe))
    }
}
/// `target/release/logiccut-studio.exe` and `target/<triple>/release/...` fit.
#[cfg(any(test, not(debug_assertions)))]
fn enclosing(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .skip(1)
        .take(5)
        .find(|dir| {
            dir.join("crates/studio-app/Cargo.toml").is_file() && dir.join("studio-ui").is_dir()
        })
        .map(Path::to_path_buf)
}
fn checkout(root: &Path) -> bool {
    source_folder().is_some_and(|folder| same(root, &folder))
}
fn test_directory(root: &Path) -> Option<PathBuf> {
    let review = env::args().any(|v| v == "--verify-ui");
    if review || checkout(root) {
        if let Some(dir) = env::var_os("LOGICCUT_ARTIFACT_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            return Some(plain(&dir));
        }
        if review {
            return Some(env::temp_dir().join(format!("logiccut-verify-{}", std::process::id())));
        }
    }
    None
}
pub fn directory(root: &Path) -> PathBuf {
    if let Some((app, path, _)) = ACTIVE.get() {
        if plain(root) == *app || same(app, root) {
            return path.clone();
        }
    }
    if let Some(dir) = test_directory(root) {
        return dir;
    }
    if cfg!(test) || !crate::application_root().is_ok_and(|p| same(root, &p)) {
        // Explicit scratch roots provided by headless integration tests.
        return plain(root).join("test-data");
    }
    // The standalone MCP client reads the same local rendezvous path before
    // the Tauri runtime exists. Desktop startup validates this value first.
    user_directory().unwrap_or_else(|_| {
        env::temp_dir()
            .join("logiccut-unavailable")
            .join("no-session")
    })
}
pub fn report() -> Value {
    ACTIVE
        .get()
        .map(|(_, _, status)| status.clone())
        .unwrap_or_else(|| json!({"status":"isolated","skipped":[],"warnings":[]}))
}

fn installation_name(name: &str) -> bool {
    name.starts_with("LogicCut-Studio-v")
        && name.ends_with("-win64")
        && name.len() <= 104
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}
/// Versions in reading order, so 1.10 comes after 1.9.
fn order(path: &Path) -> Vec<(u64, String)> {
    let name = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    name.split(['.', '-', '_'])
        .map(|s| (s.trim_start_matches('v').parse().unwrap_or(0), s.to_owned()))
        .collect()
}
fn candidates(root: &Path, prior: Option<&str>) -> StudioResult<Vec<PathBuf>> {
    let mut dirs = vec![root.join("target")];
    if !root.join("obs-runtime/bin/64bit/obs.dll").is_file() {
        return Ok(dirs);
    }
    let Some(parent) = root.parent() else {
        return Ok(dirs);
    };
    let recognized = |folder: &Path| {
        folder != root
            && folder
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(installation_name)
            && fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && !m.is_symlink())
            && folder.join("logiccut-studio.exe").is_file()
            && folder.join("obs-runtime/bin/64bit/obs.dll").is_file()
    };
    if let Some(prior) = prior {
        if !installation_name(prior) || !recognized(&parent.join(prior)) {
            return Err(
                "Choose a previous Studio installation in the same releases folder.".into(),
            );
        }
        dirs.push(parent.join(prior).join("target"));
    } else if root
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(installation_name)
    {
        let mut previous = Vec::new();
        for entry in
            fs::read_dir(parent).map_err(|_| "Studio could not check for earlier versions.")?
        {
            let path = entry
                .map_err(|_| "Check access to the earlier installations.")?
                .path();
            if recognized(&path) {
                previous.push(path.join("target"));
            }
        }
        previous.sort_by_key(|path| std::cmp::Reverse(order(path)));
        dirs.extend(previous);
    }
    Ok(dirs)
}
pub fn prepare(
    root: &Path,
    previous: Option<&str>,
    progress: &dyn Fn(u64, u64),
    choose: impl FnOnce(&[storage::Candidate], bool) -> StudioResult<storage::Choice>,
) -> StudioResult<()> {
    let app = plain(root);
    let (dir, mut info) = if let Some(dir) = test_directory(&app) {
        fs::create_dir_all(&dir).map_err(|_| "Cannot open test library.")?;
        (dir, json!({"status":"isolated","skipped":[],"warnings":[]}))
    } else {
        let dir = user_directory()?;
        if dir.starts_with(&app) {
            return Err("Keep the Studio app outside your data library before upgrading.".into());
        }
        match fs::read_dir(&dir) {
            Ok(_)=>{},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
            Err(_)=>return Err("Studio cannot access its library. Check the account and folder permissions, then try again.".into()),
        };
        // Never rescan old versions once the library knows its origin.
        let dirs = if previous.is_none() && storage::settled(&dir) {
            vec![]
        } else {
            candidates(&app, previous)?
        };
        let named = previous.and(dirs.last()).map(PathBuf::as_path);
        let mut info = storage::open(&dir, &dirs, named, progress, choose)?;
        info["previous"] = json!(storage::previous(&dir).is_some());
        (dir, info)
    };
    // Retain the legacy folder in the on-disk relocation record only.
    if let Some(obj) = info.as_object_mut() {
        obj.remove("source");
    }
    ACTIVE
        .set((app, dir, info))
        .map_err(|_| "The library has already opened.".to_owned())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installation_discovery_is_bounded_and_accepts_no_untrusted_path() {
        let d = tempfile::tempdir().unwrap();
        let make = |name: &str| {
            let path = d.path().join(name);
            fs::create_dir_all(path.join("obs-runtime/bin/64bit")).unwrap();
            fs::write(path.join("logiccut-studio.exe"), []).unwrap();
            fs::write(path.join("obs-runtime/bin/64bit/obs.dll"), []).unwrap();
            path
        };
        let current = make("LogicCut-Studio-v1.2.0-win64");
        let old = make("LogicCut-Studio-v1.1.0-preview.1-win64");
        make("other application");
        assert_eq!(
            candidates(&current, None).unwrap(),
            vec![current.join("target"), old.join("target")]
        );
        let newest = make("LogicCut-Studio-v1.10.0-win64");
        assert_eq!(
            candidates(&current, None).unwrap()[1..],
            [newest.join("target"), old.join("target")]
        );
        for name in [
            "C:\\other",
            "..",
            "../LogicCut-Studio-v1.2-win64",
            "LogicCut-Studio-v0/../fake-win64",
            "LogicCut-Studio-v9-win64",
        ] {
            assert!(candidates(&current, Some(name)).is_err());
        }
        // A download is never mistaken for a checkout.
        assert_eq!(enclosing(&current.join("logiccut-studio.exe")), None);
        assert!(!checkout(&current));
        let source = d.path().join("source");
        fs::create_dir_all(source.join("crates/studio-app")).unwrap();
        fs::create_dir_all(source.join("studio-ui")).unwrap();
        let exe = source.join("target/release/logiccut-studio.exe");
        assert_eq!(enclosing(&exe), None);
        fs::write(source.join("crates/studio-app/Cargo.toml"), []).unwrap();
        assert_eq!(enclosing(&exe), Some(source));
        let scratch = directory(&current);
        assert!(scratch.ends_with("test-data"));
        assert_ne!(scratch, current.join("target"));
    }
}
