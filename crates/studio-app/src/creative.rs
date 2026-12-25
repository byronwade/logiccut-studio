//! Animation is a local, opt-in companion. Render a typed recipe away from
//! OBS, then offer only a finished clip to the compositor. Assets from another
//! artist require a separate, explicit decision in the native application.
mod artist;
mod cache;
mod companion;
mod exchange;
mod geometry;
mod motion;
mod preview;
mod recipe;
mod render;
mod rig;
mod stems;
pub use recipe::CATALOG;

use crate::{process_job::ProcessJob, Phase6, StudioResult as Result};
use serde_json::{json, Value};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::Manager;
use uuid::Uuid;

const LIMIT: u64 = 128 * 1024;
fn metadata_limit(name: &str) -> u64 {
    if matches!(name, "request.json" | "job.json") {
        4 * 1024 * 1024
    } else {
        LIMIT
    }
}
const CANCELLED: &str = "Render canceled. No layer changed.";
const STORAGE: &str = "Could not access the Studio shot library.";
const SOURCE: &str = "This shot is missing a file. Render a new version.";
const OPEN: &str = "Select a shot in Animation.";
const OFFLINE: &str = "Install Blender 5 in Animation, then render again.";
const WORKER: &str = include_str!("../../../scripts/studio_blender.py");

/// Deliberately leave CPU, video encoders and GPU headroom for capture.
/// One in background across all windows, including companion installation.
static ACTIVE: Mutex<Option<(Uuid, Arc<AtomicBool>)>> = Mutex::new(None);

struct Task {
    id: Uuid,
    storage: PathBuf,
    dir: PathBuf,
    cancel: Arc<AtomicBool>,
    blender: Option<PathBuf>,
    ffmpeg: Option<PathBuf>,
}

