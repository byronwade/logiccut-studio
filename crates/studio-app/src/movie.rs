//! Local movie editing service. Explicitly chosen inputs and fresh job folders.
//! A bounded render queue is independent of the capture thread and render loop.
use crate::{application_root, artifact_dir, process_job::ProcessJob, StudioResult};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::Manager;
use uuid::Uuid;

pub(crate) mod exports;
pub(crate) mod handoff;

const MEDIA: &str = "mp4 m4v mov mkv webm avi mpg mpeg m2v mxf m2ts ts mts flv ogv 3gp gif vob dv wmv mp3 mp2 flac aif aiff wav m4a aac ogg opus weba wma ac3 caf dts mka alac png bmp tga jpg jpeg tif tiff webp exr dpx avif";
const PROJECTS: &str = "prproj xml fcpxml lcmovie srt vtt";
const MAX_PAYLOAD: usize = 48 * 1024 * 1024;
const MAX_QUEUED: usize = 10;
const IN_PROGRESS: &[&str] = &["queued", "running"];
type Stop = Arc<AtomicBool>;

fn suffix(p: &Path) -> String {
    p.extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn listed(name: &str, allowed: &str) -> bool {
    allowed.split_ascii_whitespace().any(|n| n == name)
}

fn storage(root: &Path) -> StudioResult<PathBuf> {
    movie_folder(&artifact_dir(root))
}

fn movie_folder(dir: &Path) -> StudioResult<PathBuf> {
    fs::create_dir_all(dir).map_err(|_| "Create a writable Studio library.")?;
    let movie = dir.join("movies");
    fs::create_dir_all(&movie).map_err(|_| "Create a writable movie library.")?;
    let base = dir
        .canonicalize()
        .map_err(|_| "The Studio library is unavailable.")?;
    let target = movie
        .canonicalize()
        .map_err(|_| "The movie library is unavailable.")?;
    let link = fs::symlink_metadata(&movie).is_ok_and(|m| m.is_symlink());
    if link || target.parent() != Some(base.as_path()) {
        return Err(crate::linked_media::LINKED_MOVIES.into());
    }
    Ok(movie)
}

/// An export's folder, or the movies folder around it, can become a link at any
/// time. Nothing behind one is offered, written or removed.
pub(crate) fn own_folder(dir: &Path) -> StudioResult<()> {
    let link = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink());
    if dir.parent().is_some_and(link) {
        return Err(crate::linked_media::LINKED_MOVIES.into());
    }
    if link(dir) {
        return Err(crate::linked_media::LINKED.into());
    }
    Ok(())
}

fn fresh(root: &Path) -> StudioResult<(String, PathBuf)> {
    let id = Uuid::new_v4().to_string();
    let output = storage(root)?.join(&id);
    fs::create_dir(&output).map_err(|_| "Studio could not create a new export folder.")?;
    Ok((id, output))
}

fn normal(s: &str) -> bool {
    let p = s.replace('\\', "/");
    let absolute = if cfg!(windows) {
        p.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && p.as_bytes().get(1..3) == Some(b":/")
    } else {
        p.starts_with('/')
    };
    absolute
        && p.len() <= 4096
        && !p.starts_with("//")
        && !p.chars().any(char::is_control)
        && !p
            .split('/')
            .any(|v| v == "." || v == ".." || v.ends_with([' ', '.']))
        && !p
            .get(2..)
            .unwrap_or("*")
            .contains([':', '*', '?', '"', '<', '>', '|'])
}

const NETWORK: &str =
    "Studio can't edit files on a network drive yet. Copy this file to this PC first.";

pub(crate) fn display_path(p: &Path) -> StudioResult<String> {
    let value = p.to_str().ok_or("Choose a path with valid text.")?;
    #[cfg(windows)]
    let value = value.strip_prefix(r"\\?\").unwrap_or(value);
    #[cfg(windows)]
    if value.starts_with(r"UNC\") || value.starts_with(r"\\") {
        return Err(NETWORK.into());
    }
    if !normal(value) {
        return Err("Choose a local media file.".into());
    }
    Ok(value.to_owned())
}

fn check_path(value: &str, project: bool) -> StudioResult<(String, PathBuf)> {
    if !normal(value) {
        return Err("Choose an ordinary file on a local drive.".into());
    }
    let p = Path::new(value);
    let ext = suffix(p);
    if !listed(&ext, if project { PROJECTS } else { MEDIA }) {
        return Err("Choose a listed movie, sound, still or edit.".into());
    }
    let path = p.canonicalize().map_err(|_| "Relink the missing source.")?;
    if !path.is_file() || suffix(&path) != ext {
        return Err("Relink the original file.".into());
    }
    Ok((display_path(&path)?, path))
}

fn generated(base: &Path, file: &Path) -> bool {
    // file was resolved by check_path. Compare its actual parent under the
    // library, never the result of following a redirected library subfolder.
    let Ok(base) = base.canonicalize() else {
        return false;
    };
    let Ok(relative) = file.strip_prefix(&base) else {
        return false;
    };
    let mut parts = relative.iter();
    let Some(dir) = parts.next().and_then(|p| p.to_str()) else {
        return false;
    };
    parts.next().is_some()
        && matches!(
            dir,
            "movies"
                | "recordings"
                | "takes"
                | "sessions"
                | "capture"
                | "replays"
                | "logiccut-jobs"
                | "productions"
                | "shots"
                | "generated"
                | "post"
                | "isolated"
                | "shared"
        )
}

fn unapproved(library: &Path, asked: &str) -> &'static str {
    if crate::linked_media::linked(library, Path::new(asked)) {
        crate::linked_media::LINKED
    } else {
        "Drop this file on Editing or choose it in the media library to link it."
    }
}

