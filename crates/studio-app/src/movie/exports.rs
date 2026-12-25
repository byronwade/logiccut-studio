//! What Studio remembers about a finished export: whose it is, where on the
//! timeline it came from and what the file looked like. It is kept in the
//! export's own folder and holds no path.
use super::*;
use serde::{Deserialize, Serialize};

const NAME: &str = "export.json";
const FORMAT: &str = "logiccut.export/1";
/// Stands for the edit that is open before any project was opened or saved.
static START: LazyLock<String> = LazyLock::new(|| format!("start-{}", Uuid::new_v4()));
static SHELF: LazyLock<Mutex<std::collections::HashMap<PathBuf, Vec<Made>>>> = LazyLock::new(Default::default);

/// The project on screen: its saved ID, and the ticket of this visit.
#[derive(Clone, Debug, Default)]
pub(crate) struct Origin {
    pub project: Option<String>,
    pub visit: String,
}
impl Origin {
    pub(crate) fn new((project, visit): (Option<String>, Option<String>)) -> Self {
        Self { project, visit: visit.unwrap_or_else(|| START.clone()) }
    }
    pub(super) fn here(window: &tauri::Window) -> StudioResult<Self> {
        let phase = window.state::<crate::Phase6>();
        let session = phase.project_session.lock().map_err(|_| "Reopen Studio before continuing.")?;
        Ok(Self::new(session.here()))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Made {
    pub format: String,
    pub id: String,
    pub project: Option<String>,
    /// Set while the project has never been saved, so its first save can claim this.
    pub visit: String,
    /// The sequence, and a short stamp of the edit as it was exported.
    pub movie: String,
    pub edit: String,
    pub title: String,
    pub name: String,
    pub action: String,
    pub profile: Value,
    pub created: String,
    pub size: u64,
    pub modified: String,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Seconds on the timeline where the export begins.
    pub start: f64,
    pub silent: bool,
}
impl Made {
    /// `about` is what the page knows and the encoder does not need.
    pub(super) fn new(origin: Origin, action: &str, args: &Value, about: &Value) -> Self {
        let text = |v: &Value| v.as_str().unwrap_or("").chars().take(100).collect::<String>();
        let fps = about["fps"].as_f64().filter(|f| (1. ..=1000.).contains(f)).unwrap_or(0.);
        Self {
            format: FORMAT.into(), project: origin.project, visit: origin.visit,
            movie: text(&about["movie"]), edit: text(&about["edit"]), silent: about["silent"] == true,
            title: args["movie"]["title"].as_str().map_or("Movie".into(), |t| t.chars().take(100).collect()),
            action: action.into(), profile: args["profile"].clone(), fps,
            start: if fps > 0. { args["options"]["start"].as_f64().unwrap_or(0.).max(0.) / fps } else { 0. },
            created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            ..Self::default()
        }
    }
    fn of(&self, origin: &Origin) -> bool {
        self.visit == origin.visit || self.project.is_some() && self.project == origin.project
    }
}

fn stamp(file: &Path) -> Option<(u64, String)> {
    // Never the file behind a link.
    let meta = fs::symlink_metadata(file).ok().filter(|m| m.is_file())?;
    let time = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), time.as_nanos().to_string()))
}
fn write(folder: &Path, made: &Made) {
    if own_folder(folder).is_err() { return; }
    if let Ok(bytes) = serde_json::to_vec(made) {
        // Only the list after a restart depends on this. The export itself is safe.
        let _ = crate::productions::atomic(&folder.join(NAME), &bytes);
    }
}
fn read(folder: &Path) -> Option<Made> {
    if fs::symlink_metadata(folder).ok()?.is_symlink() { return None; }
    let file = folder.join(NAME);
    if fs::metadata(&file).ok()?.len() > 65536 { return None; }
    let made: Made = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let own = Uuid::parse_str(&made.id).is_ok() && folder.file_name().and_then(|n| n.to_str()) == Some(&made.id);
    (own && made.format == FORMAT).then_some(made)
}
fn shelf<T>(root: &Path, work: impl FnOnce(&Path, &mut Vec<Made>) -> T) -> StudioResult<T> {
    let base = storage(root)?;
    let mut all = SHELF.lock().map_err(|_| "Reopen Studio before continuing.")?;
    let list = all.entry(base.clone()).or_insert_with(|| {
        let mut list: Vec<Made> = fs::read_dir(&base).into_iter().flatten().flatten().take(20000)
            .filter_map(|e| read(&e.path())).collect();
        list.sort_by(|a, b| a.created.cmp(&b.created));
        list
    });
    Ok(work(&base, list))
}

