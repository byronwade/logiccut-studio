//! The project is a local composition plus editing decisions. It references
//! original media in place. Destinations, provider tickets, device writer keys,
//! chat history and active output state are not project fields.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;
#[path = "window_edits.rs"]
mod window_edits;

const LIMIT: usize = 48 * 1024 * 1024;
const FORMAT: &str = "logiccut-production/1";
/// The projects a copy comes from, the nearest first, and when it was made. A copy has the
/// same recordings, so what the person corrected in their words belongs to it too.
pub(crate) type Copied = Vec<(String, String)>;
/// A project file can come from anywhere. Only what looks right is used.
fn copied(saved: &Value) -> Copied {
    let one = |x: &Value| Some((ident(&x[0]).ok()?, x[1].as_str().filter(|t| t.len() <= 40)?.to_owned()));
    saved.as_array().into_iter().flatten().filter_map(one).take(20).collect()
}
fn copy_of(id: String, mut earlier: Copied) -> Copied {
    earlier.insert(0, (id, Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
    earlier.truncate(20);
    earlier
}
fn ident(value: &Value) -> StudioResult<String> {
    value
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .map(|id| id.to_string())
        .ok_or("Choose a project in this library.".into())
}
fn secure_child(base: &Path, child: &str) -> StudioResult<PathBuf> {
    let p = base.join(child);
    if fs::symlink_metadata(&p).is_ok_and(|m| m.is_symlink()) {
        return Err("Use an ordinary folder in this project library.".into());
    }
    if p.exists()
        && !p
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(base.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("Project location is outside this library.".into());
    }
    Ok(p)
}
fn library(root: &Path) -> StudioResult<PathBuf> {
    let base = artifact_dir(root);
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let p = secure_child(&base, "productions")?;
    fs::create_dir_all(&p).map_err(|e| e.to_string())?;
    Ok(p)
}
fn read_project(p: &Path) -> StudioResult<Value> {
    let f = File::open(p).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "This project is no longer here."
        } else {
            "Another program is using this project file, or Windows denied access. The file is still there."
        }
    })?;
    let mut enc = String::new();
    f.take((LIMIT * 2 + 1) as u64)
        .read_to_string(&mut enc)
        .map_err(|_| "Studio could not read the saved project.")?;
    if enc.len() > LIMIT * 2 {
        return Err("This project exceeds the local size limit.".into());
    }
    let plain = crate::phase6::unprotect(&enc)
        .map_err(|_| "Open this project in the Windows account that saved it.")?;
    let project: Value = serde_json::from_str(&plain).map_err(|_| "Invalid saved production.")?;
    if project["format"] != FORMAT
        || !project["sceneCollection"]["sources"].is_array()
        || !project["edit"].is_object()
    {
        return Err("Unsupported project format.".into());
    }
    Ok(project)
}
pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> StudioResult<()> {
    replace(path, bytes).map_err(|e| format!("Studio could not save the project. {e}"))
}
/// Write the whole file or leave the old one. The caller can see why it failed.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut file = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    result.and_then(|_| fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}
fn index(dir: &Path, versions: bool) -> StudioResult<Value> {
    let mut rows = Vec::new();
    let mut unreadable = 0usize;
    for entry in fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok())
        .take(4096)
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if versions {
            if !name.ends_with(".lcs") || name == "working.lcs" {
                continue;
            }
        } else if Uuid::parse_str(&name).is_err() {
            continue;
        }
        let Ok(p) = secure_child(dir, &name) else {
            continue;
        };
        let source = if versions {
            p
        } else {
            match secure_child(&p, "working.lcs") {
                Ok(v) => v,
                Err(_) => continue,
            }
        };
        if !source.is_file() {
            continue;
        }
        match read_project(&source) {
            Ok(v) => rows.push(v["summary"].clone()),
            Err(_) => unreadable += 1,
        }
    }
    rows.sort_by(|a, b| b["updated"].as_str().cmp(&a["updated"].as_str()));
    Ok(json!({"projects":rows,"unreadable":unreadable}))
}
/// Prepare the encrypted document, with a new revision, for any location.
fn package(id: &str, args: &Value, graph: Value) -> StudioResult<(Value, String)> {
    let name = title(args)?;
    if !args["edit"].is_object() {
        return Err("Invalid project data.".into());
    }
    let rev = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let summary = json!({"id":id,"title":name,"revision":rev,"updated":now,"scenes":graph["collection"]["scene_order"].as_array().map_or(0,Vec::len),"native":graph["native"]});
    let payload = json!({"format":FORMAT,"summary":summary,"sceneCollection":graph["collection"],"edit":args["edit"],"copied":args["copied"]});
    let text = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    if text.len() > LIMIT {
        return Err(
            "This production is larger than 48 MB. Split it into smaller sequences.".into(),
        );
    }
    let encrypted =
        crate::phase6::protect(&text).map_err(|_| "The Windows project vault is unavailable.")?;
    Ok((summary, encrypted))
}
fn title(args: &Value) -> StudioResult<&str> {
    args["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 120 && !s.chars().any(char::is_control))
        .ok_or("Give the project a name up to 120 characters.".into())
}
fn write_project(base: &Path, args: Value, graph: Value) -> StudioResult<Value> {
    if !args["id"].is_null() {
        let id = ident(&args["id"])?;
        return write_files(base, &id, args, graph);
    }
    let id = Uuid::new_v4().to_string();
    let result = write_files(base, &id, args, graph);
    if result.is_err() {
        // Every retry takes a new ID. Leave no empty project behind. This
        // only removes the lock file, so a folder with anything else stays.
        let dir = base.join(&id);
        let _ = fs::remove_file(dir.join("writer.lock"));
        let _ = fs::remove_dir(dir);
    }
    result
}
fn write_files(base: &Path, id: &str, args: Value, graph: Value) -> StudioResult<Value> {
    title(&args)?;
    if !args["edit"].is_object() {
        return Err("Invalid project data.".into());
    }
    let dir = secure_child(base, id)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(secure_child(&dir, "writer.lock")?)
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "A second Studio window is saving this project. Try again.")?;
    let current = secure_child(&dir, "working.lcs")?;
    if current
        .try_exists()
        .map_err(|_| "Cannot inspect this project. Check its permissions before saving.")?
    {
        let existing = read_project(&current)?;
        if existing["summary"]["revision"] != args["revision"] {
            return Err(
                "A newer version is open elsewhere. Save a copy to preserve both changes.".into(),
            );
        }
    } else if !args["revision"].is_null() {
        return Err("This project has moved. Save a copy.".into());
    }
    let (summary, encrypted) = package(id, &args, graph)?;
    let mut version = None;
    if args["checkpoint"] == true {
        let rev = summary["revision"].as_str().ok_or("Invalid project data.")?;
        let file = secure_child(&dir, &format!("{rev}.lcs"))?;
        atomic(&file, encrypted.as_bytes())?;
        version = Some(file);
    }
    if let Err(e) = atomic(&current, encrypted.as_bytes()) {
        // The save failed, so its version was never made.
        if let Some(file) = version {
            let _ = fs::remove_file(file);
        }
        return Err(e);
    }
    Ok(summary)
}
// One main window owns the editor. A collection can change before the
// WebView has installed its matching edit, so file writes are interlocked
// separately from the per-file revision check.
#[derive(Default)]
pub(crate) struct ProjectSession {
    document: Option<String>,
    open: Option<String>,
    blocked: bool,
    windows: window_edits::WindowWrites,
    copied: Copied,
}
impl ProjectSession {
    fn freeze(&mut self) {
        self.blocked = true;
        self.open = None;
    }
    fn pending(&mut self, id: Option<String>) -> String {
        self.document = id;
        self.blocked = true;
        let ticket = Uuid::new_v4().to_string();
        self.open = Some(ticket.clone());
        self.windows = Default::default();
        ticket
    }
    fn activate(&mut self, args: &Value) -> StudioResult<()> {
        if !self.blocked
            || self.open.is_none()
            || self.open.as_deref() != args["open"].as_str()
            || self.document.as_deref() != args["id"].as_str()
        {
            return Err("The selected project changed. Reopen it before saving.".into());
        }
        self.blocked = false;
        Ok(())
    }
    /// The project on screen is the one this request was made in.
    fn current(&self, args: &Value) -> StudioResult<()> {
        if self.blocked || self.open.as_deref() != args["open"].as_str() {
            return Err("Saving is paused. Open a project to resume.".into());
        }
        Ok(())
    }
    /// The saved project on screen, for work that finishes later.
    pub(crate) fn saved(&self, args: &Value) -> StudioResult<String> {
        self.check(args)?;
        self.document.clone().ok_or("Save this project first.".into())
    }
    /// The project on screen, and the ticket of this visit to it.
    pub(crate) fn here(&self) -> (Option<String>, Option<String>) {
        (self.document.clone(), self.open.clone())
    }
    pub(crate) fn copied(&self) -> Copied {
        self.copied.clone()
    }
    /// The same for a project that is made from the one on screen.
    fn copy(&self) -> Copied {
        match &self.document {
            Some(id) => copy_of(id.clone(), self.copied()),
            None => self.copied(),
        }
    }
    fn check(&self, args: &Value) -> StudioResult<()> {
        self.current(args)?;
        if !(args["id"].is_null() && args["copy"] == true)
            && self.document.as_deref() != args["id"].as_str()
        {
            return Err(
                "This edit belongs to a different project. Reopen it before saving.".into(),
            );
        }
        Ok(())
    }
}