fn grant(path: &str) -> String {
    format!("logiccut.movie.media/1\n{path}")
}

/// Reopening a production can restore only a grant issued by this desktop for
/// that exact canonical path. External project references are offline by default.
pub(crate) fn approved(
    window: &tauri::Window,
    root: &Path,
    entry: &Value,
    project: bool,
) -> StudioResult<String> {
    approval(window, root, entry, project, false).map(|result| result.0)
}

fn approval(
    window: &tauri::Window,
    root: &Path,
    entry: &Value,
    project: bool,
    rotating: bool,
) -> StudioResult<(String, bool)> {
    let asked = entry["path"].as_str().unwrap_or("");
    let (raw, path) = check_path(asked, project)?;
    let scope = window.asset_protocol_scope();
    let visible = scope.is_allowed(&raw);
    let current = visible || scope.is_allowed(&path) || generated(&artifact_dir(root), &path);
    let reusable = !project
        && (!current || rotating)
        && entry["grant"].as_str().is_some_and(|ticket| {
            !ticket.is_empty()
                && ticket.len() <= 16384
                && crate::phase6::unprotect(ticket).is_ok_and(|saved| saved == grant(&raw))
        });
    let allowed = current || reusable;
    if !allowed {
        return Err(unapproved(&artifact_dir(root), asked).into());
    }
    if !project && !visible {
        scope.allow_file(&raw).map_err(|e| e.to_string())?;
    }
    Ok((raw, reusable))
}

fn authorize(
    window: &tauri::Window,
    root: &Path,
    args: &mut Value,
    limit: usize,
) -> StudioResult<()> {
    let inputs = args["entries"]
        .as_array_mut()
        .filter(|v| v.len() <= limit)
        .ok_or("Too many source files.")?;
    let mut seen = HashSet::new();
    for item in inputs {
        let id = item["id"].as_str().ok_or("Missing source ID.")?.to_owned();
        if !seen.insert(id.clone()) {
            return Err("Each source needs its own ID.".into());
        }
        let path = approved(window, root, item, false)?;
        *item = json!({"path":path,"id":id,"thumb":item["thumb"]!=false});
    }
    Ok(())
}

fn open_entries(window: &tauri::Window, root: &Path, args: &Value) -> StudioResult<Value> {
    let list = args["entries"]
        .as_array()
        .filter(|a| a.len() <= 4096)
        .ok_or("Link up to 4096 files at a time.")?;
    let mut values = Vec::with_capacity(list.len());
    for item in list {
        match approval(window, root, item, false, true) {
            Err(message) => values.push(json!({"id":item["id"],"error":message})),
            Ok((path, reusable)) => {
                let meta = fs::metadata(&path).ok();
                let modified = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos().to_string());
                // Renew moved or unavailable grants only after explicit scope approval.
                let ticket = if reusable {
                    Value::Null
                } else {
                    crate::phase6::protect(&grant(&path))
                        .map(Value::String)
                        .unwrap_or(Value::Null)
                };
                values.push(json!({"id":item["id"],"path":path, "grant":ticket,
                    "size":meta.map(|m|m.len()),"modified":modified,
                    "captured":crate::take_time::captured(Path::new(&path))}));
            }
        }
    }
    Ok(json!({"entries":values}))
}

fn worker_cmd(root: &Path, dir: &Path) -> StudioResult<Command> {
    let script = root.join("scripts/studio_movie.py");
    if !script.is_file() {
        return Err("Install the Studio movie tools to continue.".into());
    }
    let py = [
        "bin/python/python.exe",
        ".runtime/Scripts/python.exe",
        "bin/python3",
        ".runtime/bin/python3",
    ]
    .iter()
    .map(|p| root.join(p))
    .find(|p| p.is_file())
    .or_else(|| std::env::var_os("LOGICCUT_PYTHON").map(PathBuf::from))
    .unwrap_or_else(crate::logiccut_bridge::python);
    let mut cmd = Command::new(py);
    cmd.args(["-I", "-B", "-X", "utf8"])
        .arg(script)
        .current_dir(dir);
    for (name, var) in [("ffmpeg", "STUDIO_FFMPEG"), ("ffprobe", "STUDIO_FFPROBE")] {
        let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let bundled = ["bin", "bin/ffmpeg", "ffmpeg/bin", ""]
            .iter()
            .map(|s| root.join(s).join(&exe))
            .find(|p| p.is_file());
        cmd.env_remove(var);
        if let Some(file) = bundled {
            cmd.env(var, file);
        }
    }
    cmd.env_remove("FFREPORT").env_remove("AV_LOG_FORCE_COLOR");
    Ok(cmd)
}