/// Remember an export that has just finished.
pub(super) fn keep(folder: &Path, made: &mut Made, result: &Value) {
    let Some(name) = result["name"].as_str() else { return };
    let Some((size, modified)) = stamp(&folder.join(name)) else { return };
    let number = |key: &str| u32::try_from(result[key].as_u64().unwrap_or(0)).unwrap_or(0);
    (made.name, made.size, made.modified) = (name.into(), size, modified);
    (made.width, made.height) = (number("width"), number("height"));
    made.duration = result["duration"].as_f64().unwrap_or(0.);
    write(folder, made);
    if let Ok(mut all) = SHELF.lock() {
        // A list that was not read yet will find the file just written.
        if let Some(list) = folder.parent().and_then(|base| all.get_mut(base)) { list.push(made.clone()); }
    }
}
/// An export from before Studio was last closed.
pub(super) fn past(root: &Path, id: &str) -> StudioResult<(PathBuf, Made)> {
    let found = shelf(root, |base, list| list.iter().find(|m| m.id == id).map(|m| (base.join(&m.id), m.clone())))?;
    let (folder, made) = found.ok_or("Choose a finished export.")?;
    Ok((job_file(&folder, &made.name)?, made))
}
/// One finished export of the project on screen, with what is known about it.
pub(crate) fn find(root: &Path, id: &str, origin: &Origin) -> StudioResult<(PathBuf, Made)> {
    let file = output_for_save(root, &json!({"id":id}))?;
    let now = JOBS.lock().map_err(|_| "Studio could not open the list of exports.")?.iter().find(|j| j.id == id).map(|j| j.made.clone());
    let made = match now { Some(made) => made, None => past(root, id)?.1 };
    if !made.of(origin) {
        return Err("This export belongs to another project. Open that project to use it.".into());
    }
    Ok((file, made))
}

/// The queue as the page shows it, newest first. Work in progress is always
/// listed, so it can be stopped. Anything finished belongs to one project.
/// `problem` says why exports from before cannot be listed.
pub(super) fn list(root: &Path, origin: &Origin) -> StudioResult<Value> {
    let mut rows = Vec::new();
    let mut known = HashSet::new();
    let row = |mut state: Value, made: &Made, folder: &Path| {
        let file = own_folder(folder).ok().and_then(|()| stamp(&folder.join(&made.name)));
        state["made"] = json!({"movie":made.movie,"edit":made.edit,"start":made.start,"silent":made.silent,"width":made.width,
            "height":made.height,"duration":made.duration,"created":made.created,"size":made.size,"modified":made.modified,
            "file":file.map(|(size, modified)| json!({"size":size,"modified":modified}))});
        state
    };
    {
        let mut jobs = JOBS.lock().map_err(|_| "Studio could not open the list of exports.")?;
        for job in jobs.iter_mut().rev().filter(|j| j.action != "preview") {
            known.insert(job.id.clone());
            adopt(&job.folder, &mut job.made, origin);
            let own = job.made.of(origin);
            // Opening a portable movie is shown while it runs, as before.
            if job.action == "restore" || !own && !IN_PROGRESS.contains(&job.status) { continue; }
            let mut state = row(job.state(), &job.made, &job.folder);
            state["elsewhere"] = json!(!own);
            rows.push(state);
        }
    }
    let problem = shelf(root, |base, list| {
        for made in list.iter_mut().rev() {
            if known.contains(&made.id) { continue; }
            let folder = base.join(&made.id);
            adopt(&folder, made, origin);
            if rows.len() >= 60 { break; }
            if !made.of(origin) { continue; }
            let Ok(path) = job_file(&folder, &made.name).and_then(|f| display_path(&f)) else { continue };
            rows.push(row(json!({"id":made.id,"action":made.action,"status":"done","progress":1.0,"title":made.title,"profile":made.profile,
                "result":{"name":made.name,"path":path,"duration":made.duration,"bytes":made.size,"width":made.width,"height":made.height}}), made, &folder));
        }
    }).err();
    Ok(json!({"jobs":rows,"problem":problem}))
}
/// The first save of a project takes the exports that were made before it.
fn adopt(folder: &Path, made: &mut Made, origin: &Origin) {
    if made.project.is_none() && made.visit == origin.visit && origin.project.is_some() {
        made.project = origin.project.clone();
        if !made.name.is_empty() { write(folder, made); }
    }
}