fn command(bin: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(bin);
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    // Blender has no need for credentials or arbitrary user startup hooks.
    // Load only the normal libraries, OS configuration and GPU drivers.
    c.env_clear();
    for k in [
        "SystemRoot",
        "WINDIR",
        "PROGRAMFILES",
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "TMPDIR",
        "PATH",
        "LANG",
        "LC_ALL",
        "LD_LIBRARY_PATH",
        "XDG_RUNTIME_DIR",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "PATHEXT",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
    ] {
        if let Some(v) = std::env::var_os(k) {
            c.env(k, v);
        }
    }
    c.env("PYTHONDONTWRITEBYTECODE", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("MKL_NUM_THREADS", "1")
        .env("OMP_NUM_THREADS", "3");
    c
}
fn checkpoint(task: &Task) -> Result<()> {
    if task.cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    Ok(())
}
fn run_child(task: &Task, cmd: &mut Command, timeout: u64, failure: &str) -> Result<()> {
    checkpoint(task)?;
    cmd.current_dir(&task.dir);
    let (mut child, job) = ProcessJob::spawn(cmd, failure)?;
    let start = Instant::now();
    loop {
        let exit = child.try_wait();
        if exit.is_err()
            || task.cancel.load(Ordering::Acquire)
            || start.elapsed() > Duration::from_secs(timeout)
        {
            job.terminate();
            let _ = child.kill();
            let _ = child.wait();
            checkpoint(task)?;
            return Err(if exit.is_err() {
                failure.into()
            } else {
                "Rendering took too long. Try a shorter take or a smaller frame.".into()
            });
        }
        if let Ok(Some(status)) = exit {
            return if status.success() {
                Ok(())
            } else {
                Err(failure.into())
            };
        }
        thread::sleep(Duration::from_millis(88));
    }
}
fn direct(base: &Path, p: &Path, folder: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(p) else {
        return false;
    };
    if meta.is_symlink()
        || if folder {
            !meta.is_dir()
        } else {
            !meta.is_file()
        }
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    p.canonicalize()
        .ok()
        .zip(base.canonicalize().ok())
        .is_some_and(|(v, dir)| v.parent() == Some(dir.as_path()))
}
fn safe_dir(base: &Path, name: &str) -> Result<PathBuf> {
    let p = base.join(name);
    match fs::create_dir(&p) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(STORAGE.into()),
    }
    if !direct(base, &p, true) {
        return Err(STORAGE.into());
    }
    Ok(p)
}
fn plain_file(base: &Path, name: &str) -> Result<PathBuf> {
    let p = base.join(name);
    if !direct(base, &p, false) {
        return Err(SOURCE.into());
    }
    Ok(p)
}
fn save(base: &Path, name: &str, v: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(v).map_err(|_| STORAGE)?;
    if bytes.len() as u64 > metadata_limit(name) {
        return Err("Shot metadata is too large.".into());
    }
    crate::productions::atomic(&base.join(name), &bytes).map_err(|_| STORAGE.into())
}
fn read(base: &Path, name: &str) -> Result<Value> {
    let p = plain_file(base, name)?;
    if fs::metadata(&p).map_err(|_| SOURCE)?.len() > metadata_limit(name) {
        return Err(SOURCE.into());
    }
    let bytes = fs::read(p).map_err(|_| SOURCE)?;
    serde_json::from_slice(&bytes).map_err(|_| SOURCE.into())
}
fn id(v: &Value) -> Result<Uuid> {
    v.as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or(OPEN.into())
}
fn path(library: &Path, id: Uuid) -> Result<PathBuf> {
    let p = library.join(id.to_string());
    if !direct(library, &p, true) {
        return Err(OPEN.into());
    }
    Ok(p)
}
fn active() -> Option<Uuid> {
    ACTIVE.lock().ok().and_then(|g| g.as_ref().map(|(k, _)| *k))
}
fn capabilities(root: &Path, storage: &Path) -> Value {
    let mut caps = companion::capabilities(storage);
    caps["ffmpeg"] = json!(render::ffmpeg(root).is_some());
    caps["standin"] = json!(preview::available(root));
    caps["running"] = json!(active());
    caps
}
fn status(library: &Path, k: Uuid) -> Result<Value> {
    let dir = path(library, k)?;
    let mut job = read(&dir, "job.json")?;
    if job["id"] != json!(k) || !job.is_object() {
        return Err(OPEN.into());
    }
    if job["state"] == "running" {
        if active() != Some(k) {
            job["state"] = json!("interrupted");
            job["issue"] = json!("Studio closed before this render finished.");
        } else if let Ok(p) = read(&dir, "progress.json") {
            job["stage"] = p["stage"].clone();
            job["frame"] = p["frame"].clone();
            job["frames"] = p["frames"].clone();
        }
    }
    if job["type"] == "render" {
        job["working"] = json!(plain_file(&dir, "working.blend").is_ok());
        job["voice"] = json!(plain_file(&dir, "dialogue.wav").is_ok());
        if job["state"] == "ready" {
            let media = plain_file(&dir, render::output_name(&job["recipe"]));
            let source = plain_file(
                &dir,
                if job["artist"] == true && !job["retarget"].is_object() {
                    "artist.blend"
                } else {
                    "shot.blend"
                },
            );
            if let Ok(file) = media {
                job["file"] = json!(file);
            } else {
                job["state"] = json!("missing");
                job["issue"] = json!(SOURCE);
            }
            job["editable"] = json!(source.is_ok());
        }
    }
    Ok(job)
}
fn index(library: &Path) -> Result<Value> {
    let mut entries = fs::read_dir(library)
        .map_err(|_| STORAGE)?
        .filter_map(|entry| {
            let ent = entry.ok()?;
            let key = Uuid::parse_str(ent.file_name().to_str()?).ok()?;
            let time = ent.metadata().ok()?.modified().ok()?;
            Some((time, key))
        })
        .take(4096)
        .collect::<Vec<_>>();
    entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut rows = Vec::new();
    for (_, k) in entries.into_iter().take(120) {
        let Ok(r) = status(library, k) else { continue };
        if r["type"] != "render" {
            continue;
        }
        rows.push(json!({
            "id":k,"name":r["recipe"]["name"],"subject":r["recipe"]["subject"],
            "created":r["created"],"state":r["state"],"file":r["file"],
            "parent":r["parent"],"artist":r["artist"],"working":r["working"],
            "width":r["recipe"]["width"],"seconds":r["recipe"]["seconds"]
        }));
    }
    rows.sort_unstable_by_key(|v| std::cmp::Reverse(v["created"].as_i64().unwrap_or(0)));
    Ok(Value::Array(rows))
}
fn stop(k: Uuid) -> Result<Value> {
    if preview::abort(k) {
        return Ok(json!(true));
    }
    let guard = ACTIVE.lock().map_err(|_| STORAGE)?;
    if let Some((running, cancel)) = guard.as_ref() {
        if *running == k {
            cancel.store(true, Ordering::Release);
            return Ok(json!(true));
        }
    }
    Err("That task already finished.".into())
}