fn start_monitor(inner: &mut Inner) -> StudioResult<()> {
    if inner.runtime.obs_mode == "native" && inner.preview_server.is_none() {
        inner.start_live_preview()?;
    }
    Ok(())
}

fn restore(
    inner: &mut Inner,
    collection: Value,
    restart: fn(&mut Inner) -> StudioResult<()>,
) -> StudioResult<bool> {
    let c = &inner.server.controller;
    let status = c.feature_status();
    if c.recording_status().is_some_and(|r| r.active || r.finalize_pending)
        || status["stream"]["active"] == true
        || status["replay_buffer"]["active"] == true
        || status["virtual_cam"]["active"] == true
    {
        return Err("Stop active outputs before opening another project.".into());
    }
    let previous = c.export_scene_collection();
    let mut dry = ObsController::new(MockBackend::default());
    dry.import_scene_collection(collection.clone())
        .map_err(|e| format!("The saved composition needs attention. {e}"))?;
    // Views may retain scene pointers while their MJPEG consumers are open.
    inner.camera_wall.take();
    inner.design_view.take();
    inner.board_view.take();
    inner.scene_preview.take();
    inner.retired.take();
    inner.preview_server.take();
    let imported = inner.server.controller.import_scene_collection(collection);
    if imported.is_err() {
        inner.server.controller.import_scene_collection(previous)
            .map_err(|_|"The project and previous scene could not be loaded. Reopen Studio to recover the saved copy.")?;
    }
    let program = inner.server.controller.list_transitions()["program"]
        .as_str()
        .map(str::to_owned);
    inner.active = inner
        .server
        .controller
        .list_scenes()
        .iter()
        .position(|s| Some(&s.name) == program.as_ref())
        .unwrap_or(0);
    inner.active_camera = json!({});
    // Program is already committed. A failed monitor must never make the
    // caller think that the previous collection is still on the owner thread.
    let preview_ready = restart(inner).is_ok();
    imported
        .map(|_| preview_ready)
        .map_err(|e| format!("Could not open that composition. The previous one was restored. {e}"))
}
impl Phase6 {
    fn project_graph(&self) -> StudioResult<Value> {
        self.studio.execute(|i| {
            let mut collection = i.server.controller.export_scene_collection();
            crate::camera_hold::unhold(&mut collection);
            Ok(json!({"native":i.runtime.obs_mode=="native","collection":collection}))
        })
    }
    /// Write a complete copy to a place the person chose, without touching the
    /// library. It works when the library itself cannot be written.
    pub fn save_project_copy(&self, mut args: Value, destination: &Path) -> StudioResult<()> {
        let session = self
            .project_session
            .lock()
            .map_err(|_| "Reopen Studio before continuing.")?;
        // The copy is a new project, so only the open ticket matters. A save
        // that failed part way can leave the page with an old ID or revision.
        session.current(&args)?;
        args["copied"] = json!(session.copy());
        let graph = self.project_graph()?;
        drop(session);
        let (_, encrypted) = package(&Uuid::new_v4().to_string(), &args, graph)?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(destination)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => {
                    "Choose a new name. That file already exists.".to_owned()
                }
                _ => format!("Studio could not save the copy. {e}"),
            })?;
        let result = file
            .write_all(encrypted.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        if let Err(e) = result {
            let _ = fs::remove_file(destination);
            return Err(format!("Studio could not save the copy. {e}"));
        }
        Ok(())
    }
    /// Add a saved copy to the library as its own project. The file stays as it is.
    pub fn import_project(&self, file: &Path) -> StudioResult<Value> {
        let mut project = read_project(file)?;
        let native = self.studio.execute(|i| Ok(i.runtime.obs_mode == "native"))?;
        if project["summary"]["native"].as_bool() != Some(native) {
            return Err("Open this project in the matching live or test session.".into());
        }
        let args = json!({"title":project["summary"]["title"],"edit":project["edit"].take(),"copied":copied(&project["copied"])});
        let graph = json!({"native":native,"collection":project["sceneCollection"].take()});
        write_project(&library(&self.root)?, args, graph)
    }
    pub fn production_request(&self, action: &str, args: Value) -> StudioResult<Value> {
        self.with_monitor(action, args, start_monitor)
    }
    fn with_monitor(
        &self,
        action: &str,
        mut args: Value,
        restart: fn(&mut Inner) -> StudioResult<()>,
    ) -> StudioResult<Value> {
        let base = library(&self.root)?;
        match action {
            "list" => index(&base, false),
            "history" => index(&secure_child(&base, &ident(&args["id"])?)?, true),
            "activate" => {
                let mut session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                session.activate(&args)?;
                Ok(json!(true))
            }
            "hold_windows" | "resume_windows" => {
                let mut session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                session.hold_windows(&args, action == "hold_windows")
            }
            "review_scene" | "remove_scene" | "restore_scene" | "removed_scenes" => {
                let session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                session.check(&args)?;
                let op=action.to_owned();
                self.studio.execute(move |i|i.scene_history_request(&op,args))
            }
            "retry_preview" => {
                let session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                session.check(&args)?;
                self.studio.execute(restart)?;
                Ok(json!(true))
            }
            "save" => {
                let mut session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                session.check(&args)?;
                let copied = if args["id"].is_null() { session.copy() } else { session.copied() };
                args["copied"] = json!(copied);
                let graph = self.project_graph()?;
                let open = session.open.clone();
                let pending = std::mem::take(&mut session.windows.pending);
                // Edits wait for this lock. Encrypt and write without it so a
                // live change is never held up by the disk.
                drop(session);
                let result = write_project(&base, args, graph);
                let mut session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                if session.open == open {
                    match &result {
                        Ok(summary) => {
                            session.document = summary["id"].as_str().map(str::to_owned);
                            session.copied = copied;
                        }
                        Err(_) => session.windows.pending |= pending,
                    }
                }
                result
            }
            "new" | "open" => {
                let mut session = self
                    .project_session
                    .lock()
                    .map_err(|_| "Reopen Studio before continuing.")?;
                if session.windows.pending && !session.blocked {
                    return Err("Another window made an edit. Save it before opening a project.".into());
                }
                session.freeze();
                let _guard = self.output_lock.lock().map_err(|_| "Studio is busy.")?;
                let mut payload = if action == "new" {
                    let mut c = ObsController::new(MockBackend::default());
                    let scene = c.create_scene("Scene 1").map_err(|e| e.to_string())?;
                    c.select_scene(&scene.id).map_err(|e| e.to_string())?;
                    json!({"sceneCollection":c.export_scene_collection(),"edit":{},"summary":null})
                } else {
                    let id = ident(&args["id"])?;
                    let dir = secure_child(&base, &id)?;
                    let file = if args["version"].is_null() {
                        "working.lcs".to_owned()
                    } else {
                        format!("{}.lcs", ident(&args["version"])?)
                    };
                    let data = read_project(&secure_child(&dir, &file)?)?;
                    if data["summary"]["id"] != id {
                        return Err("The saved project ID does not match this folder.".into());
                    }
                    data
                };
                crate::storage::rebase(&artifact_dir(&self.root), &mut payload);
                let mut graph = payload["sceneCollection"].take();
                crate::camera_hold::unhold(&mut graph);
                if args["startup"] == true {
                    let last = self.camera_to_reconnect();
                    let listed = if last.is_null() {
                        Value::Null
                    } else {
                        self.studio.execute(|i| {
                            Ok(i.server
                                .controller
                                .backend_mut()
                                .feature("phase4_list_cameras", &json!({"refresh":false}))
                                .unwrap_or_default()["connected_cameras"]
                                .take())
                        })?
                    };
                    crate::camera_hold::hold(&mut graph, &last, &listed);
                }
                let requires = payload["summary"]["native"].as_bool();
                let preview_ready = self.studio.execute(move |i| {
                    if requires.is_some_and(|native| native != (i.runtime.obs_mode == "native")) {
                        return Err(
                            "Open this project in the matching live or test session.".into()
                        );
                    }
                    restore(i, graph, restart)
                })?;
                let id = payload["summary"]["id"].as_str().map(str::to_owned);
                let copied = copied(&payload["copied"]);
                // A version is saved as a new project, and this is where it comes from.
                let (id, copied) = match id {
                    Some(id) if !args["version"].is_null() => (None, copy_of(id, copied)),
                    id => (id, copied),
                };
                let open = session.pending(id);
                session.copied = copied;
                Ok(
                    json!({"summary":payload["summary"],"edit":payload["edit"],"open":open,"preview_ready":preview_ready}),
                )
            }
            _ => Err("Unknown production request.".into()),
        }
    }
}
#[tauri::command]
pub async fn studio_production(
    window: tauri::Window,
    state: tauri::State<'_, Phase6>,
    action: String,
    args: Option<Value>,
) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Manage projects in the main studio.".into());
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        state.production_request(&action, args.unwrap_or_else(|| json!({})))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    #[test]
    fn board_survives_saving_closing_and_opening() {
        let home = tempfile::tempdir().unwrap();
        let performance = json!({"pads":[{"sound":"signal","name":"Spark","file":"","db":-10.0},null],
            "board":{"v":1,"skipped":["mute-call"],"tiles":[
                {"id":"a","kind":"screen","screen":"start","scene":"Starting soon","key":"Ctrl+Shift+1"},
                {"id":"b","kind":"sound","pad":0,"key":"Ctrl+Shift+2"},
                {"id":"c","kind":"something newer","key":"","x":{"file":"C:\\Sounds\\a.wav","list":[1,2]}}]}});
        let id = {
            let studio = StudioState::mock().unwrap();
            let gateway = Phase6::new(studio.clone(), home.path().into());
            let saved = gateway.production_request("save", json!({"title":"A","edit":{"performance":performance}})).unwrap();
            studio.shutdown().unwrap();
            saved["id"].clone()
        };
        // A new start of the program, with nothing in memory.
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), home.path().into());
        let back = gateway.production_request("open", json!({"id":id})).unwrap();
        assert_eq!(back["edit"]["performance"], performance);
        studio.shutdown().unwrap();
    }
    #[test]
    fn a_failed_monitor_opens_the_correct_document_and_never_crosses_edits() {
        let home = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), home.path().into());
        let request = |action: &str, args: Value| gateway.production_request(action, args);
        let scene = |name: &str| studio.create_scene(name.into()).unwrap();
        scene("A only");
        let a = request("save", json!({"title":"A","edit":{"movie":"A"}})).unwrap();
        let base = library(home.path()).unwrap();
        let read = |s: &Value| {
            read_project(&base.join(s["id"].as_str().unwrap()).join("working.lcs")).unwrap()
        };
        let original = read(&a);
        let empty = request("new", json!({})).unwrap();
        let stale = json!({"title":"A","id":a["id"],"revision":a["revision"],"edit":{"movie":"A"}});
        assert!(request("save", stale.clone()).is_err());
        request("activate", json!({"open":empty["open"]})).unwrap();
        scene("B only");
        let b = request(
            "save",
            json!({"open":empty["open"],"title":"B","edit":{"movie":"B"}}),
        )
        .unwrap();
        let original_b = read(&b);
        let first = request("open", json!({"id":a["id"]})).unwrap();
        request("activate", json!({"open":first["open"],"id":a["id"]})).unwrap();
        let pending = gateway
            .with_monitor("open", json!({"id":b["id"]}), |_| {
                Err("injected restart failure".into())
            })
            .unwrap();
        assert_eq!(pending["preview_ready"], false);
        assert_eq!(pending["edit"]["movie"], "B");
        assert_eq!(pending["summary"]["id"], b["id"]);
        // Simulate a missing UI acknowledgement. Neither file may be written,
        // even with the correct revision, while a previous edit is on screen.
        let mut late = stale.clone();
        late["open"] = first["open"].clone();
        let mut mixed = json!({"title":"B","open":pending["open"],"id":b["id"],"revision":b["revision"],"edit":{"movie":"A"}});
        assert!(request("save", late.clone()).is_err());
        assert!(request("save", mixed.clone()).is_err());
        assert!(request(
            "save",
            json!({"title":"B","copy":true,"open":pending["open"],"edit":{}})
        )
        .is_err());
        assert!(request("activate", json!({"id":a["id"],"open":first["open"]})).is_err());
        assert!(request("activate", json!({"id":a["id"],"open":pending["open"]})).is_err());
        assert_eq!(read(&a), original);
        assert_eq!(read(&b), original_b);
        let activate = json!({"id":b["id"],"open":pending["open"]});
        request("activate", activate.clone()).unwrap();
        assert!(request("activate", activate.clone()).is_err());
        request("retry_preview", activate).unwrap();
        late["open"] = pending["open"].clone();
        assert!(request("save", late).is_err());
        mixed["edit"]["movie"] = json!("B revised");
        request("save", mixed).unwrap();
        assert_eq!(read(&a), original);
        let saved = read(&b);
        assert_eq!(saved["edit"]["movie"], "B revised");
        assert!(saved["sceneCollection"].to_string().contains("B only"));
        assert!(!saved["sceneCollection"].to_string().contains("A only"));
        let back = request("open", json!({"id":a["id"]})).unwrap();
        assert_eq!(back["edit"]["movie"], "A");
        assert!(studio
            .bootstrap()
            .unwrap()
            .scenes
            .iter()
            .any(|s| s.name == "A only"));
        assert!(!studio
            .bootstrap()
            .unwrap()
            .scenes
            .iter()
            .any(|s| s.name == "B only"));
        studio.shutdown().unwrap();
    }
    #[test]
    fn failed_lookup_and_stale_confirmation_block_all_writes_until_a_complete_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), temp.path().into());
        let request = |action: &str, args: Value| gateway.production_request(action, args);
        let a = request("save", json!({"title":"A","edit":{"timeline":1}})).unwrap();
        let file = library(temp.path())
            .unwrap()
            .join(a["id"].as_str().unwrap())
            .join("working.lcs");
        let bytes = fs::read(&file).unwrap();
        let copy = json!({"title":"copy","copy":true,"checkpoint":true,"edit":{}});
        let save = json!({"title":"A","id":a["id"],"revision":a["revision"],"edit":{}});
        assert!(request("open", json!({"id":Uuid::new_v4().to_string()})).is_err());
        assert!(request("save", copy.clone()).is_err());
        assert!(request("save", save.clone()).is_err());
        let pending = request("open", json!({"id":a["id"]})).unwrap();
        let next = request("open", json!({"id":a["id"]})).unwrap();
        assert!(request("activate", json!({"id":a["id"],"open":pending["open"]})).is_err());
        request("activate", json!({"id":a["id"],"open":next["open"]})).unwrap();
        assert!(request("save", save).is_err());
        let mut save_copy = copy;
        save_copy["open"] = next["open"].clone();
        let b = request("save", save_copy).unwrap();
        assert_ne!(a["id"], b["id"]);
        assert_eq!(bytes, fs::read(&file).unwrap());
        studio.shutdown().unwrap();
    }
    #[test]
    fn a_copy_saved_elsewhere_opens_again_when_the_library_cannot_be_written() {
        let home = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let request = |op: &str, args: Value| api.production_request(op, args);
        let open = request("new", json!({})).unwrap();
        request("activate", open.clone()).unwrap();
        let first = request("save", json!({"title":"Show","edit":{"movie":1},"open":open["open"]})).unwrap();
        host.create_scene("Added later".into()).unwrap();
        let current = library(home.path()).unwrap().join(first["id"].as_str().unwrap()).join("working.lcs");
        let mut rights = fs::metadata(&current).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&current, rights.clone()).unwrap();
        let edit = json!({"title":"Show","edit":{"movie":2},"open":open["open"],"id":first["id"],"revision":first["revision"]});
        assert!(request("save", edit.clone()).unwrap_err().contains("could not save"));
        let file = elsewhere.path().join("Show.lcs");
        // Exactly what the page sends, which has no revision.
        let page = json!({"title":"Show","edit":{"movie":2},"open":open["open"],"id":first["id"]});
        api.save_project_copy(page, &file).unwrap();
        let without_id = json!({"title":"Show","edit":{},"open":open["open"]});
        api.save_project_copy(without_id, &elsewhere.path().join("No ID.lcs")).unwrap();
        let bytes = fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("Added later"));
        // A copy never replaces a file, and never comes from another project.
        assert!(api.save_project_copy(edit.clone(), &file).unwrap_err().contains("already exists"));
        assert_eq!(fs::read(&file).unwrap(), bytes);
        let mut stale = edit.clone();
        stale["open"] = json!("old");
        assert!(api.save_project_copy(stale, &elsewhere.path().join("Other.lcs")).is_err());
        assert!(!elsewhere.path().join("Other.lcs").exists());
        assert!(api.save_project_copy(edit, &elsewhere.path().join("missing/Show.lcs")).is_err());
        // The saved project is untouched, and the copy is a separate one.
        assert_eq!(read_project(&current).unwrap()["edit"]["movie"], 1);
        let added = api.import_project(&file).unwrap();
        assert_ne!(added["id"], first["id"]);
        assert_eq!(added["title"], "Show");
        assert_eq!(fs::read(&file).unwrap(), bytes);
        let loaded = request("open", json!({"id":added["id"]})).unwrap();
        assert_eq!(loaded["edit"]["movie"], 2);
        assert!(host.bootstrap().unwrap().scenes.iter().any(|s| s.name == "Added later"));
        fs::write(elsewhere.path().join("Broken.lcs"), b"not a project").unwrap();
        assert!(api.import_project(&elsewhere.path().join("Broken.lcs")).is_err());
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        fs::set_permissions(&current, rights).unwrap();
        host.shutdown().unwrap();
    }

    #[test]
    fn a_copy_remembers_where_it_comes_from_however_it_was_made() {
        let home = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let request = |op: &str, args: Value| api.production_request(op, args).unwrap();
        let read = |id: &Value| read_project(&library(home.path()).unwrap().join(id.as_str().unwrap()).join("working.lcs")).unwrap();
        let from = |id: &Value| read(id)["copied"].as_array().unwrap().iter().map(|x| x[0].clone()).collect::<Vec<_>>();
        let here = || api.project_session.lock().unwrap().copied().into_iter().map(|x| json!(x.0)).collect::<Vec<_>>();
        // What the page says about it does not count.
        let made_up = json!([[Uuid::new_v4().to_string(), "2026-01-01T00:00:00.000Z"]]);
        let a = request("save", json!({"title":"A","edit":{},"checkpoint":true,"copied":made_up}));
        assert!(from(&a["id"]).is_empty() && here().is_empty());
        let b = request("save", json!({"title":"B","edit":{},"copy":true}));
        assert_eq!((from(&b["id"]), here()), (vec![a["id"].clone()], vec![a["id"].clone()]));
        let b = request("save", json!({"title":"B","edit":{},"id":b["id"],"revision":b["revision"]}));
        assert_eq!(from(&b["id"]), [a["id"].clone()], "it stays through later saves");
        let c = request("save", json!({"title":"C","edit":{},"copy":true}));
        assert_eq!(from(&c["id"]), [b["id"].clone(), a["id"].clone()]);
        // A file that is added to the library again.
        let file = home.path().join("C.lcs");
        api.save_project_copy(json!({"title":"C","edit":{},"copied":made_up}), &file).unwrap();
        let d = api.import_project(&file).unwrap();
        assert_eq!(from(&d["id"]), [c["id"].clone(), b["id"].clone(), a["id"].clone()]);
        // An older version, opened as a new project.
        let old = request("open", json!({"id":a["id"],"version":a["revision"]}));
        request("activate", json!({"open":old["open"]}));
        let e = request("save", json!({"title":"E","edit":{},"open":old["open"]}));
        assert_eq!((from(&e["id"]), here()), (vec![a["id"].clone()], vec![a["id"].clone()]));
        // Opened again, and a project that comes from nowhere.
        let back = request("open", json!({"id":c["id"]}));
        request("activate", json!({"open":back["open"],"id":c["id"]}));
        assert_eq!(here(), [b["id"].clone(), a["id"].clone()]);
        let new = request("new", json!({}));
        request("activate", json!({"open":new["open"]}));
        assert!(here().is_empty());
        assert_eq!(copied(&json!([["../x","t"],[a["id"],1],[a["id"],"t".repeat(50)],"x",[a["id"],"t"]])).len(), 1);
        host.shutdown().unwrap();
    }

    #[test]
    fn a_failed_save_leaves_no_folder_version_or_wrong_message() {
        use std::os::windows::fs::OpenOptionsExt;
        let home = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let request = |op: &str, args: Value| api.production_request(op, args);
        let base = library(home.path()).unwrap();
        let open = request("new", json!({})).unwrap();
        request("activate", open.clone()).unwrap();
        // The document is refused after its folder was made.
        let huge = "x".repeat(LIMIT + 1);
        let args = json!({"title":"Show","edit":{"movie":huge},"open":open["open"]});
        for _ in 0..3 {
            assert!(request("save", args.clone()).is_err());
        }
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        let first = request("save", json!({"title":"Show","edit":{},"open":open["open"]})).unwrap();
        let dir = base.join(first["id"].as_str().unwrap());
        let edit = json!({"title":"Show","edit":{},"open":open["open"],"id":first["id"],"revision":first["revision"],"checkpoint":true});
        let versions = || request("history", json!({"id":first["id"]})).unwrap()["projects"].as_array().unwrap().len();
        let hold = |share: u32| OpenOptions::new().read(true).share_mode(share).open(dir.join("working.lcs")).unwrap();
        // Another program can read along, but the file can't be replaced.
        let reader = hold(1);
        assert!(request("save", edit.clone()).unwrap_err().contains("could not save"));
        assert_eq!(versions(), 0);
        drop(reader);
        let exclusive = hold(0);
        let error = request("save", edit.clone()).unwrap_err();
        assert!(error.contains("Another program") && !error.contains("no longer here"), "{error}");
        drop(exclusive);
        request("save", edit).unwrap();
        assert_eq!(versions(), 1);
        assert!(read_project(&base.join("missing.lcs")).unwrap_err().contains("no longer here"));
        host.shutdown().unwrap();
    }

    #[test]
    fn reopening_at_startup_holds_cameras_and_saving_keeps_them_on() {
        let home = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let request = |op: &str, args: Value| api.production_request(op, args);
        let first = request("new", json!({})).unwrap();
        request("activate", first.clone()).unwrap();
        host.execute(|i| {
            let c = &mut i.server.controller;
            let scene = c.list_scenes()[0].id.clone();
            c.add_source(&scene, "Desk", SourceKind::CameraDshow, json!({"video_device_id":"a"})).unwrap();
            c.add_source(&scene, "Phone", SourceKind::DroidCam, json!({"wifi_ip":"127.0.0.1","app_port":4747,"activated":true})).unwrap();
            Ok(())
        }).unwrap();
        let saved = request("save", json!({"title":"Show","edit":{},"open":first["open"]})).unwrap();
        let states = || host.execute(|i| Ok(json!(i.server.controller.list_scenes()[0].items.iter()
            .map(|i| json!([i.source.settings["active"], i.source.settings["activated"], i.source.settings["studio_held"]]))
            .collect::<Vec<_>>()))).unwrap();
        let off = json!([[false,null,true],[null,false,true]]);
        let start = || {
            let opened = request("open", json!({"id":saved["id"],"startup":true})).unwrap();
            request("activate", json!({"open":opened["open"],"id":saved["id"]})).unwrap();
            opened
        };
        let opened = start();
        assert_eq!(states(), off);
        let file = library(home.path()).unwrap().join(saved["id"].as_str().unwrap()).join("working.lcs");
        request("save", json!({"title":"Show","edit":{},"open":opened["open"],"id":saved["id"],"revision":saved["revision"]})).unwrap();
        let stored = read_project(&file).unwrap()["sceneCollection"].to_string();
        assert!(!stored.contains("studio_held") && stored.contains("\"activated\":true"));
        // Remembering a camera isn't permission to turn it on.
        let settings = |on: bool| {
            let mut v = api.request("settings", json!({})).unwrap();
            v["lastCamera"] = json!({"kind":"droidcam_obs","id":"127.0.0.1:4747"});
            v["reconnectCamera"] = json!(on);
            api.request("settings", v).unwrap();
        };
        settings(false);
        start();
        assert_eq!(states(), off);
        settings(true);
        start();
        assert_eq!(states(), json!([[false,null,true],[null,true,null]]));
        // Choosing a project is the person's own action.
        let opened = request("open", json!({"id":saved["id"]})).unwrap();
        request("activate", json!({"open":opened["open"],"id":saved["id"]})).unwrap();
        assert_eq!(states(), json!([[true,null,null],[null,true,null]]));
        host.shutdown().unwrap();
    }

    #[test]
    fn checkpoint_rename_recovery_stale_writer_and_isolation() {
        let temp = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), temp.path().to_owned());
        let request = |action: &str, args: Value| gateway.production_request(action, args);
        studio.create_scene("Rehearsal".into()).unwrap();
        let count = studio.bootstrap().unwrap().scenes.len();
        let saved = request(
            "save",
            json!({"title":"First show","edit":{"test":"No text in the clear"},"checkpoint":true}),
        )
        .unwrap();
        let id = &saved["id"];
        let rev = &saved["revision"];
        let folder = library(temp.path()).unwrap().join(id.as_str().unwrap());
        assert!(!fs::read_to_string(folder.join("working.lcs"))
            .unwrap()
            .contains("No text in the clear"));
        assert!(request("open", json!({"id":"../escape"})).is_err());
        let new = request("new", json!({})).unwrap();
        assert_eq!(studio.bootstrap().unwrap().scenes.len(), 1);
        assert!(request(
            "save",
            json!({"title":"Show 2","id":id,"revision":rev,"edit":{}})
        )
        .is_err());
        request("activate", json!({"open":new["open"]})).unwrap();
        let old = request("open", json!({"id":id})).unwrap();
        request("activate", json!({"id":id,"open":old["open"]})).unwrap();
        let next = json!({"title":"Show 2","id":id,"revision":rev,"open":old["open"],"edit":{}});
        request("save", next.clone()).unwrap();
        assert!(request("save", next).is_err());
        assert_eq!(
            request("history", json!({"id":id})).unwrap()["projects"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let loaded = request("open", json!({"id":id,"version":rev})).unwrap();
        assert_eq!(loaded["edit"]["test"], "No text in the clear");
        assert_eq!(studio.bootstrap().unwrap().scenes.len(), count);
        assert_eq!(
            request("list", json!({})).unwrap()["projects"][0]["title"],
            "Show 2"
        );
        studio.shutdown().unwrap();
    }
}
