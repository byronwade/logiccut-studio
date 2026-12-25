//! Discover a compatible editor without changing the user's installation.
//! A private optional companion is downloaded only by an explicit UI action.
//! This path never accepts an address, archive or digest from the webview.
use super::{checkpoint, command, plain_file, run_child, safe_dir, save, Task};
use crate::StudioResult as Result;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const VERSION: &str = "5.2.6";
const LIMIT: u64 = 800 * 1024 * 1024;
const MAX_EXTRACT_SECONDS: u64 = 480;
const TARGET: Option<(&str, &str)> = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    Some((
        "windows-x64.zip",
        "005457c5228eb777adadc3587a8d8eef864cac730b92001f6cffd1918c1f033e",
    ))
} else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
    Some((
        "windows-arm64.zip",
        "8f53dbbbbae93344e283a7e8e083cdcb25f17fead12dd4517810db0ea6de4c11",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some((
        "linux-x64.tar.xz",
        "cb46b4a3f2cb033e4a1813d024ca5b184bd8738194e5aca8e6d313cd8a4cde4e",
    ))
} else {
    None
};

fn exe() -> &'static str {
    if cfg!(windows) {
        "blender.exe"
    } else {
        "blender"
    }
}

fn owned(storage: &Path) -> PathBuf {
    storage
        .join("companions")
        .join(format!("blender-{VERSION}"))
}

fn system_blender() -> Option<PathBuf> {
    let mut paths = Vec::<PathBuf>::new();
    #[cfg(target_os = "windows")]
    {
        let base = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Blender Foundation");
        // The worker uses the Blender 5 action, image and Eevee APIs.
        for minor in (0..=9).rev() {
            paths.push(base.join(format!("Blender 5.{minor}")).join(exe()));
        }
    }
    #[cfg(target_os = "macos")]
    {
        paths.push(PathBuf::from(
            "/Applications/Blender.app/Contents/MacOS/Blender",
        ));
        paths.push(PathBuf::from(
            "/Applications/Blender 5.2.app/Contents/MacOS/Blender",
        ));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    for file in [
        "/usr/bin/blender",
        "/usr/local/bin/blender",
        "/opt/blender/blender",
    ] {
        paths.push(PathBuf::from(file));
    }
    paths.into_iter().find(|p| p.is_file())
}

pub(super) fn locate(storage: &Path) -> Option<PathBuf> {
    if let Some(system) = system_blender() {
        return Some(system);
    }
    let companion = owned(storage);
    let path = companion.join(exe());
    plain_file(&companion, exe()).ok()?;
    let stamp = plain_file(&companion, "studio-verified.sha256").ok()?;
    let (_, expected) = TARGET?;
    if fs::metadata(&stamp).is_ok_and(|m| m.len() == 64)
        && fs::read_to_string(stamp).ok()?.trim() == expected
    {
        Some(path)
    } else {
        None
    }
}
pub(super) fn capabilities(storage: &Path) -> Value {
    let path = locate(storage);
    let label = path
        .as_ref()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|p| p.to_str())
        .filter(|s| s.starts_with("Blender 5."));
    json!({
        "installed":path.is_some(),
        "label":if path.as_ref().is_some_and(|p|p.starts_with(storage)) {format!("Blender {VERSION}")}else{label.unwrap_or("Blender").to_string()},
        "portable":path.as_ref().is_some_and(|p|p.starts_with(storage)),
        "canDownload":TARGET.is_some()&&path.is_none(),
        "version":VERSION,
        "artistImport":cfg!(windows)
    })
}
fn downloader() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(1200))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not start the Blender download.".into())
}

fn unpacker() -> Result<PathBuf> {
    #[cfg(windows)]
    let bin =
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows directory unavailable.")?)
            .join("System32")
            .join("tar.exe");
    #[cfg(not(windows))]
    let bin = PathBuf::from("/usr/bin/tar");
    if !bin.is_file() {
        return Err("Install Blender 5 through its official installer on this computer.".into());
    }
    Ok(bin)
}