struct Submission {
    recipe: Value,
    preview: Option<preview::Capture>,
    parent: Option<Uuid>,
    artist: Option<PathBuf>,
    retarget: Option<Value>,
    voice: Option<PathBuf>,
    stems: Vec<stems::Stem>,
    audible: bool,
    resume: bool,
    download: bool,
}
fn start(root: &Path, storage: &Path, library: &Path, input: Submission) -> Result<Value> {
    let lease=crate::movie::claim_write()?;
    let mut guard = ACTIVE.lock().map_err(|_| STORAGE)?;
    if guard.is_some() || rig::scanning() || preview::capturing() {
        return Err("Finish or cancel the current animation first.".into());
    }
    let blender = if input.preview.is_some() {
        None
    } else {
        companion::locate(storage)
    };
    let ffmpeg = render::ffmpeg(root);
    if !input.download {
        if blender.is_none() && input.preview.is_none() {
            return Err(OFFLINE.into());
        }
        if ffmpeg.is_none() {
            return Err("Install FFmpeg for background rendering.".into());
        }
    }
    let id = input
        .preview
        .as_ref()
        .map(|p| p.id)
        .unwrap_or_else(Uuid::new_v4);
    let cancel = Arc::new(AtomicBool::new(false));
    let dir = library.join(id.to_string());
    fs::create_dir(&dir).map_err(|_| STORAGE)?;
    if !direct(library, &dir, true) {
        return Err(STORAGE.into());
    }
    let mut job = json!({
        "id":id,"type":if input.download{"download"}else{"render"},"parent":input.parent,
        "state":"running","stage":if input.download{"Connecting"}else{"Preparing"},
        "recipe":input.recipe,"artist":input.artist.is_some(),"audible":input.audible,
        "retarget":input.retarget,
        "created":chrono::Utc::now().timestamp_millis()
    });
    if let Some(c) = &input.preview {
        job["standin"] = json!(true);
        job["sourceAlpha"] = json!(c.source_alpha);
        job["stage"] = json!("Finishing preview");
    }
    if !input.stems.is_empty() {
        job["stems"] = stems::summary(&input.stems);
    }
    save(&dir, "job.json", &job)?;
    let task = Task {
        id,
        storage: storage.to_path_buf(),
        dir,
        cancel: cancel.clone(),
        blender,
        ffmpeg,
    };
    *guard = Some((id, cancel));
    let ack = job.clone();
    let spawned = thread::Builder::new()
        .name("studio-blender".into())
        .spawn(move || {
            let _lease=lease;
            let outcome = std::panic::catch_unwind(|| {
                if input.download {
                    companion::download(&task).map(|_| json!({}))
                } else if let Some(c) = &input.preview {
                    preview::mux(&task, c)
                } else {
                    render::run(&task, &input)
                }
            })
            .unwrap_or_else(|_| Err("The Blender task stopped unexpectedly.".into()));
            match outcome {
                Ok(info) => {
                    if info["retarget"].is_object() {
                        job["retarget"] = info["retarget"].clone();
                    }
                    job["state"] = json!("ready");
                    job["info"] = info;
                    job["stage"] = json!("Ready");
                }
                Err(e) => {
                    job["state"] = json!(if task.cancel.load(Ordering::Acquire) {
                        "canceled"
                    } else {
                        "failed"
                    });
                    job["issue"] = json!(e);
                }
            }
            job["completed"] = json!(chrono::Utc::now().timestamp_millis());
            let _ = save(&task.dir, "job.json", &job);
            if let Ok(mut slot) = ACTIVE.lock() {
                if slot.as_ref().is_some_and(|(k, _)| *k == task.id) {
                    *slot = None;
                }
            }
        });
    if spawned.is_err() {
        *guard = None;
        return Err("Could not start the animation worker.".into());
    }
    Ok(ack)
}
fn dispatch(root: &Path, action: &str, args: Value, owner: usize) -> Result<Value> {
    if action == "preview_frame" {
        return preview::frame(&args);
    }
    if action == "preview_frames" {
        return preview::frames(&args);
    }
    if action == "preview_abort" {
        return Ok(json!(preview::abort(id(&args["id"])?)));
    }
    if action == "preview_start" {
        return preview::begin(root, &args);
    }
    // In-memory timeline operations never touch disk.
    if action == "actor_poses" {
        return Ok(motion::actor_tables(&recipe::validate(
            args["recipe"].clone(),
        )?));
    }
    if matches!(action, "poses" | "validate") {
        let data = recipe::validate(args["recipe"].clone())?;
        return Ok(if action == "poses" {
            motion::table(&data)
        } else {
            json!({"recipe":data})
        });
    }
    let storage = crate::artifact_dir(root);
    fs::create_dir_all(&storage).map_err(|_| STORAGE)?;
    let library = safe_dir(&storage, "shots")?;
    match action {
        "capabilities" => Ok(capabilities(root, &storage)),
        "library" => index(&library),
        "save_blend" | "export_glb" => exchange::run(&storage, &library, action, &args, owner),
        "open_glb_set" | "inspect_glb_set" | "read_glb_layer" | "read_glb_view"
        | "fork_glb_set" | "edit_glb_set" | "restore_glb_set" | "save_glb_copy" => {
            geometry::set_gate::route(root, &storage, action, &args, owner)
        }
        "pick_model" | "import_model" | "import_scan" | "import_hull" | "model" | "model_info"
        | "relink_model" | "save_set" | "pick_set" | "import_set" | "save_stem" => {
            geometry::route(&storage, action, &args, owner)
        }
        "preview_finish" => start(root, &storage, &library, preview::finish(&args)?),
        "status" => status(&library, id(&args["id"])?),
        "cancel" => stop(id(&args["id"])?),
        "poster" => render::poster(&library, id(&args["id"])?),
        "pick" if rig::fixture_enabled(&storage) => rig::fixture(&storage, &args),
        "pick" => artist::choose(owner),
        "probe" => rig::probe(&storage, &library, &args),
        "folder" | "edit" => artist::launch(&storage, &library, id(&args["id"])?, action),
        "download" if args["confirmed"] == true => {
            if std::env::args().any(|s| s == "--verify-ui") {
                return Err("Downloads are disabled during verification.".into());
            }
            start(
                root,
                &storage,
                &library,
                Submission {
                    recipe: Value::Null,
                    preview: None,
                    parent: None,
                    artist: None,
                    retarget: None,
                    voice: None,
                    stems: Vec::new(),
                    audible: false,
                    resume: false,
                    download: true,
                },
            )
        }
        "render" | "resume" => {
            let resume = action == "resume";
            let parent = if args["prior"].is_null() {
                None
            } else {
                Some(id(&args["prior"])?)
            };
            let prior = parent.map(|k| status(&library, k)).transpose()?;
            let previous = parent.map(|k| path(&library, k)).transpose()?;
            if resume
                && !prior.as_ref().is_some_and(|v| {
                    v["type"] == "render"
                        && matches!(
                            v["state"].as_str(),
                            Some("canceled" | "failed" | "interrupted")
                        )
                        && v["artist"] != true
                        && v["standin"] != true
                })
            {
                return Err("Select an interrupted Studio render.".into());
            }
            let recipe = recipe::validate(if resume {
                prior.as_ref().unwrap()["recipe"].clone()
            } else {
                args["recipe"].clone()
            })?;
            let retarget = rig::mapping(&args, &recipe)?;
            let stems =
                stems::resolve(&args, &recipe, previous.as_deref(), prior.as_ref(), resume)?;
            if !resume {
                for row in args["stems"].as_array().into_iter().flatten() {
                    if let Some(v) = row["voice"].as_str() {
                        crate::security::validate_paths(&json!({"file":v}), root)?;
                    }
                }
            }
            let artist = if args["artist"] == true {
                if args["trusted"] != true || resume {
                    return Err("Review the Blender source before rendering.".into());
                }
                Some(artist::resolve(&args, previous.as_deref(), true)?)
            } else {
                None
            };
            let voice = if let Some(v) = args["voice"].as_str().filter(|s| !s.is_empty() && !resume)
            {
                crate::security::validate_paths(&json!({"file":v}), root)?;
                Some(PathBuf::from(v))
            } else if args["reuseVoice"] == true
                || resume && prior.as_ref().is_some_and(|v| v["voice"] == true)
            {
                Some(plain_file(
                    previous.as_deref().ok_or(OPEN)?,
                    "dialogue.wav",
                )?)
            } else {
                None
            };
            let audible = voice.is_some()
                && if resume {
                    prior.as_ref().unwrap()["audible"] == true
                } else {
                    args["audible"] == true
                };
            start(
                root,
                &storage,
                &library,
                Submission {
                    recipe,
                    preview: None,
                    parent,
                    artist,
                    retarget,
                    voice,
                    stems,
                    audible,
                    resume,
                    download: false,
                },
            )
        }
        _ => Err("That action is unavailable in Animation.".into()),
    }
}