fn parse(bytes: &[u8]) -> StudioResult<Value> {
    let result: Value =
        serde_json::from_slice(bytes).map_err(|_| "The movie worker returned incomplete data.")?;
    if let Some(message) = result["error"].as_str() {
        return Err(message.to_owned());
    }
    Ok(result)
}

static ANALYSIS: Mutex<()> = Mutex::new(());

fn inspect(root: &Path, request: &Value) -> StudioResult<Value> {
    let _guard = ANALYSIS.lock().map_err(|_| "Media analysis is busy.")?;
    let timeout = match request["action"].as_str() {
        // FFmpeg can take many seconds to start on a busy computer.
        Some("formats") => 90,
        Some("wave") => 105,
        Some("read") => 50,
        _ => 240,
    };
    let cmd = worker_cmd(root, &storage(root)?)?;
    let bytes = crate::ai_chat::bounded_output(
        cmd,
        request.to_string(),
        Duration::from_secs(timeout),
        MAX_PAYLOAD,
    )?;
    parse(&bytes)
}

const RELINK_SOURCE: &str =
    "A linked source changed. Relink it in the movie library and review the edit before exporting.";

const IN_USE: &str = "This file is in use by another program. Close it there, then try again.";
const UNREADABLE: &str = "Windows could not read this file. Check that it opens elsewhere, then try again.";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InputStamp {
    identity: (u64, u128),
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
}

// Use the filesystem identifier as well as canonical path, byte count and
// timestamp. Replacing a clip with a same-sized copy must stop a queued export.
#[cfg(windows)]
fn media_id(file: &File) -> StudioResult<(u64, u128)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO,
    };
    let handle = file.as_raw_handle();
    let mut info = FILE_ID_INFO::default();
    // SAFETY: file owns the handle until return and both structures are
    // allocated with the exact size and alignment required by the API.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok != 0 {
        return Ok((
            info.VolumeSerialNumber,
            u128::from_le_bytes(info.FileId.Identifier),
        ));
    }
    let mut fallback = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(handle, &mut fallback) } == 0 {
        return Err(RELINK_SOURCE.into());
    }
    let id = ((fallback.nFileIndexHigh as u128) << 32) | fallback.nFileIndexLow as u128;
    Ok((fallback.dwVolumeSerialNumber as u64, id))
}

#[cfg(unix)]
fn media_id(file: &File) -> StudioResult<(u64, u128)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().map_err(|_| RELINK_SOURCE)?;
    Ok((meta.dev(), meta.ino() as u128))
}

#[cfg(not(any(unix, windows)))]
fn media_id(_: &File) -> StudioResult<(u64, u128)> {
    Err(RELINK_SOURCE.into())
}

impl InputStamp {
    /// A source for a job, which has to be able to read it.
    pub(crate) fn read(path: &Path) -> StudioResult<Self> {
        let stamp = Self::look(path)?;
        File::open(path).map_err(|e| match e.raw_os_error() {
            Some(32 | 33) if cfg!(windows) => IN_USE,
            Some(5) if cfg!(windows) => UNREADABLE,
            _ => RELINK_SOURCE,
        })?;
        Ok(stamp)
    }

    /// Which file this is. It can be told while another program is using it.
    fn look(path: &Path) -> StudioResult<Self> {
        let canonical = path.canonicalize().map_err(|_| RELINK_SOURCE)?;
        // The picker and asset scope have already resolved each path. Do
        // not follow any new link that appeared while the job was waiting.
        if display_path(&canonical)? != path.to_str().ok_or(RELINK_SOURCE)? {
            return Err(RELINK_SOURCE.into());
        }
        let mut open = OpenOptions::new();
        open.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::access_mode(&mut open, 0);
        let file = open.open(path).map_err(|_| RELINK_SOURCE)?;
        let metadata = file.metadata().map_err(|_| RELINK_SOURCE)?;
        if !metadata.is_file() {
            return Err(RELINK_SOURCE.into());
        }
        Ok(Self {
            identity: media_id(&file)?,
            path: path.to_owned(),
            size: metadata.len(),
            modified: metadata.modified().map_err(|_| RELINK_SOURCE)?,
        })
    }

    pub(crate) fn verify(&self) -> StudioResult<()> {
        if &Self::look(&self.path)? != self {
            return Err(RELINK_SOURCE.into());
        }
        Ok(())
    }

    fn matches(&self, asset: &Value) -> bool {
        if asset["size"].as_u64().is_some_and(|size| size != self.size) {
            return false;
        }
        if let Some(expected) = asset["modified"].as_str().filter(|s| !s.is_empty()) {
            let Some(current) = self.modified.duration_since(std::time::UNIX_EPOCH).ok() else {
                return false;
            };
            if expected != current.as_nanos().to_string() {
                return false;
            }
        }
        true
    }
}