#[cfg(all(test, windows))]
#[path = "export_link_tests.rs"]
mod link_tests;
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// A finished export, as the queue leaves it.
    pub(crate) fn finished(root: &Path, origin: &Origin, name: &str, bytes: &[u8]) -> String {
        let (id, folder) = fresh(root).unwrap();
        fs::write(folder.join(name), bytes).unwrap();
        let args = json!({"profile":"web","options":{"start":60},"movie":{"title":"Film of A"}});
        let mut made = Made::new(origin.clone(), "render", &args, &json!({"movie":"m1","edit":"e1","fps":30.0,"silent":true}));
        made.id = id.clone();
        keep(&folder, &mut made, &json!({"name":name,"duration":4.0,"width":640,"height":360}));
        JOBS.lock().unwrap().push_back(Job { id: id.clone(), folder, action: "render".into(), payload: None, sources: vec![],
            stop: Default::default(), status: "done", info: json!({"title":"Film of A","result":{"name":name}}), made });
        id
    }
    /// The queue and the list of exports belong to the whole program, so tests that use them take turns.
    pub(crate) fn turn() -> std::sync::MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn restart() {
        SHELF.lock().unwrap().clear();
        JOBS.lock().unwrap().clear();
    }
    #[test]
    fn an_export_stays_with_its_project_and_is_listed_after_a_restart() {
        let _turn = turn();
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let origin = |project: Option<&str>, visit: &str| Origin { project: project.map(str::to_owned), visit: visit.into() };
        // Made before the first save, then the project gets its ID.
        let id = finished(root, &origin(None, "v1"), "film.mp4", b"\0\0\0 film");
        let ids = |o: &Origin| list(root, o).unwrap()["jobs"].as_array().unwrap().iter().map(|j| j["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(&origin(None, "v1")), [json!(id)]);
        assert_eq!(ids(&origin(Some("a"), "v1")), [json!(id)]);
        assert!(ids(&origin(Some("b"), "v2")).is_empty());
        assert!(find(root, &id, &origin(Some("b"), "v2")).unwrap_err().contains("another project"));
        restart();
        let back = list(root, &origin(Some("a"), "v3")).unwrap()["jobs"][0].clone();
        assert_eq!(back["id"], json!(id));
        assert_eq!((back["made"]["start"].as_f64(), back["made"]["silent"].as_bool()), (Some(2.), Some(true)));
        assert_eq!(back["made"]["file"]["size"], back["made"]["size"]);
        assert!(output_for_save(root, &json!({"id":id})).is_ok(), "an older export can still be saved");
        assert!(ids(&origin(Some("b"), "v2")).is_empty());
        assert!(!fs::read_to_string(storage(root).unwrap().join(&id).join(NAME)).unwrap().contains(root.to_str().unwrap()));
        fs::remove_file(storage(root).unwrap().join(&id).join("film.mp4")).unwrap();
        assert!(ids(&origin(Some("a"), "v3")).is_empty());
    }
}
