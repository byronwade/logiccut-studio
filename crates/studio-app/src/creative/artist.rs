//! The only entry point for a project an artist supplied. No user path is
//! accepted from an assistant, a collaboration message, or an MCP argument.
use super::{command, companion, path, plain_file, read, OPEN, SOURCE};
use crate::StudioResult as Result;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};
use uuid::Uuid;

static SELECTED: Mutex<Option<(Uuid, PathBuf, Instant)>> = Mutex::new(None);
const MAX_BLEND: u64 = 1024 * 1024 * 1024;
const CHOOSE: &str = "Choose a trusted, packed Blender project on this computer.";
const SIZE: &str = "Choose a local Blender project smaller than 1 GB.";

fn check(file: &Path) -> Result<()> {
    if !file.is_absolute()
        || !file
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("blend"))
        || file.to_string_lossy().starts_with([char::from(92), '/']) && cfg!(windows)
        || file.to_string_lossy().starts_with("//")
        || file.to_string_lossy().chars().any(char::is_control)
    {
        return Err(CHOOSE.into());
    }
    let meta = fs::symlink_metadata(file).map_err(|_| CHOOSE)?;
    if meta.is_symlink() || !meta.is_file() || !(12..=MAX_BLEND).contains(&meta.len()) {
        return Err(SIZE.into());
    }
    Ok(())
}
/// Keep the immutable source and its editable working copy independent.
pub(super) fn copy_project(source: &Path, dest: &Path) -> Result<()> {
    check(source)?;
    let mut input = File::open(source).map_err(|_| SOURCE)?;
    let info = input.metadata().map_err(|_| CHOOSE)?;
    let mut out = File::create_new(dest)
        .map_err(|_| "The working copy already exists or cannot be written.")?;
    let n = io::copy(&mut input, &mut out).map_err(|_| "Could not save the Blender project.")?;
    if n != info.len()
        || input.metadata().map_err(|_| CHOOSE)?.modified().ok() != info.modified().ok()
    {
        return Err(
            "The source changed as Studio copied it. Wait for Blender to finish saving.".into(),
        );
    }
    out.sync_all()
        .map_err(|_| "Could not finish saving the Blender project.".into())
}
pub(super) fn resolve(args: &Value, prior: Option<&Path>, consume: bool) -> Result<PathBuf> {
    let file = resolve_path(args, prior, consume)?;
    check_fixture_scope(&file)?;
    Ok(file)
}

static GENERATED: Mutex<Vec<[u8; 32]>> = Mutex::new(Vec::new());

fn fixture_digest(file: &Path) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    check(file)?;
    if fs::metadata(file).map_err(|_| CHOOSE)?.len() > 16 * 1024 * 1024 {
        return Err(CHOOSE.into());
    }
    Ok(Sha256::digest(fs::read(file).map_err(|_| CHOOSE)?).into())
}
pub(super) fn check_fixture_scope(file: &Path) -> Result<()> {
    if reviewing() {
        let hash = fixture_digest(file)?;
        if !GENERATED.lock().map_err(|_| CHOOSE)?.contains(&hash) {
            return Err(
                "Only a character created in the current verification session is available.".into(),
            );
        }
    }
    Ok(())
}
pub(super) fn accept_fixture(file: PathBuf) -> Result<Value> {
    if !reviewing() {
        return Err(CHOOSE.into());
    }
    let hash = fixture_digest(&file)?;
    let mut seen = GENERATED.lock().map_err(|_| CHOOSE)?;
    if seen.len() >= 8 {
        return Err("Start a fresh character verification session.".into());
    }
    seen.push(hash);
    drop(seen);
    pick_ticket(file, "Mica".into())
}