fn sources(args: &Value, restore: bool) -> StudioResult<Vec<InputStamp>> {
    if restore {
        let name = args["path"].as_str().ok_or(RELINK_SOURCE)?;
        return Ok(vec![InputStamp::read(Path::new(name))?]);
    }
    let assets = args["movie"]["assets"]
        .as_array()
        .ok_or("Open a movie before exporting.")?
        .iter()
        .filter_map(|a| a["id"].as_str().map(|id| (id, a)))
        .collect::<std::collections::HashMap<_, _>>();
    args["entries"]
        .as_array()
        .ok_or(RELINK_SOURCE)?
        .iter()
        .map(|item| {
            let id = item["id"].as_str().ok_or(RELINK_SOURCE)?;
            let path = item["path"].as_str().ok_or(RELINK_SOURCE)?;
            let asset = assets.get(id).ok_or(RELINK_SOURCE)?;
            // An edit can have many files, so say which one it is.
            let stamp = InputStamp::read(Path::new(path)).map_err(|why| match asset["name"].as_str() {
                Some(name) if why == IN_USE => why.replacen("This file", name, 1),
                Some(name) if why == UNREADABLE => why.replacen("this file", name, 1),
                _ => why,
            })?;
            if !stamp.matches(asset) {
                return Err(RELINK_SOURCE.into());
            }
            Ok(stamp)
        })
        .collect()
}

struct Job {
    id: String,
    folder: PathBuf,
    action: String,
    payload: Option<Value>,
    sources: Vec<InputStamp>,
    stop: Stop,
    status: &'static str,
    info: Value,
    made: exports::Made,
}
impl Job {
    fn state(&self) -> Value {
        let mut state = self.info.clone();
        state["id"] = json!(self.id);
        state["action"] = json!(self.action);
        state["status"] = json!(self.status);
        if self.status == "running" {
            if let Some(data) = fs::read(self.folder.join("progress.json"))
                .ok()
                .filter(|b| b.len() < 1024)
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            {
                state["progress"] = data["progress"].clone();
                state["phase"] = data["phase"].clone();
            }
        }
        state
    }
}
static JOBS: LazyLock<Mutex<VecDeque<Job>>> = LazyLock::new(|| Mutex::new(VecDeque::new()));
// Close is exclusive with submissions, output copies and file write jobs.
// These short-lived leases contain no mutex guard across an await.
#[derive(Default)]
struct ExitState {
    operations: usize,
    closing: bool,
}
static EXIT_STATE: Mutex<ExitState> = Mutex::new(ExitState {
    operations: 0,
    closing: false,
});
const WAIT_FOR_MOVIE: &str =
    "A movie is still being saved. Finish or cancel the export before closing Studio.";

pub struct WriteLease(());
impl Drop for WriteLease {
    fn drop(&mut self) {
        if let Ok(mut state) = EXIT_STATE.lock() {
            state.operations = state.operations.saturating_sub(1);
        }
    }
}

pub(crate) struct Closing(());
impl Drop for Closing {
    fn drop(&mut self) {
        if let Ok(mut state) = EXIT_STATE.lock() {
            state.closing = false;
        }
    }
}

pub fn claim_write() -> StudioResult<WriteLease> {
    let mut state = EXIT_STATE.lock().map_err(|_| WAIT_FOR_MOVIE)?;
    if state.closing {
        return Err("Studio is closing. Start the job when the movie is open.".into());
    }
    state.operations += 1;
    Ok(WriteLease(()))
}

pub(crate) fn begin_close() -> StudioResult<Closing> {
    let mut state = EXIT_STATE.lock().map_err(|_| WAIT_FOR_MOVIE)?;
    if state.closing || state.operations != 0 {
        return Err(WAIT_FOR_MOVIE.into());
    }
    let queue = JOBS.lock().map_err(|_| WAIT_FOR_MOVIE)?;
    if queue.iter().any(|job| IN_PROGRESS.contains(&job.status)) {
        return Err(WAIT_FOR_MOVIE.into());
    }
    state.closing = true;
    Ok(Closing(()))
}

pub(crate) const CANCELLED: &str = "Export cancelled. Your edit is unchanged.";