fn verify_package(computed: &str, expected: &str, size: u64) -> Result<()> {
    if size == 0 || size > LIMIT || computed != expected {
        return Err(
            "The download did not match the published Blender checksum. Nothing was installed."
                .into(),
        );
    }
    Ok(())
}

/// Only extract a digest-matched archive, in a fresh private directory. Move
/// the verified subdirectory into place using one rename on the same volume.
pub(super) fn download(task: &Task) -> Result<()> {
    let (suffix, expected) = TARGET.ok_or("Install Blender 5 through its official installer.")?;
    if locate(&task.storage).is_some() {
        return Err("A Blender installation is already available.".into());
    }
    let tar = unpacker()?;
    let target = owned(&task.storage);
    let parent = safe_dir(&task.storage, "companions")?
        .canonicalize()
        .map_err(|_| "Missing companion directory.")?;
    if target.exists() {
        return Err("The companion folder is already in use.".into());
    }
    let name = format!("blender-{VERSION}-{suffix}");
    let url = format!("https://download.blender.org/release/Blender5.2/{name}");
    let error = "Could not finish the Blender download. Check your connection and disk space.";
    let mut response = downloader()?.get(url).send().map_err(|_| error)?;
    if !response.status().is_success() {
        return Err(error.into());
    }
    let total = response
        .content_length()
        .filter(|n| (1..=LIMIT).contains(n))
        .ok_or(error)?;
    let archive = task.dir.join(&name);
    let mut file = File::create_new(&archive).map_err(|_| error)?;
    let mut buf = vec![0u8; 128 * 1024];
    let mut digest = Sha256::new();
    let mut progress = 0;
    let mut size = 0u64;
    loop {
        checkpoint(task)?;
        let n = response.read(&mut buf).map_err(|_| error)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > total {
            return Err(error.into());
        }
        file.write_all(&buf[..n]).map_err(|_| error)?;
        digest.update(&buf[..n]);
        let next = size * 100 / total;
        if next != progress {
            progress = next;
            save(
                &task.dir,
                "progress.json",
                &json!({"stage":"Downloading","frame":progress,"frames":100}),
            )?;
        }
    }
    file.sync_all().map_err(|_| error)?;
    drop(file);
    verify_package(&format!("{:x}", digest.finalize()), expected, size)?;
    checkpoint(task)?;
    save(
        &task.dir,
        "progress.json",
        &json!({"stage":"Unpacking","frame":100,"frames":100}),
    )?;
    let scratch = safe_dir(&task.dir, "unpack")?;
    let mut extract = command(tar);
    extract.arg("-xf").arg(&archive).arg("-C").arg(&scratch);
    run_child(
        task,
        &mut extract,
        MAX_EXTRACT_SECONDS,
        "Could not unpack Blender. Check available space.",
    )?;
    checkpoint(task)?;
    let extracted = name.trim_end_matches(".zip").trim_end_matches(".tar.xz");
    let base = scratch.join(extracted);
    let _ = plain_file(&base, exe())?;
    let check = base.join("studio-verified.sha256");
    File::create_new(check)
        .and_then(|mut f| f.write_all(expected.as_bytes()))
        .map_err(|_| error)?;
    if target.exists() || Some(parent) != target.parent().and_then(|p| p.canonicalize().ok()) {
        return Err("The companion directory changed while downloading.".into());
    }
    fs::rename(base, &target).map_err(|_| "Could not save the Blender companion.")?;
    // One temporary, digest-matched archive created for this completed task.
    let _ = fs::remove_file(archive);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_exact_pinned_package_can_reach_extraction() {
        assert!(verify_package("a", "b", 1).is_err());
        assert!(verify_package("a", "a", 0).is_err());
        assert!(verify_package("a", "a", LIMIT + 1).is_err());
        if let Some((suffix, digest)) = TARGET {
            assert_eq!(digest.len(), 64);
            assert!(suffix.ends_with(".zip") || suffix.ends_with(".tar.xz"));
            assert!(verify_package(digest, digest, 1024).is_ok());
        }
    }
}