fn resolve_path(args: &Value, prior: Option<&Path>, consume: bool) -> Result<PathBuf> {
    if let Some(token) = args["ticket"].as_str() {
        let mut selected = SELECTED.lock().map_err(|_| CHOOSE)?;
        if selected.as_ref().is_some_and(|(id, _, time)| {
            time.elapsed().as_secs() <= 1800 && id.to_string() == token
        }) {
            return Ok(if consume {
                selected.take().unwrap().1
            } else {
                selected.as_ref().unwrap().1.clone()
            });
        }
        return Err(CHOOSE.into());
    }
    let previous = prior.ok_or(CHOOSE)?;
    if args["original"] == true {
        return plain_file(previous, "artist.blend");
    }
    plain_file(previous, "working.blend")
}
fn reviewing() -> bool {
    std::env::args().any(|a| a == "--verify-ui" || a == "--serve-ui")
}
#[cfg(windows)]
pub(super) fn choose(owner: usize) -> Result<Value> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    if reviewing() {
        return Err("Native file selection is disabled during verification.".into());
    }
    let filter: Vec<_> = "Blender project\0*.blend\0\0".encode_utf16().collect();
    let title: Vec<_> = "Choose a trusted Blender project\0"
        .encode_utf16()
        .collect();
    let mut name = vec![0u16; 32768];
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // SAFETY: The UTF-16, zero-terminated buffers outlive the dialog call.
    if unsafe { GetOpenFileNameW(&mut options) } == 0 {
        // SAFETY: Query the error immediately, on the same thread.
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(Value::Null)
        } else {
            Err(CHOOSE.into())
        };
    }
    let end = name.iter().position(|v| *v == 0).ok_or(CHOOSE)?;
    let file = PathBuf::from(String::from_utf16(&name[..end]).map_err(|_| CHOOSE)?);
    check(&file)?;
    let label = file
        .file_stem()
        .ok_or(CHOOSE)?
        .to_string_lossy()
        .chars()
        .take(60)
        .collect::<String>();
    pick_ticket(file, label)
}
fn pick_ticket(file: PathBuf, label: String) -> Result<Value> {
    let id = Uuid::new_v4();
    *SELECTED.lock().map_err(|_| CHOOSE)? = Some((id, file, Instant::now()));
    Ok(json!({"ticket":id,"name":label}))
}
#[cfg(not(windows))]
pub(super) fn choose(_owner: usize) -> Result<Value> {
    Err("Opening an external Blender project is currently available on Windows.".into())
}
pub(super) fn launch(storage: &Path, library: &Path, k: Uuid, action: &str) -> Result<Value> {
    if reviewing() {
        return Err("Opening programs is disabled during verification.".into());
    }
    let dir = path(library, k)?;
    let info = read(&dir, "job.json")?;
    if info["id"] != json!(k) || info["type"] != "render" || info["state"] != "ready" {
        return Err(OPEN.into());
    }
    let mut cmd = if action == "edit" {
        let bin = companion::locate(storage).ok_or(super::OFFLINE)?;
        let source = plain_file(
            &dir,
            if info["artist"] == true && !info["retarget"].is_object() {
                "artist.blend"
            } else {
                "shot.blend"
            },
        )?;
        let working = dir.join("working.blend");
        if !working.exists() {
            copy_project(&source, &working)?;
        }
        let editable = plain_file(&dir, "working.blend")?;
        check(&editable)?;
        let mut c = command(bin);
        c.args(["--factory-startup", "--disable-autoexec", "--offline-mode"])
            .arg(editable);
        c
    } else {
        #[cfg(windows)]
        let bin =
            PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows directory unavailable.")?)
                .join("explorer.exe");
        #[cfg(target_os = "macos")]
        let bin = PathBuf::from("/usr/bin/open");
        #[cfg(not(any(windows, target_os = "macos")))]
        let bin = PathBuf::from("/usr/bin/xdg-open");
        let mut c = command(bin);
        c.arg(&dir);
        c
    };
    let mut child = cmd
        .spawn()
        .map_err(|_| "Could not open the shot on this computer.")?;
    // The external artist application is intentionally independent of Studio.
    let _ = std::thread::Builder::new()
        .name("studio-artist".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(json!(true))
}