/// `gentle` leaves the processor to everything else that runs.
pub(crate) fn run_job(
    root: &Path,
    dir: &Path,
    request: Value,
    stop: Stop,
    sources: &[InputStamp],
    gentle: bool,
) -> StudioResult<Value> {
    own_folder(dir)?;
    for source in sources {
        source.verify()?;
    }
    let mut cmd = worker_cmd(root, dir)?;
    let content = request.to_string().into_bytes();
    drop(request);
    if content.len() > MAX_PAYLOAD {
        return Err("Split this production into smaller sequences.".into());
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000 | if gentle { 0x4000 } else { 0 });
    }
    #[cfg(not(windows))]
    let _ = gentle;
    let (mut child, job) = ProcessJob::spawn(
        &mut cmd,
        "Install a local Python runtime for the movie service.",
    )?;
    let mut input = child.stdin.take().ok_or("Missing movie input.")?;
    let mut output = child.stdout.take().ok_or("Missing movie result.")?;
    let writer = std::thread::spawn(move || input.write_all(&content));
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        (&mut output)
            .take((MAX_PAYLOAD + 1) as u64)
            .read_to_end(&mut bytes)?;
        std::io::copy(&mut output, &mut std::io::sink())?;
        Ok::<_, std::io::Error>(bytes)
    });
    let start = Instant::now();
    let mut stopped = false;
    let status = loop {
        if let Some(s) = child
            .try_wait()
            .map_err(|_| "The movie worker closed unexpectedly.")?
        {
            break s;
        }
        if stop.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(86400) {
            stopped = true;
            job.terminate();
            let _ = child.kill();
            break child
                .wait()
                .map_err(|_| "Could not stop the local encoder.")?;
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    job.terminate();
    let input = writer.join();
    let output = reader.join();
    if stopped {
        return Err(if stop.load(Ordering::Acquire) {
            CANCELLED
        } else {
            "The local export exceeded 24 hours."
        }
        .into());
    }
    if !status.success() || !matches!(input, Ok(Ok(()))) {
        return Err("Studio could not finish the local render.".into());
    }
    let bytes = output
        .map_err(|_| "Could not read the local render.")?
        .map_err(|e| e.to_string())?;
    let result = parse(&bytes)?;
    for source in sources {
        source.verify()?;
    }
    Ok(result)
}

fn job_file(dir: &Path, name: &str) -> StudioResult<PathBuf> {
    let item = Path::new(name);
    if item.components().count() != 1
        || item.file_name().and_then(|s| s.to_str()) != Some(name)
        || ![MEDIA, PROJECTS]
            .iter()
            .any(|set| listed(&suffix(item), set))
    {
        return Err("Choose a completed Studio export.".into());
    }
    own_folder(dir)?;
    let file = dir.join(item);
    let canonical = file.canonicalize().map_err(|_| "This export has moved.")?;
    if canonical.parent()
        != Some(
            dir.canonicalize()
                .map_err(|_| "Studio could not locate the export.")?
                .as_path(),
        )
        || !canonical.is_file()
    {
        return Err("Choose a completed file in the export folder.".into());
    }
    Ok(file)
}

fn clear_generated_files(folder: &Path) {
    // Only transient files of the single job. Never remove imported or exported media.
    let Ok(files) = own_folder(folder).and_then(|()| fs::read_dir(folder).map_err(|e| e.to_string())) else {
        return;
    };
    for file in files.flatten().take(24000) {
        let name = file.file_name();
        let Some(n) = name.to_str() else { continue };
        if matches!(
            n,
            "progress.json" | "parts.txt" | "edit.graph" | "encoder.log" | "packing.tmp"
        ) || n.starts_with("part-") && n.ends_with(".nut")
            || n.starts_with("build.tmp.")
            || n.starts_with("text-") && n.ends_with(".txt")
            || n.starts_with("grade-") && n.ends_with(".cube")
        {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn complete(window: &tauri::Window, job: &mut Job, result: StudioResult<Value>) {
    let outcome = result.and_then(|mut value| {
        if let Some(name) = value["name"].as_str() {
            let path = job_file(&job.folder, name)?;
            let text = display_path(&path)?;
            if listed(&suffix(&path), MEDIA) {
                window
                    .asset_protocol_scope()
                    .allow_file(&text)
                    .map_err(|e| e.to_string())?;
            }
            value["path"] = json!(text);
        }
        Ok(value)
    });
    match outcome {
        Ok(value) => {
            if !matches!(job.action.as_str(), "preview" | "restore") {
                exports::keep(&job.folder, &mut job.made, &value);
            }
            job.status = "done";
            job.info["result"] = value;
            job.info["progress"] = json!(1.0);
        }
        Err(e) => {
            job.status = if e == CANCELLED { "cancelled" } else { "error" };
            job.info["error"] = json!(e);
        }
    }
}

fn execute_queue(window: tauri::Window, root: PathBuf) {
    loop {
        let (id, folder, request, stop, sources) = {
            let Ok(mut jobs) = JOBS.lock() else { return };
            if jobs.iter().any(|j| j.status == "running") {
                return;
            }
            let Some(next) = jobs.iter_mut().find(|j| j.status == "queued") else {
                return;
            };
            next.status = "running";
            (
                next.id.clone(),
                next.folder.clone(),
                next.payload.take().unwrap_or_default(),
                next.stop.clone(),
                std::mem::take(&mut next.sources),
            )
        };
        let result = run_job(&root, &folder, request, stop, &sources, false);
        clear_generated_files(&folder);
        let Ok(mut jobs) = JOBS.lock() else { return };
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            complete(&window, job, result);
        }
    }
}

fn enqueue(window: &tauri::Window, root: &Path, action: &str, mut args: Value) -> StudioResult<Value> {
    let sources = sources(&args, action == "restore")?;
    // Only for Studio's own list. The encoder never sees it.
    let about = args.as_object_mut().and_then(|a| a.remove("about")).unwrap_or_default();
    let mut made = exports::Made::new(exports::Origin::here(window)?, action, &args, &about);
    let (id, folder) = fresh(root)?;
    made.id = id.clone();
    let title = args["movie"]["title"]
        .as_str()
        .unwrap_or("Movie")
        .chars()
        .take(100)
        .collect::<String>();
    let info = json!({"title":title,"profile":args["profile"],"progress":0});
    let payload = json!({"action":action,"args":args});
    let mut jobs = JOBS.lock().map_err(|_| "Render queue unavailable.")?;
    if jobs
        .iter()
        .filter(|j| IN_PROGRESS.contains(&j.status))
        .count()
        >= MAX_QUEUED
    {
        let _ = fs::remove_dir(&folder);
        return Err("The local render queue is full. Finish a job before adding another.".into());
    }
    while jobs.len() >= 96 {
        let Some(index) = jobs.iter().position(|j| !IN_PROGRESS.contains(&j.status)) else {
            break;
        };
        jobs.remove(index);
    }
    let start = !jobs.iter().any(|j| IN_PROGRESS.contains(&j.status));
    jobs.push_back(Job {
        id: id.clone(),
        folder,
        action: action.into(),
        status: "queued",
        payload: Some(payload),
        sources,
        stop: Arc::new(AtomicBool::new(false)),
        info,
        made,
    });
    if start {
        let window = window.clone();
        let root = root.to_owned();
        if std::thread::Builder::new()
            .name("studio-movie".into())
            .spawn(move || execute_queue(window, root))
            .is_err()
        {
            jobs.pop_back();
            return Err("Studio could not start the local encoder.".into());
        }
    }
    Ok(json!({"id":id}))
}

fn queue_action(action: &str, args: &Value) -> StudioResult<Value> {
    let mut jobs = JOBS.lock().map_err(|_| "Render queue unavailable.")?;
    let Some(id) = args["id"].as_str() else {
        return Err("Select a render job.".into());
    };
    let pos = jobs
        .iter()
        .position(|j| j.id == id)
        .ok_or("This job is no longer in the queue.")?;
    let job = &mut jobs[pos];
    if action == "cancel" {
        if job.status == "queued" {
            job.payload.take();
            job.sources.clear();
            job.status = "cancelled";
            job.info["error"] = json!(CANCELLED);
            let _ = fs::remove_dir(&job.folder);
        } else if job.status == "running" {
            job.stop.store(true, Ordering::Release);
        }
    }
    if action == "release" {
        if job.action != "preview" || IN_PROGRESS.contains(&job.status) {
            return Err("Finish this preview first.".into());
        }
        if let Some(name) = job.info["result"]["name"].as_str() {
            if let Ok(file) = job_file(&job.folder, name) {
                let _ = fs::remove_file(file);
            }
        }
        let _ = fs::remove_dir(&job.folder);
        jobs.remove(pos);
        return Ok(json!({"released":true}));
    }
    Ok(job.state())
}

fn output_for_save(root: &Path, args: &Value) -> StudioResult<PathBuf> {
    let jobs = JOBS.lock().map_err(|_| "Render queue unavailable.")?;
    let Some(job) = jobs
        .iter()
        .find(|j| Some(j.id.as_str()) == args["id"].as_str())
    else {
        drop(jobs);
        return Ok(exports::past(root, args["id"].as_str().unwrap_or(""))?.0);
    };
    if job.status != "done" || job.action == "preview" {
        return Err("Finish an export before saving a copy.".into());
    }
    job_file(
        &job.folder,
        job.info["result"]["name"]
            .as_str()
            .ok_or("No output file in this job.")?,
    )
}

fn export_copy(source: &Path, dest: &Path) -> StudioResult<()> {
    if !dest.to_str().is_some_and(normal) || suffix(source) != suffix(dest) {
        return Err("Keep the original file type and choose a local destination.".into());
    }
    let mut input = File::open(source).map_err(|_| "This export has moved.")?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|_| "Choose a new name in a writable folder. Existing files are preserved.")?;
    let copied = std::io::copy(&mut input, &mut out).and_then(|len| {
        if len == 0 || len != input.metadata()?.len() {
            return Err(std::io::Error::other("Export changed while saving."));
        }
        out.sync_all()
    });
    if let Err(e) = copied {
        drop(out);
        let _ = fs::remove_file(dest);
        return Err(e.to_string());
    }
    Ok(())
}

#[cfg(windows)]
mod picker {
    use super::*;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT,
        OFN_DONTADDTORECENT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    fn mask(set: &str) -> String {
        set.split_ascii_whitespace()
            .map(|x| format!("*.{x}"))
            .collect::<Vec<_>>()
            .join(";")
    }
    pub(super) fn dialog(owner: usize, save: Option<&Path>) -> StudioResult<Vec<PathBuf>> {
        let ext = save.map(suffix);
        let caption = if save.is_some() {
            "Save a new copy"
        } else {
            "Add media or open an edit"
        };
        let filters = if let Some(ref ext) = ext {
            format!("{} file\0*.{ext}\0\0", ext.to_uppercase())
        } else {
            let media = mask(MEDIA);
            let projects = mask(PROJECTS);
            format!("Video, sound, pictures and edits\0{media};{projects}\0Media\0{media}\0Projects and subtitles\0{projects}\0\0")
        };
        let filter: Vec<u16> = filters.encode_utf16().collect();
        let title: Vec<u16> = format!("{caption}\0").encode_utf16().collect();
        let default_ext: Vec<u16> = format!("{}\0", ext.as_deref().unwrap_or(""))
            .encode_utf16()
            .collect();
        let mut buffer = vec![0u16; 65536];
        if let Some(file) = save.and_then(Path::file_name).and_then(|x| x.to_str()) {
            for (slot, ch) in buffer.iter_mut().take(32766).zip(file.encode_utf16()) {
                *slot = ch;
            }
        }
        let mut dlg = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner as _,
            lpstrTitle: title.as_ptr(),
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: buffer.as_mut_ptr(),
            nMaxFile: buffer.len() as u32,
            lpstrDefExt: default_ext.as_ptr(),
            Flags: OFN_DONTADDTORECENT
                | OFN_EXPLORER
                | OFN_HIDEREADONLY
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | if save.is_none() {
                    OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST
                } else {
                    0
                },
            ..Default::default()
        };
        // SAFETY: all dialog pointers refer to live UTF-16 buffers. The synchronous
        // API writes at most nMaxFile code units to the mutable buffer.
        let success = unsafe {
            if save.is_some() {
                GetSaveFileNameW(&mut dlg)
            } else {
                GetOpenFileNameW(&mut dlg)
            }
        };
        if success == 0 {
            // SAFETY: retrieve the extended error on the dialog thread immediately.
            return match unsafe { CommDlgExtendedError() } {
                0 => Ok(vec![]),
                code => Err(format!("Windows could not open the picker ({code}).")),
            };
        }
        let paths: Result<Vec<_>, _> = buffer
            .split(|v| *v == 0)
            .take_while(|part| !part.is_empty())
            .map(|p| String::from_utf16(p).map(PathBuf::from))
            .collect();
        let paths = paths.map_err(|_| "Choose a name that can be displayed.")?;
        if paths.len() <= 1 {
            return Ok(paths);
        }
        if paths.len() > 257 {
            return Err("Choose up to 256 files per selection.".into());
        }
        Ok(paths[1..].iter().map(|name| paths[0].join(name)).collect())
    }
}

fn request(
    window: tauri::Window,
    action: String,
    mut args: Value,
    owner: usize,
) -> StudioResult<Value> {
    let root = application_root()?;
    match action.as_str() {
        "watch" if args["id"].is_null() => {
            let list = exports::list(&root, &exports::Origin::here(&window)?)?;
            // An export from an earlier run can be played again, if its file is still there.
            let scope = window.asset_protocol_scope();
            let there = list["jobs"].as_array().into_iter().flatten().filter(|j| !j["made"]["file"].is_null());
            for path in there.filter_map(|j| j["result"]["path"].as_str()) {
                if !scope.is_allowed(path) {
                    scope.allow_file(path).map_err(|e| e.to_string())?;
                }
            }
            Ok(list)
        }
        "watch" | "cancel" | "release" => queue_action(&action, &args),
        "choose" => {
            #[cfg(windows)]
            {
                let files = picker::dialog(owner, None)?;
                let mut paths = vec![];
                let scope = window.asset_protocol_scope();
                for raw in files {
                    let (name, _) =
                        check_path(&display_path(&raw)?, listed(&suffix(&raw), PROJECTS))?;
                    scope.allow_file(&name).map_err(|e| e.to_string())?;
                    paths.push(name);
                }
                Ok(json!({"paths":paths}))
            }
            #[cfg(not(windows))]
            {
                let _ = owner;
                Err("Drop local files on the editing workspace.".into())
            }
        }
        "save" => {
            let file = output_for_save(&root, &args)?;
            #[cfg(windows)]
            let target = picker::dialog(owner, Some(&file))?.into_iter().next();
            #[cfg(not(windows))]
            let target = Some(
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .ok_or("Choose a local destination.")?
                    .join("Downloads")
                    .join(file.file_name().ok_or("No file name.")?),
            );
            if let Some(target) = target {
                export_copy(&file, &target)?;
                Ok(json!({"saved":true,"path":display_path(&target)?}))
            } else {
                Ok(json!({"saved":false}))
            }
        }
        "link" => open_entries(&window, &root, &args),
        "formats" | "wave" | "strip" | "inspect" | "read" => {
            match action.as_str() {
                "inspect" => authorize(&window, &root, &mut args, 32)?,
                "wave" | "strip" => {
                    let path = approved(&window, &root, &args["entry"], false)?;
                    args["entry"]["path"] = json!(path);
                }
                "read" => {
                    let path = approved(&window, &root, &args, true)?;
                    args = json!({"path":path});
                }
                _ => args = json!({}),
            }
            let request = json!({"action":action,"args":args});
            if request.to_string().len() > MAX_PAYLOAD {
                return Err("Media request too large.".into());
            }
            inspect(&root, &request)
        }
        "render" | "preview" | "write" | "archive" | "restore" => {
            if action == "restore" {
                let path = approved(&window, &root, &args, true)?;
                args = json!({"path":path});
            } else {
                authorize(&window, &root, &mut args, 4096)?;
                let movie = args["movie"]
                    .as_object_mut()
                    .ok_or("Start an edit before rendering.")?;
                if let Some(assets) = movie.get_mut("assets").and_then(|a| a.as_array_mut()) {
                    for asset in assets.iter_mut().filter_map(|a| a.as_object_mut()) {
                        for key in ["grant", "thumb", "peaks", "path"] {
                            asset.remove(key);
                        }
                    }
                }
            }
            if args.to_string().len() > MAX_PAYLOAD - 512 {
                return Err("Split the edit into smaller sequences.".into());
            }
            enqueue(&window, &root, &action, args)
        }
        _ => Err("Unknown movie command.".into()),
    }
}

#[tauri::command]
pub async fn studio_movie(
    window: tauri::Window,
    action: String,
    args: Option<Value>,
) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Open the editing workspace in Studio.".into());
    }
    #[cfg(windows)]
    let owner = if action == "choose" || action == "save" {
        window.hwnd().map_err(|e| e.to_string())?.0 as usize
    } else {
        0
    };
    #[cfg(not(windows))]
    let owner = 0;
    let lease = if matches!(
        action.as_str(),
        "save" | "render" | "preview" | "write" | "archive" | "restore" | "choose" | "read"
    ) {
        Some(claim_write()?)
    } else {
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        request(window, action, args.unwrap_or_else(|| json!({})), owner)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(all(test, windows))]
#[path = "movie_link_tests.rs"]
mod link_tests;
#[cfg(all(test, windows))]
#[path = "movie_held_tests.rs"]
mod held_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_cannot_race_job_submission_or_save_copy() {
        let first = claim_write().unwrap();
        let second = claim_write().unwrap();
        assert!(begin_close().is_err());
        drop(first);
        assert!(begin_close().is_err());
        drop(second);
        let close = begin_close().unwrap();
        assert!(claim_write().is_err());
        assert!(begin_close().is_err());
        drop(close);
        assert!(claim_write().is_ok());
    }

    #[test]
    fn same_size_and_same_time_replacement_is_still_a_different_input() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scene.mp4");
        fs::write(&path, b"first").unwrap();
        let path = PathBuf::from(display_path(&path.canonicalize().unwrap()).unwrap());
        let stamp = InputStamp::read(&path).unwrap();
        stamp.verify().unwrap();
        fs::rename(&path, dir.path().join("original.mp4")).unwrap();
        fs::write(&path, b"other").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp.modified)
            .unwrap();
        let replacement = InputStamp::read(&path).unwrap();
        assert_eq!(stamp.size, replacement.size);
        assert_eq!(stamp.modified, replacement.modified);
        assert_ne!(stamp.identity, replacement.identity);
        assert!(stamp.verify().is_err());
        assert_eq!(fs::read(dir.path().join("original.mp4")).unwrap(), b"first");
        assert_eq!(fs::read(path).unwrap(), b"other");
    }
    #[test]
    fn queued_jobs_require_the_same_original_and_media_stamp() {
        let temp = tempfile::tempdir().unwrap();
        let media = temp.path().join("camera.mp4");
        fs::write(&media, b"first").unwrap();
        let name = display_path(&media.canonicalize().unwrap()).unwrap();
        let stamp = InputStamp::read(Path::new(&name)).unwrap();
        let modified = stamp
            .modified
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string();
        let args = json!({
            "entries":[{"id":"camera","path":name}],
            "movie":{"assets":[{"id":"camera","size":5,"modified":modified}]}
        });
        let queued = sources(&args, false).unwrap();
        assert_eq!(queued, vec![stamp]);
        let mut drift = args.clone();
        drift["movie"]["assets"][0]["modified"] = json!("123");
        assert!(sources(&drift, false).is_err());
        let mut wrong = args.clone();
        wrong["entries"][0]["id"] = json!("other");
        assert!(sources(&wrong, false).is_err());
        fs::write(&media, b"other footage").unwrap();
        assert!(queued[0].verify().is_err());
        assert!(sources(&args, false).is_err());
        assert_eq!(fs::read(&media).unwrap(), b"other footage");
    }

    #[test]
    fn original_files_and_local_render_names_are_protected() {
        let temp = tempfile::tempdir().unwrap();
        let (_, dir) = fresh(temp.path()).unwrap();
        let master = dir.join("Film.mp4");
        fs::write(&master, b"master").unwrap();
        let selected = display_path(&master).unwrap();
        assert!(check_path(&selected, false).is_ok());
        assert!(job_file(&dir, "Film.mp4").is_ok());
        assert!(job_file(&dir, "../Film.mp4").is_err());
        assert!(job_file(&dir, "encoder.log").is_err());
        assert!(check_path("https://example.com/movie.mp4", false).is_err());
        assert!(check_path("//share/raw/title.mp4", false).is_err());
        assert!(check_path("invalid", false).is_err());
        let copy = temp.path().join("Copy.mp4");
        export_copy(&master, &copy).unwrap();
        assert!(export_copy(&master, &copy).is_err());
        assert!(export_copy(&master, &copy.with_extension("mov")).is_err());
        assert_eq!(fs::read(&master).unwrap(), b"master");
        assert_eq!(fs::read(&copy).unwrap(), b"master");
        assert!(generated(
            &artifact_dir(temp.path()),
            &master.canonicalize().unwrap()
        ));
    }
}