/// Only the bundled main editor can pick a file, launch or install Blender.
/// No model prompt is passed as an executable, path or evaluated expression.
#[tauri::command]
pub async fn studio_shot(
    window: tauri::Window,
    state: tauri::State<'_, Phase6>,
    action: String,
    args: Option<Value>,
) -> Result<Value> {
    if window.label() != "main" {
        return Err("Open Animation in the main Studio window.".into());
    }
    let args = args.unwrap_or_else(|| json!({}));
    if let Some(voice) = args["voice"].as_str().filter(|s| !s.is_empty()) {
        if !window.asset_protocol_scope().is_allowed(Path::new(voice)) {
            return Err("Choose the dialogue clip from this computer first.".into());
        }
    }
    let root = state.root.clone();
    if let Some(tracks) = args["stems"].as_array() {
        if tracks.len() > 8 {
            return Err("Use up to eight dialogue tracks.".into());
        }
        for track in tracks {
            if let Some(voice) = track["voice"].as_str() {
                if !window.asset_protocol_scope().is_allowed(Path::new(voice)) {
                    return Err("Choose each dialogue clip on this computer first.".into());
                }
            }
        }
    }
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|_| "The editor window closed.")?.0 as usize;
    #[cfg(not(windows))]
    let owner = 0;
    tauri::async_runtime::spawn_blocking(move || dispatch(&root, &action, args, owner))
        .await
        .map_err(|_| "The animation task stopped.".to_owned())?
}

#[cfg(test)]
mod tests;
