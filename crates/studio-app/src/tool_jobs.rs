//! One path for every bundled tool: a listed name in, a private folder per
//! attempt, limits on the whole process tree, and a result that stays with the
//! project that asked for it. crates/CONNECTING.md explains how to add a tool.
use crate::{artifact_dir, movie::{exports::Origin, handoff}, Phase6, StudioResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::Manager;
use uuid::Uuid;

mod carry;
mod copies;
mod cut;
pub(crate) mod run;
pub(crate) mod speech;
pub(crate) mod tools;
use run::{Live, Stopped, Used};
use tools::{About, Takes, Tool, Why};

const FORMAT: &str = "logiccut.tool-job/1";
const RECORD: &str = "record.json";
const MAX_WAITING: usize = 10;
/// For each project. A job that still has files is never dropped.
const MAX_KEPT: usize = 200;
const CLOSED: &str = "Studio closed before this finished.";
const BUSY: &str = "Studio is busy with this project. Try again in a moment.";
const GONE: &str = "This job is no longer in the list.";
const IN_USE: &str = "Another program is using this job's file, or Windows denied access. Try again in a moment.";
const ELSEWHERE: &str = "Another Studio window is working on this. It appears here when it is ready.";
const HELD: &str = "Another program is using the files of an earlier job, so Studio cannot see what it heard. Try again in a moment.";
/// A virus scanner or a backup reads a file for a moment. Wait that long for it.
const PATIENCE: Duration = Duration::from_secs(2);
/// A folder that cannot be read for longer than this does not hold up new work. It is still
/// not a leftover: words that a person corrected can be in it.
const STUCK: Duration = Duration::from_secs(30);
/// For one record.
const LARGEST: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status { Queued, Running, Done, Failed, Cancelled, Interrupted }
impl Status {
    fn open(self) -> bool { matches!(self, Self::Queued | Self::Running) }
}
/// Kept in the job's own folder. It holds no path, only a sealed ticket.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: String,
    id: String,
    tool: String,
    project: String,
    /// The media ID or export job the person used this on.
    subject: String,
    about: About,
    asked: Value,
    source: Value,
    status: Status,
    created: String,
    seconds: f64,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    error: Option<String>,
    /// The program's own words, without paths.
    #[serde(default)]
    detail: Option<String>,
    /// The source cannot be opened, so the same job cannot work.
    #[serde(default)]
    unreadable: bool,
    /// The words a person corrected. Only for a job that heard words.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    edits: Value,
    /// An earlier job of the same kind whose finished parts can be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    #[serde(default)]
    peak_memory: u64,
    #[serde(default)]
    processes: u32,
}
impl Record {
    /// Whether this is about the same recording. A clip that is pasted into another timeline gets
    /// a new media ID for the same file, and what a person corrected in its words goes with the
    /// file. Several microphones can record files of one size at one time, so the name counts too.
    fn of_same(&self, subject: &str, source: &Value, title: &str) -> bool {
        self.subject == subject || self.about.title == title && ["size", "modified"].iter().all(|k| !source[k].is_null() && self.source[k] == source[k])
    }
}
struct Job {
    record: Record,
    folder: PathBuf,
    stop: Arc<AtomicBool>,
    live: Arc<Mutex<Live>>,
    begun: Option<Instant>,
    /// Held while this Studio owns the job, so a second one leaves it alone.
    hold: Option<File>,
    /// Finished, but the disk still says it is running.
    unsaved: bool,
}
impl Job {
    fn new(record: Record, folder: PathBuf, hold: Option<File>) -> Self {
        Self { record, folder, stop: Default::default(), live: Default::default(), begun: None, hold, unsaved: false }
    }
    fn files(&self) -> &[Value] {
        self.record.result["files"].as_array().map_or(&[], Vec::as_slice)
    }
    /// Hours of listening are worth more than a few small files.
    fn resumable(&self) -> bool {
        self.record.tool == speech::TOOL && self.record.status == Status::Interrupted && self.folder.join("work/parts/00000.json").is_file()
    }
    fn view(&self) -> Value {
        let r = &self.record;
        let result = if r.tool == speech::TOOL { speech::brief(&r.result, &r.edits) } else { r.result.clone() };
        let live = self.live.lock().map(|l| l.clone()).unwrap_or_default();
        let running = r.status == Status::Running;
        json!({
            "id":r.id, "tool":r.tool, "subject":r.subject, "title":r.about.title, "status":r.status,
            "created":r.created, "asked":r.asked, "source":{"size":r.source["size"],"modified":r.source["modified"]}, "result":result, "resumable":!r.status.open() && self.resumable(), "error":r.error,
            "detail":r.detail, "unreadable":r.unreadable, "unsaved":self.unsaved,
            "bytes":self.files().iter().filter_map(|f| f["bytes"].as_u64()).sum::<u64>(),
            "seconds":self.begun.filter(|_|running).map_or(r.seconds, |t| t.elapsed().as_secs_f64()),
            "stage":running.then(|| live.stage.or_else(|| tools::find(&r.tool).ok().map(|t| t.stage.to_owned()))),
            "progress":live.progress.filter(|_|running),
        })
    }
    fn save(&self) -> StudioResult<()> {
        store(&self.folder, &self.record, Duration::ZERO)
    }
    fn finish(&mut self, status: Status, error: Option<String>) {
        self.record.status = status;
        self.record.error = error;
        if let Some(t) = self.begun.take() { self.record.seconds = t.elapsed().as_secs_f64(); }
        self.unsaved = true;
        self.settle();
    }
    /// Write the outcome, and only then let go of what could rebuild it. A full
    /// or locked drive is tried again each time the page asks for the list.
    fn settle(&mut self) {
        if !self.unsaved || self.save().is_err() { return; }
        self.unsaved = false;
        let keep: Vec<String> = self.files().iter().filter_map(|f| f["name"].as_str().map(str::to_owned)).collect();
        if !self.resumable() { clear(&self.folder, &keep); }
        self.hold = None;
    }
    /// The same Studio or an earlier one stopped before the outcome was written.
    fn recover(&mut self) {
        let files = self.folder.join("files");
        let answer = || {
            let file = self.folder.join("work/receipt.json");
            if fs::metadata(&file).ok()?.len() > 16 * 1024 * 1024 { return None; }
            handoff::linked(&self.record.source).ok()?;
            let raw: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
            let tool = tools::find(&self.record.tool).ok()?;
            (tool.result)(&raw, &self.record.about, &files).ok().filter(|r| !failed(tool, r))
        };
        if let Some(result) = answer() {
            self.record.result = result;
            return self.finish(Status::Done, None);
        }
        self.record.result = tools::kept(&self.record.asked, &files);
        self.finish(Status::Interrupted, Some(CLOSED.into()));
    }
}
/// Ask again until it works or `wait` is over. Not for a list the page waits on.
/// On a full PC everything can stand still for seconds, and whatever is in the way with it.
/// So one look never uses up more than a small part of the wait.
fn again<T>(wait: Duration, mut ask: impl FnMut() -> Result<T, (bool, String)>) -> StudioResult<T> {
    let mut left = wait;
    loop {
        let began = Instant::now();
        match ask() {
            Ok(got) => return Ok(got),
            Err((later, e)) if !later || left.is_zero() => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(60)),
        }
        left = left.saturating_sub(began.elapsed().min(Duration::from_millis(250)));
    }
}
/// Windows does not replace a file that another program has open, and says why.
fn store(folder: &Path, record: &Record, wait: Duration) -> StudioResult<()> {
    let bytes = serde_json::to_vec(record).map_err(|e| e.to_string())?;
    // It could not be read again.
    if bytes.len() > LARGEST { return Err("There is no room for more in this job.".into()); }
    again(wait, || crate::productions::replace(&folder.join(RECORD), &bytes).map_err(|e| match e.raw_os_error() {
        // Access denied, in use, and locked.
        Some(5 | 32 | 33) => (true, IN_USE.into()),
        Some(39 | 112) => (false, "The drive is full. Free some space and try again.".into()),
        _ => (false, format!("Studio could not save this job. {e}")),
    }))
}
/// A tool that makes files and made none did not work, whatever it answered.
fn failed(tool: &Tool, result: &Value) -> bool {
    tool.makes_files && result["files"].as_array().is_none_or(Vec::is_empty)
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink())
}
/// A job's folder, or the folder of all jobs, can become a link after the list
/// was read. What lies behind it is not Studio's to delete.
fn apart(folder: &Path) -> StudioResult<()> {
    if folder.ancestors().take(2).any(is_link) { Err(crate::linked_media::LINKED.into()) } else { Ok(()) }
}

/// Remove what an attempt left, except the finished files named in `keep`.
/// Only its own two folders, and never through a link.
fn clear(folder: &Path, keep: &[String]) {
    if apart(folder).is_err() { return; }
    let files = folder.join("files");
    if !keep.is_empty() {
        if !fs::symlink_metadata(&files).is_ok_and(|m| m.is_dir() && !m.is_symlink()) { return; }
        for item in fs::read_dir(&files).into_iter().flatten().flatten() {
            if !item.file_name().to_str().is_some_and(|n| keep.iter().any(|k| k == n)) { let _ = fs::remove_file(item.path()); }
        }
    }
    for part in if keep.is_empty() { &["work", "files"][..] } else { &["work"][..] } {
        let part = folder.join(part);
        for _ in 0..20 {
            if !fs::symlink_metadata(&part).is_ok_and(|m| m.is_dir() && !m.is_symlink()) { break; }
            if fs::remove_dir_all(&part).is_ok() { break; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
fn storage(root: &Path) -> StudioResult<PathBuf> {
    let base = artifact_dir(root);
    let dir = base.join("logiccut-jobs");
    fs::create_dir_all(&dir).map_err(|_| "Studio cannot write to its library.")?;
    let real = |p: &Path| p.canonicalize().map_err(|_| "The Studio library is unavailable.".to_owned());
    if is_link(&dir) || real(&dir)?.parent() != Some(real(&base)?.as_path()) {
        return Err("Choose an ordinary folder inside the Studio library.".into());
    }
    Ok(dir)
}
/// Every attempt gets a folder that did not exist before.
fn fresh(root: &Path) -> StudioResult<(String, PathBuf, File)> {
    let id = Uuid::new_v4().to_string();
    let folder = storage(root)?.join(&id);
    let make = |p: &Path| fs::create_dir(p).map_err(|_| "Studio cannot write to its library.".to_owned());
    make(&folder)?;
    let rest = || {
        crate::security::private_path(&folder, true)?;
        make(&folder.join("work"))?;
        make(&folder.join("files"))?;
        claim(&folder)
    };
    match rest() {
        Ok(hold) => Ok((id, folder, hold)),
        Err(e) => {
            clear(&folder, &[]);
            let _ = fs::remove_dir(&folder);
            Err(e)
        }
    }
}
fn claim(folder: &Path) -> StudioResult<File> {
    let file = File::options().create(true).truncate(false).write(true).open(folder.join("job.lock"))
        .map_err(|_| "Studio cannot write to its library.")?;
    file.try_lock().map_err(|_| "Another Studio window is using this job.")?;
    Ok(file)
}
/// Two Studios that start the same thing at the same moment make one job, not two.
fn alone(dir: &Path) -> Result<File, (bool, String)> {
    let file = File::options().create(true).truncate(false).write(true).open(dir.join("start.lock"))
        .map_err(|_| (true, "Studio cannot write to its library.".to_owned()))?;
    file.try_lock().map_err(|_| (true, "Another Studio window is starting a job. Try again in a moment.".to_owned()))?;
    Ok(file)
}
/// Take a whole job folder away. The caller has asked the person.
fn discard(folder: &Path, hold: File) -> StudioResult<()> {
    apart(folder)?;
    clear(folder, &[]);
    drop(hold);
    for name in [RECORD, "job.lock"] { let _ = fs::remove_file(folder.join(name)); }
    fs::remove_dir(folder).map_err(|_| "Some of these files are in use. Close them and try again.".into())
}
/// Free space on the library's drive, minus what a job needs and must leave.
fn enough(root: &Path, need: u64, reserve: u64) -> StudioResult<()> {
    let short = crate::storage::free(root).map_or(0, |free| need.saturating_add(reserve).saturating_sub(free));
    if short == 0 { return Ok(()); }
    let gb = |n: u64| format!("{:.1} GB", (n as f64 / 1e9).max(0.1));
    Err(if need > 1_000_000_000 {
        format!("This needs about {} and has to leave some room for recording. Free about {} on this drive first, or choose fewer versions.", gb(need), gb(short))
    } else {
        format!("The drive is almost full. Free about {} first.", gb(short))
    })
}
/// What a job folder says. A record that cannot be read now is not a record that is gone.
enum Found {
    Whole(Box<Record>),
    /// Closed to Studio: a program has it open, or Windows denies access.
    Held,
    /// There is no record, or not yet.
    Empty,
    Broken,
}
fn examine(folder: &Path) -> Found {
    let file = folder.join(RECORD);
    let bytes = fs::metadata(&file).and_then(|m| if m.len() > LARGEST as u64 { Ok(None) } else { fs::read(&file).map(Some) });
    read_record(folder, bytes)
}
fn read_record(folder: &Path, bytes: std::io::Result<Option<Vec<u8>>>) -> Found {
    let bytes = match bytes {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Found::Broken,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::Empty,
        Err(_) => return Found::Held,
    };
    let Ok(record) = serde_json::from_slice::<Record>(&bytes) else { return Found::Broken };
    let own = Uuid::parse_str(&record.id).is_ok() && folder.file_name().and_then(|n| n.to_str()) == Some(&record.id);
    if own && record.format == FORMAT && tools::find(&record.tool).is_ok() { Found::Whole(Box::new(record)) } else { Found::Broken }
}
fn read(folder: &Path) -> Option<Record> {
    if fs::symlink_metadata(folder).ok()?.is_symlink() { return None; }
    match examine(folder) { Found::Whole(record) => Some(*record), _ => None }
}
/// Another Studio is still making this folder, or at work in it.
fn unfinished(folder: &Path) -> bool {
    let young = fs::metadata(folder).and_then(|m| m.created()).map_or(true, |t| t.elapsed().map_or(true, |t| t < 2 * STUCK));
    young || File::options().write(true).open(folder.join("job.lock")).is_ok_and(|lock| lock.try_lock().is_err())
}

#[derive(Default)]
struct Shelf {
    root: Option<PathBuf>,
    jobs: Vec<Job>,
    /// What another Studio is working on. This one only looks.
    away: Vec<Job>,
    working: bool,
    /// Job folders that no longer say what they are, with their size.
    lost: Vec<(PathBuf, u64)>,
    /// A broken record can still contain edits. Keep it, and check for a restored
    /// copy without parsing the same damaged file on every page refresh.
    damaged: HashMap<String, (Option<(u64, std::time::SystemTime)>, Instant)>,
    /// Folders that said what they are. They are not read again.
    seen: HashSet<String>,
    /// Folders that cannot be read now, and since when.
    held: HashMap<String, Instant>,
    /// Since when the words of the first project could not be copied.
    late: Option<Instant>,
    /// Stops the question about a cut that is being worked out. Only the newest one counts.
    quick: Option<Arc<AtomicBool>>,
}
impl Shelf {
    /// See what the library holds now. Another Studio adds jobs, finishes them and takes them
    /// away, and a program can keep a record closed for a while. So this is asked every time,
    /// and only what is new is read. A job that was running when Studio stopped keeps what it
    /// finished. It is never continued in the same folder.
    fn look(&mut self, root: &Path) -> StudioResult<()> {
        if self.root.as_deref() != Some(root) { *self = Self { working: self.working, ..Self::default() }; }
        let list = fs::read_dir(storage(root)?).map_err(|_| "The Studio library is unavailable.")?;
        let (mut here, mut found) = (HashSet::new(), Vec::new());
        self.away.clear();
        for item in list.flatten().take(20000) {
            let (folder, name) = (item.path(), item.file_name().to_string_lossy().into_owned());
            if Uuid::parse_str(&name).is_err() || !item.file_type().is_ok_and(|t| t.is_dir()) { continue; }
            here.insert(name.clone());
            if self.seen.contains(&name) { continue; }
            let stamp = || fs::metadata(folder.join(RECORD)).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
            if let Some((was, since)) = self.damaged.get(&name) {
                if since.elapsed() < Duration::from_secs(4) && stamp().as_ref() == was.as_ref() { continue; }
                self.damaged.remove(&name);
            }
            match examine(&folder) {
                Found::Whole(record) if !record.status.open() => found.push(Job::new(*record, folder, None)),
                Found::Whole(record) => {
                    // Held by a second Studio that is still working on it.
                    let Ok(hold) = claim(&folder) else {
                        self.away.push(Job::new(*record, folder, None));
                        continue;
                    };
                    #[cfg(all(windows, test))]
                    tests::between(&folder);
                    // It may have finished between the first look and the lock.
                    let Some(record) = read(&folder) else { continue };
                    let open = record.status.open();
                    let mut job = Job::new(record, folder, open.then_some(hold));
                    if open { job.recover(); }
                    found.push(job);
                }
                Found::Held => {
                    self.held.entry(name).or_insert_with(Instant::now);
                    continue;
                }
                Found::Broken => {
                    self.held.remove(&name);
                    self.damaged.insert(name, (stamp(), Instant::now()));
                    continue;
                }
                Found::Empty if unfinished(&folder) => continue,
                // Studio's other processing keeps its results in this place too. Those are no leftovers.
                Found::Empty if !["work", "files"].iter().any(|part| folder.join(part).is_dir()) => {}
                _ => {
                    let size = run::size(&folder, &mut 20000);
                    self.lost.push((folder, size));
                }
            }
            self.held.remove(&name);
            self.seen.insert(name);
        }
        let there = |folder: &Path| folder.file_name().and_then(|n| n.to_str()).is_some_and(|n| here.contains(n)) || folder.exists();
        self.jobs.retain(|j| j.record.status.open() || j.unsaved || there(&j.folder));
        self.lost.retain(|l| there(&l.0));
        self.seen.retain(|name| here.contains(name));
        self.held.retain(|name, _| here.contains(name));
        self.damaged.retain(|name, _| here.contains(name));
        if !found.is_empty() {
            self.jobs.append(&mut found);
            self.jobs.sort_by(|a, b| (&a.record.created, &a.record.id).cmp(&(&b.record.created, &b.record.id)));
            self.trim();
        }
        self.root = Some(root.to_owned());
        Ok(())
    }
    /// How many jobs could still turn up, because something keeps them closed at the moment.
    fn waiting(&self) -> usize { self.held.values().chain(&self.late).filter(|since| since.elapsed() < STUCK).count() }
    /// How many of them stay closed. New work goes on without what is in them, so the page says so.
    fn closed(&self) -> usize { self.damaged.len() + self.held.values().chain(&self.late).filter(|since| since.elapsed() >= STUCK).count() }
    /// Keep the newest of each project, and everything that still has files.
    fn trim(&mut self) {
        let mut count = HashMap::<String, usize>::new();
        let mut stay: Vec<bool> = self.jobs.iter().rev().map(|j| {
            let n = count.entry(j.record.project.clone()).or_default();
            *n += 1;
            *n <= MAX_KEPT || j.record.status.open() || j.unsaved || !j.files().is_empty() || j.record.tool == speech::TOOL && j.record.status == Status::Done
        }).collect();
        self.jobs.retain(|_| stay.pop().unwrap_or(true));
    }
    /// A waiting job names the one that is really in front of it.
    fn show(&self, job: &Job) -> Value {
        let mut view = job.view();
        let elsewhere = self.away.iter().any(|j| j.record.id == job.record.id);
        view["elsewhere"] = elsewhere.into();
        if job.record.status == Status::Queued && !elsewhere {
            view["behind"] = self.jobs.iter().find(|j| j.record.status == Status::Running)
                .map(|j| json!({"id":j.record.id,"tool":j.record.tool,"title":j.record.about.title,"own":j.record.project == job.record.project})).into();
        }
        view
    }
    fn job(&mut self, id: &Value, project: &str) -> StudioResult<&mut Job> {
        let this = |j: &Job| Some(j.record.id.as_str()) == id.as_str() && j.record.project == project;
        if self.away.iter().any(this) { return Err(ELSEWHERE.into()); }
        self.jobs.iter_mut().find(|j| this(j)).ok_or(GONE.into())
    }
}

struct Request {
    tool: &'static Tool,
    source: handoff::Source,
    subject: String,
    about: About,
    asked: Value,
    /// The interrupted job this one continues.
    from: Option<String>,
    /// Even when the answer is there already.
    again: bool,
}

/// All tool jobs of this Studio. Clones share one queue.
#[derive(Clone, Default)]
pub struct Desk(Arc<Mutex<Shelf>>);
type Play = fn(&Path, &Path, &Tool, &Value, &AtomicBool, &Mutex<Live>) -> (Result<Value, Stopped>, Used);

impl Desk {
    fn shelf(&self, root: &Path) -> StudioResult<std::sync::MutexGuard<'_, Shelf>> {
        let mut shelf = self.0.lock().map_err(|_| "Reopen Studio before continuing.")?;
        let known = shelf.root.as_deref() == Some(root);
        // When the folder cannot be listed for a moment, what is known still counts.
        shelf.look(root).or_else(|e| if known { Ok(()) } else { Err(e) })?;
        shelf.jobs.iter_mut().for_each(Job::settle);
        Ok(shelf)
    }
    fn add(&self, root: &Path, project: &str, ask: Request, play: Play) -> StudioResult<Value> {
        // Refuse a bad request before anything is written.
        (ask.tool.settings)(&ask.asked, &ask.about)?;
        let dir = storage(root)?;
        enough(&dir, (ask.tool.need)(&ask.asked, &ask.about), ask.tool.limits.reserve)?;
        let _alone = again(2 * PATIENCE, || alone(&dir))?;
        let once = ask.tool.id == speech::TOOL && !ask.again;
        let mut shelf = again(PATIENCE, || {
            let shelf = self.shelf(root).map_err(|e| (false, e))?;
            // These very words could be in a folder that cannot be read now.
            if once && shelf.waiting() > 0 { Err((true, HELD.into())) } else { Ok(shelf) }
        })?;
        let source = ask.source.asset()?;
        // Only words are about the file alone. Cuts and versions stay with the clip they were made for.
        let same = |j: &Job| j.record.project == project && j.record.tool == ask.tool.id
            && if ask.tool.id == speech::TOOL { j.record.of_same(&ask.subject, &source, &ask.about.title) } else { j.record.subject == ask.subject };
        let twin = shelf.jobs.iter().chain(&shelf.away).find(|j| same(j) && j.record.status.open() && j.record.asked == ask.asked);
        if let Some(job) = twin { return Ok(shelf.show(job)); }
        let heard = shelf.jobs.iter().rev().find(|j| once && same(j) && j.record.status == Status::Done && speech::answers(&j.record.asked, &ask.asked)
            && ["size", "modified"].iter().all(|k| j.record.source[k] == source[k]));
        if let Some(job) = heard { return Ok(shelf.show(job)); }
        if shelf.jobs.iter().filter(|j| j.record.status.open()).count() >= MAX_WAITING {
            return Err("Ten jobs are already waiting. Let one finish first.".into());
        }
        let (id, folder, hold) = fresh(root)?;
        let job = Job::new(
            Record {
                format: FORMAT.into(), id, tool: ask.tool.id.into(), project: project.into(), subject: ask.subject,
                about: ask.about, asked: ask.asked, source, status: Status::Queued,
                created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                seconds: 0., result: Value::Null, error: None, detail: None, unreadable: false, edits: Value::Null, from: ask.from, peak_memory: 0, processes: 0,
            },
            folder, Some(hold),
        );
        if let Err(e) = store(&job.folder, &job.record, PATIENCE) {
            let Job { folder, hold, .. } = job;
            if let Some(hold) = hold { let _ = discard(&folder, hold); }
            return Err(e);
        }
        let view = shelf.show(&job);
        shelf.seen.insert(job.record.id.clone());
        shelf.jobs.push(job);
        shelf.trim();
        if !shelf.working {
            let (desk, root) = (self.clone(), root.to_owned());
            shelf.working = true;
            if std::thread::Builder::new().name("studio-tools".into()).spawn(move || desk.work(&root, play)).is_err() {
                shelf.working = false;
                if let Some(mut job) = shelf.jobs.pop() { job.finish(Status::Failed, None); }
                return Err("Studio could not start this job. Try again.".into());
            }
        }
        Ok(view)
    }
    /// One at a time, in order, on its own thread.
    fn work(&self, root: &Path, play: Play) {
        loop {
            let (id, folder, tool, record, stop, live) = {
                let Ok(mut shelf) = self.0.lock() else { return };
                let Some(job) = shelf.jobs.iter_mut().find(|j| j.record.status == Status::Queued) else {
                    shelf.working = false;
                    return;
                };
                let Ok(tool) = tools::find(&job.record.tool) else {
                    job.finish(Status::Failed, Some("Choose a tool in Studio.".into()));
                    continue;
                };
                job.record.status = Status::Running;
                job.begun = Some(Instant::now());
                (job.record.id.clone(), job.folder.clone(), tool, job.record.clone(), job.stop.clone(), job.live.clone())
            };
            // Waiting and running are the same to a later Studio, so work never depends on this.
            let _ = store(&folder, &record, PATIENCE);
            let (outcome, kept, used) = attempt(root, &folder, tool, &record, &stop, &live, play);
            let Ok(mut shelf) = self.0.lock() else { return };
            // The record already names its project. Whatever is open now does not matter.
            let Some(job) = shelf.jobs.iter_mut().find(|j| j.record.id == id) else { continue };
            let mut done = None;
            (job.record.peak_memory, job.record.processes) = (used.memory, used.processes);
            match outcome {
                Ok(result) => {
                    done = record.from.clone();
                    let none = failed(tool, &result);
                    let why = &result["failed"][0];
                    let same = result["failed"].as_array().is_some_and(|f| f.iter().all(|x| x["error"] == why["error"]));
                    let error = if same { why["error"].as_str() } else { None }.unwrap_or("None of the versions could be made.").to_owned();
                    if none { job.record.detail = why["detail"].as_str().filter(|_| same).map(str::to_owned); }
                    job.record.result = result;
                    if none { job.finish(Status::Failed, Some(error)); } else { job.finish(Status::Done, None); }
                }
                Err(why) => {
                    job.record.result = kept;
                    match why {
                        Stopped::Cancelled => job.finish(Status::Cancelled, None),
                        Stopped::Closing => job.finish(Status::Interrupted, Some(CLOSED.into())),
                        Stopped::Failed(raw) => {
                            // Parts that cannot be used once will not be usable later.
                            done = record.from.clone();
                            let Why { text, detail, unreadable } = tools::explain(tool.takes, &raw);
                            (job.record.detail, job.record.unreadable) = (detail, unreadable);
                            job.finish(Status::Failed, Some(text));
                        }
                    }
                }
            }
            // Every earlier attempt this one was built on, back to the first.
            while let Some(old) = done.take().and_then(|id| shelf.jobs.iter().find(|j| j.record.id == id && !j.record.status.open())) {
                clear(&old.folder, &[]);
                done = old.record.from.clone();
            }
        }
    }
    fn cancel(&self, root: &Path, project: &str, id: &Value) -> StudioResult<Value> {
        let mut shelf = self.shelf(root)?;
        let job = shelf.job(id, project)?;
        match job.record.status {
            Status::Queued => job.finish(Status::Cancelled, None),
            Status::Running => job.stop.store(true, Ordering::Release),
            _ => {}
        }
        Ok(job.view())
    }
    /// Take one finished job and its files away.
    fn remove(&self, root: &Path, project: &str, id: &Value) -> StudioResult<Value> {
        let mut shelf = self.shelf(root)?;
        let job = shelf.job(id, project)?;
        if job.record.status.open() { return Err("Cancel this first.".into()); }
        // Before the lock file: that one would also be written behind the link.
        apart(&job.folder)?;
        let hold = match job.hold.take() { Some(hold) => hold, None => claim(&job.folder)? };
        let (folder, id) = (job.folder.clone(), job.record.id.clone());
        let gone = discard(&folder, hold);
        // Without its record it could not be listed again, so it counts as lost.
        if gone.is_err() {
            let size = run::size(&folder, &mut 20000);
            shelf.lost.push((folder, size));
        }
        shelf.jobs.retain(|j| j.record.id != id);
        gone.map(|()| json!({"removed":true}))
    }
    /// Take away the folders that no longer say what they are.
    fn remove_lost(&self, root: &Path) -> StudioResult<Value> {
        let mut shelf = self.shelf(root)?;
        let mut busy = false;
        // All of them moved away together: nothing here can be removed now.
        if shelf.lost.first().and_then(|(folder, _)| folder.parent()).is_some_and(is_link) { return Err(crate::linked_media::LINKED.into()); }
        for (folder, size) in std::mem::take(&mut shelf.lost) {
            // One that became a link is not Studio's any more. It stays, and leaves the list.
            if apart(&folder).is_err() { continue; }
            let left = match examine(&folder) {
                // It can be read after all, so the next look lists it.
                Found::Whole(record) => { shelf.seen.remove(&record.id); false }
                Found::Held => true,
                // A record appeared after this folder was listed. Never delete it
                // as debris, even if it cannot be decoded.
                Found::Broken => {
                    if let Some(name) = folder.file_name().and_then(|n| n.to_str()) { shelf.seen.remove(name); }
                    false
                }
                _ => folder.exists() && !claim(&folder).is_ok_and(|hold| discard(&folder, hold).is_ok()),
            };
            busy |= left;
            if left { shelf.lost.push((folder, size)); }
        }
        if busy { return Err("Some of these files are in use. Close them and try again.".into()); }
        Ok(json!({"removed":true}))
    }
    fn list(&self, root: &Path, project: &str) -> StudioResult<Value> {
        let shelf = self.shelf(root)?;
        let mut jobs: Vec<_> = shelf.jobs.iter().rev().chain(&shelf.away).filter(|j| j.record.project == project).collect();
        jobs.sort_by(|a, b| b.record.created.cmp(&a.record.created));
        Ok(json!({"project":project,"jobs":jobs.into_iter().map(|j| shelf.show(j)).collect::<Vec<_>>(),"held":shelf.waiting(),"closed":shelf.closed(),
            "lost":{"count":shelf.lost.len(),"bytes":shelf.lost.iter().map(|l| l.1).sum::<u64>()}}))
    }
    /// A finished job that heard words, after every earlier one of the same recording, as they
    /// are on the disk now. Another Studio may have corrected them since this one looked.
    fn heard(&self, root: &Path, project: &str, id: &Value) -> StudioResult<Vec<(PathBuf, Record)>> {
        again(PATIENCE, || {
            let mut shelf = self.shelf(root).map_err(|e| (false, e))?;
            let this = shelf.job(id, project).map_err(|e| (false, e))?.record.clone();
            let same = |r: &Record| r.tool == speech::TOOL && r.status == Status::Done && r.project == project && r.of_same(&this.subject, &this.source, &this.about.title) && speech::track(&r.asked) == speech::track(&this.asked);
            if !same(&this) { return Err((false, "These words are not ready.".into())); }
            // Until its outcome is written, the copy in memory is the only whole one.
            let mut list: Vec<_> = shelf.jobs.iter().filter(|j| same(&j.record) && (&j.record.created, &j.record.id) <= (&this.created, &this.id))
                .map(|j| (j.folder.clone(), j.record.id.clone(), j.unsaved.then(|| j.record.clone()))).collect();
            drop(shelf);
            list.sort_by_key(|j| j.1 == this.id);
            let mut all = Vec::new();
            for (folder, id, unsaved) in list {
                match unsaved.map_or_else(|| examine(&folder), |r| Found::Whole(Box::new(r))) {
                    Found::Whole(record) => all.push((folder, *record)),
                    Found::Held => return Err((true, IN_USE.into())),
                    _ if id == this.id => return Err((false, GONE.into())),
                    _ => {}
                }
            }
            Ok(all)
        })
    }
    /// Every word of one finished job, with what the person corrected, also in earlier ones.
    fn words(&self, root: &Path, project: &str, id: &Value) -> StudioResult<Value> {
        let mut list = self.heard(root, project, id)?;
        let merged = carry::merged(&list);
        let (folder, record) = list.pop().ok_or(GONE)?;
        let (edits, kept) = merged.unwrap_or_else(|_| (record.edits.clone(), 0));
        if edits != record.edits && self.write_down(&folder, &record, &edits) {
            if let Ok(job) = self.shelf(root)?.job(id, project) { job.record.edits = edits.clone(); }
        }
        let mut all = record.result;
        all["edits"] = speech::shown(&edits);
        (all["lost"], all["kept"]) = (edits["lost"].clone(), json!(kept));
        Ok(all)
    }
    /// Only when nothing is in the way. Otherwise the next look comes to the same.
    fn write_down(&self, folder: &Path, before: &Record, edits: &Value) -> bool {
        let Ok(_hold) = claim(folder) else { return false };
        let Found::Whole(mut now) = examine(folder) else { return false };
        if now.edits != before.edits { return false; }
        now.edits = edits.clone();
        store(folder, &now, Duration::ZERO).is_ok()
    }
    /// Add one change to what is on the disk, and say it is saved only when it is.
    fn correct(&self, root: &Path, project: &str, args: &Value) -> StudioResult<Value> {
        let folder = self.heard(root, project, &args["id"])?.pop().ok_or(GONE)?.0;
        // An outcome that is not written yet still holds the lock, and is refused here.
        let hold = again(PATIENCE, || {
            drop(self.shelf(root));
            claim(&folder).map_err(|e| (true, e))
        })?;
        let mut list = self.heard(root, project, &args["id"])?;
        let (edits, kept) = carry::merged(&list)?;
        let mut record = list.pop().ok_or(GONE)?.1;
        let whole = args.get("edits").is_some();
        record.edits = if whole { speech::replaced(&edits, &args["edits"], &record.result)? } else { speech::amend(&edits, &args["change"], &record.result)? };
        store(&folder, &record, PATIENCE)?;
        drop(hold);
        let mut shelf = self.shelf(root)?;
        let job = shelf.job(&args["id"], project)?;
        job.record.edits = record.edits.clone();
        if whole { return Ok(job.view()); }
        Ok(json!({"job":job.view(),"edits":speech::shown(&record.edits),"lost":record.edits["lost"],"kept":kept}))
    }
    /// The length and the time of the newest jobs that heard words, in any project.
    fn paces(&self, root: &Path) -> StudioResult<Vec<[f64; 2]>> {
        Ok(self.shelf(root)?.jobs.iter().rev().map(|j| &j.record)
            .filter(|r| r.tool == speech::TOOL && r.status == Status::Done && r.from.is_none())
            .filter_map(|r| Some([r.result["duration"].as_f64()?, r.seconds])).take(30).collect())
    }
    fn file(&self, root: &Path, project: &str, args: &Value) -> StudioResult<(PathBuf, Option<String>)> {
        let mut shelf = self.shelf(root)?;
        let job = shelf.job(&args["id"], project)?;
        let made = args["index"].as_u64().and_then(|i| job.files().get(usize::try_from(i).ok()?))
            .filter(|_| !job.record.status.open()).ok_or("Choose a finished version.")?;
        let file = tools::owned(&job.folder.join("files"), made["name"].as_str().unwrap_or(""))?;
        if fs::metadata(&file).ok().map(|m| m.len()) != made["bytes"].as_u64() { return Err(handoff::DAMAGED.into()); }
        Ok((file, made["sha256"].as_str().map(str::to_owned)))
    }
}

/// The outcome, and any files that were finished before it stopped.
fn attempt(root: &Path, folder: &Path, tool: &Tool, record: &Record, stop: &AtomicBool, live: &Mutex<Live>, play: Play) -> (Result<Value, Stopped>, Value, Used) {
    let mut used = Used::default();
    let mut whole = false;
    let files = folder.join("files");
    let result = (|| {
        let source = handoff::linked(&record.source)?;
        let mut settings = (tool.settings)(&record.asked, &record.about)?;
        settings[tool.source] = json!(source.path());
        if let Some(parts) = record.from.as_ref().and_then(|id| Some(folder.parent()?.join(id).join("work"))).filter(|p| p.join("parts").is_dir()) {
            settings["resume_from"] = json!(parts);
        }
        if tool.makes_files { settings["destination"] = json!(files); }
        if tool.id == cut::PAUSES { cut::prepare(folder, record, &mut settings); }
        // A long master may write more than the usual limit. The free space decides.
        let need = (tool.need)(&record.asked, &record.about);
        enough(folder, need, tool.limits.reserve)?;
        let limits = run::Limits { output: tool.limits.output.max(need.saturating_mul(2)), ..tool.limits };
        let (answer, spent) = play(root, folder, &Tool { limits, ..*tool }, &settings, stop, live);
        used = spent;
        // The answer is about the file that was chosen, not one that replaced it.
        let same = source.verify();
        whole = same.is_ok();
        let answer = answer?;
        same?;
        if tool.id == cut::PAUSES { cut::finish(folder, record); }
        Ok((tool.result)(&answer, &record.about, &files)?)
    })();
    let kept = if result.is_err() && whole && tool.makes_files { tools::kept(&record.asked, &files) } else { Value::Null };
    (result, kept, used)
}
fn play(root: &Path, folder: &Path, tool: &Tool, settings: &Value, stop: &AtomicBool, live: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
    let ready = || {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let program = run::program(tool.program, root, exe.parent().ok_or("Reinstall Studio.")?)?;
        let mut cmd = run::command(&program, tool.preset, &folder.join("work"), &crate::programs::find("ffmpeg"))?;
        if tool.id == speech::TOOL { speech::prepare(root, &mut cmd)?; }
        Ok::<_, String>(cmd)
    };
    match ready() {
        Ok(cmd) => run::run(cmd, settings.to_string().into_bytes(), folder, &folder.join("work"), tool.limits, stop, live),
        Err(e) => (Err(Stopped::Failed(e)), Used::default()),
    }
}

fn name(value: &Value) -> StudioResult<String> {
    value.as_str().filter(|s| !s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
        .map(str::to_owned).ok_or("Choose a file in Studio.".into())
}
const SOUND: &[&str] = &["wav", "mp3", "m4a", "flac", "ogg", "opus", "aac", "aiff", "caf", "mp2", "ac3"];
const MOVIE: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "ts"];
fn asked(root: &Path, args: &Value, origin: &Origin) -> StudioResult<Request> {
    let known = ["tool", "media", "export", "settings", "again"];
    if args.as_object().is_none_or(|o| o.keys().any(|k| !known.contains(&k.as_str()))) {
        return Err("Choose a tool in Studio.".into());
    }
    let tool = tools::find(args["tool"].as_str().unwrap_or(""))?;
    let mut about = About::default();
    let (source, subject, title) = match tool.takes {
        Takes::Clip if args["export"].is_null() => {
            let asset = &args["media"];
            let source = handoff::linked(asset)?;
            let title = source.path().file_name().and_then(|n| n.to_str()).unwrap_or("Clip").to_owned();
            (source, name(&asset["id"])?, title)
        }
        Takes::Export if args["media"].is_null() => {
            let id = name(&args["export"])?;
            let (source, made) = handoff::export(root, &id, origin)?;
            (about.seconds, about.width, about.height, about.fps, about.silent) = (made.duration, made.width, made.height, made.fps, made.silent);
            (source, id, made.title)
        }
        _ => return Err("This tool works on something else.".into()),
    };
    let kind = source.path().extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let (video, audio) = match kind.as_str() {
        k if SOUND.contains(&k) => (false, true),
        k if MOVIE.contains(&k) => (true, true),
        "gif" => (true, false),
        _ if tool.takes == Takes::Export => return Err("Choose a movie or sound export.".into()),
        _ => (true, true),
    };
    let settings = if args["settings"].is_null() { json!({}) } else { args["settings"].clone() };
    about.title = title.chars().filter(|c| !c.is_control()).take(100).collect();
    (about.video, about.audio) = (video, audio);
    Ok(Request { tool, source, subject, about, asked: settings, from: None, again: args["again"] == true })
}

impl Phase6 {
    /// Everything the page can ask of the tools. `project` names the project on
    /// the page, and it has to be the one that is really open.
    pub(crate) fn tool_request(&self, desk: &Desk, action: &str, args: &Value, project: &Value, owner: usize) -> StudioResult<Value> {
        let (open, copied, origin) = {
            // A save or an edit holds the project for a moment. Opening one can take longer.
            let session = again(PATIENCE, || self.project_session.try_lock().map_err(|e| match e {
                std::sync::TryLockError::WouldBlock => (true, BUSY.into()),
                std::sync::TryLockError::Poisoned(_) => (false, "Reopen Studio before continuing.".into()),
            }))?;
            (session.saved(project)?, session.copied(), Origin::new(session.here()))
        };
        let root = &self.root;
        // The list does not wait for a file that is in use. A new listening does.
        if ["watch", "start"].contains(&action) { desk.inherit(root, &open, &copied, if action == "start" { PATIENCE } else { Duration::ZERO }); }
        match action {
            "watch" => desk.list(root, &open),
            "start" => desk.add(root, &open, asked(root, args, &origin)?, play),
            "cancel" => desk.cancel(root, &open, &args["id"]),
            "retry" => {
                let again = {
                    let mut shelf = desk.shelf(root)?;
                    let job = shelf.job(&args["id"], &open)?;
                    let from = if job.resumable() { Some(job.record.id.clone()) } else { job.record.from.clone() };
                    let r = &job.record;
                    if r.status.open() { return Err("This is still running.".into()); }
                    Request { tool: tools::find(&r.tool)?, source: handoff::linked(&r.source)?, subject: r.subject.clone(), about: r.about.clone(), asked: r.asked.clone(), from, again: true }
                };
                desk.add(root, &open, again, play)
            }
            "remove" => desk.remove(root, &open, &args["id"]),
            "remove-lost" => desk.remove_lost(root),
            "speech" => Ok(speech::describe(root, desk.paces(root)?)),
            "words" => desk.words(root, &open, &args["id"]),
            "correct" => desk.correct(root, &open, args),
            "fit" => speech::fit(root, args),
            "cut" => desk.cut(root, &open, args, cut::go),
            "cut-stop" => desk.stop_cut(),
            // Where the page may play this version from. The command opens the way.
            "look" => {
                let file = desk.file(root, &open, args)?.0;
                Ok(json!({"path":file.to_str().map(|p| p.strip_prefix(r"\\?\").unwrap_or(p)).ok_or("Choose a finished version.")?}))
            }
            "save" => {
                let (file, sha256) = desk.file(root, &open, args)?;
                handoff::save_copy(owner, &file, sha256.as_deref())
            }
            _ => Err("Choose a tool in Studio.".into()),
        }
    }
}

#[tauri::command]
pub async fn studio_tool(
    window: tauri::Window,
    phase: tauri::State<'_, Phase6>,
    desk: tauri::State<'_, Desk>,
    action: String,
    args: Option<Value>,
    project: Option<Value>,
) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Use this tool in the main Studio window.".into());
    }
    // Only the file dialog holds up closing. A running tool never does.
    let lease = (action == "save").then(crate::claim_write).transpose()?;
    #[cfg(windows)]
    let owner = if action == "save" { window.hwnd().map_err(|e| e.to_string())?.0 as usize } else { 0 };
    #[cfg(not(windows))]
    let owner = 0;
    let (phase, desk) = (phase.inner().clone(), desk.inner().clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        let answer = phase.tool_request(&desk, &action, &args.unwrap_or_default(), &project.unwrap_or_default(), owner)?;
        if let Some(path) = answer["path"].as_str().filter(|_| action == "look") {
            let scope = window.asset_protocol_scope();
            if !scope.is_allowed(path) { scope.allow_file(path).map_err(|e| e.to_string())?; }
        }
        Ok(answer)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    use crate::StudioState;

    struct Home { dir: tempfile::TempDir, phase: Phase6, studio: StudioState, media: Value }
    fn home() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let phase = Phase6::new(studio.clone(), dir.path().into());
        let media = link(&dir.path().join("clip.mp4"), "asset-1");
        Home { dir, phase, studio, media }
    }
    fn link(file: &Path, id: &str) -> Value {
        fs::write(file, b"\0\0\0 not really a movie").unwrap();
        let real = file.canonicalize().unwrap();
        let path = real.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
        json!({"id":id,"path":path,"grant":crate::phase6::protect(&format!("logiccut.movie.media/1\n{path}")).unwrap()})
    }
    impl Home {
        fn save(&self, title: &str, open: &Value) -> Value {
            let mut args = json!({"title":title,"edit":{}});
            if !open.is_null() { args["open"] = open.clone(); }
            let saved = self.phase.production_request("save", args).unwrap();
            json!({"id":saved["id"],"open":open})
        }
        fn go(&self, desk: &Desk, action: &str, args: Value, project: &Value) -> StudioResult<Value> {
            self.phase.tool_request(desk, action, &args, project, 0)
        }
        fn add(&self, desk: &Desk, project: &Value, play: Play) -> StudioResult<Value> {
            let ask = asked(self.dir.path(), &json!({"tool":"shots","media":self.media}), &Origin::default())?;
            desk.add(self.dir.path(), project["id"].as_str().unwrap(), ask, play)
        }
        fn folder(&self, job: &Value) -> PathBuf {
            storage(self.dir.path()).unwrap().join(job["id"].as_str().unwrap())
        }
    }
    impl Drop for Home { fn drop(&mut self) { let _ = self.studio.shutdown(); } }
    fn until(what: impl Fn() -> bool) {
        for _ in 0..400 { if what() { return; } std::thread::sleep(Duration::from_millis(25)); }
        panic!("it did not happen in time");
    }
    fn found(_: &Path, folder: &Path, _: &Tool, _: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        fs::write(folder.join("work/receipt.json"), "{}").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        (Ok(json!({"duration":4.0,"boundaries":[{"time":2.0,"type":"cut","start":2.0,"end":2.0,"sure":true}]})), Used::default())
    }
    fn waits(_: &Path, folder: &Path, _: &Tool, _: &Value, stop: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        fs::write(folder.join("work/part.bin"), "half").unwrap();
        while !stop.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(10)); }
        (Err(Stopped::Cancelled), Used::default())
    }

    #[test]
    fn a_request_during_a_save_waits_for_it_instead_of_failing() {
        let h = home();
        let desk = Desk::default();
        let project = h.save("A", &Value::Null);
        let held = h.phase.project_session.lock().unwrap();
        std::thread::scope(|s| {
            let asked = s.spawn(|| h.go(&desk, "watch", Value::Null, &project));
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
            asked.join().unwrap().unwrap();
        });
        // Something that keeps the project for long still gets an answer.
        let held = h.phase.project_session.lock().unwrap();
        std::thread::scope(|s| {
            let asked = s.spawn(|| h.go(&desk, "watch", Value::Null, &project));
            assert_eq!(asked.join().unwrap().unwrap_err(), BUSY);
        });
        drop(held);
    }
    #[test]
    fn a_raw_path_or_a_made_up_ticket_never_reaches_a_tool() {
        let h = home();
        let desk = Desk::default();
        let project = h.save("A", &Value::Null);
        let secret = h.dir.path().join("secret.mp4");
        fs::write(&secret, b"private").unwrap();
        let path = h.media["path"].clone();
        let other = crate::phase6::protect(path.as_str().unwrap()).unwrap();
        for media in [
            json!({"id":"a","path":path}), json!({"id":"a","path":path,"grant":""}), json!({"id":"a","path":path,"grant":"Zm9yZ2Vk"}),
            json!({"id":"a","path":path,"grant":other}), json!(path), json!({"id":"../a","grant":h.media["grant"]}),
            json!({"id":"a","grant":h.media["grant"],"size":1}),
        ] {
            assert!(h.go(&desk, "start", json!({"tool":"shots","media":media}), &project).is_err(), "{media}");
        }
        // A path beside a good ticket is ignored. The ticket decides.
        let mut mixed = h.media.clone();
        mixed["path"] = json!(secret);
        assert_eq!(handoff::linked(&mixed).unwrap().path().file_name().unwrap(), "clip.mp4");
        for args in [
            json!({"tool":"qc","media":h.media}), json!({"tool":"shots","media":h.media,"program":"cmd.exe"}),
            json!({"tool":"shots","media":h.media,"settings":{"file":secret}}), json!({"tool":"check","media":h.media}),
            json!({"tool":"check","export":"not-a-job"}), json!({"tool":"shots","export":"x"}), json!({}), json!(null),
        ] {
            assert!(h.go(&desk, "start", args.clone(), &project).is_err(), "{args}");
        }
        assert_eq!(fs::read_dir(storage(h.dir.path()).unwrap()).unwrap().count(), 0);
    }
    #[test]
    fn a_late_result_stays_with_the_project_that_asked() {
        let h = home();
        let desk = Desk::default();
        assert!(h.go(&desk, "watch", json!({}), &json!({})).is_err(), "an unsaved project owns nothing");
        let a = h.save("A", &Value::Null);
        let job = h.add(&desk, &a, found).unwrap();
        // B opens while the job for A is still running.
        let next = h.phase.production_request("new", json!({})).unwrap();
        h.phase.production_request("activate", json!({"open":next["open"]})).unwrap();
        let b = h.save("B", &next["open"]);
        until(|| read(&h.folder(&job)).unwrap().status == Status::Done);
        assert_eq!(h.go(&desk, "watch", json!({}), &b).unwrap()["jobs"], json!([]));
        assert!(h.go(&desk, "watch", json!({}), &a).is_err());
        for action in ["cancel", "retry", "save"] {
            assert!(h.go(&desk, action, json!({"id":job["id"],"index":0}), &b).is_err());
        }
        let back = h.phase.production_request("open", json!({"id":a["id"]})).unwrap();
        h.phase.production_request("activate", json!({"open":back["open"],"id":a["id"]})).unwrap();
        let list = h.go(&desk, "watch", json!({}), &json!({"id":a["id"],"open":back["open"]})).unwrap();
        assert_eq!(list["jobs"][0]["result"]["cuts"][0]["time"], 2.0);
        assert!(!fs::read_to_string(h.folder(&job).join(RECORD)).unwrap().contains("clip.mp4\",\"path"));
    }
    #[test]
    fn results_survive_a_restart_and_an_unfinished_job_runs_again_in_a_new_folder() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let done = h.add(&Desk::default(), &project, found).unwrap();
        until(|| read(&h.folder(&done)).unwrap().status == Status::Done);
        let first = Desk::default();
        let job = h.add(&first, &project, waits).unwrap();
        let folder = h.folder(&job);
        until(|| folder.join("work/part.bin").exists());
        // A second Studio sees a job that is still being worked on, and must not take it.
        let second = Desk::default();
        let seen = h.go(&second, "watch", json!({}), &project).unwrap()["jobs"].clone();
        assert_eq!((seen.as_array().unwrap().len(), &seen[0]["id"], &seen[0]["elsewhere"], &seen[1]["elsewhere"]), (2, &job["id"], &json!(true), &json!(false)));
        for action in ["cancel", "retry", "remove"] {
            assert_eq!(h.go(&second, action, json!({"id":job["id"]}), &project).unwrap_err(), ELSEWHERE);
        }
        assert!(folder.join("work/part.bin").exists());
        // Studio ends without a word: the lock goes, the record still says running.
        first.0.lock().unwrap().jobs.iter_mut().for_each(|j| j.hold = None);
        let again = Desk::default();
        let list = h.go(&again, "watch", json!({}), &project).unwrap();
        assert_eq!(list["jobs"][0]["status"], "interrupted");
        assert_eq!(list["jobs"][1]["result"]["cuts"].as_array().unwrap().len(), 1);
        assert!(!folder.join("work").exists());
        let next = h.go(&again, "retry", json!({"id":job["id"]}), &project).unwrap();
        assert_ne!(next["id"], job["id"]);
        assert!(h.folder(&next).join("work").exists());
        first.0.lock().unwrap().jobs.iter().for_each(|j| j.stop.store(true, Ordering::Release));
    }
    #[test]
    fn the_queue_is_short_repeats_are_one_job_and_cancel_leaves_nothing() {
        let h = home();
        let desk = Desk::default();
        let project = h.save("A", &Value::Null);
        let one = h.add(&desk, &project, waits).unwrap();
        assert_eq!(h.add(&desk, &project, waits).unwrap()["id"], one["id"]);
        let mut last = Value::Null;
        for i in 0..MAX_WAITING - 1 {
            let mut media = h.media.clone();
            media["id"] = json!(format!("asset-{}", i + 2));
            let ask = asked(h.dir.path(), &json!({"tool":"shots","media":media}), &Origin::default()).unwrap();
            last = desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, waits).unwrap();
        }
        let mut media = h.media.clone();
        media["id"] = json!("one-more");
        let ask = asked(h.dir.path(), &json!({"tool":"shots","media":media}), &Origin::default()).unwrap();
        assert!(desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, waits).is_err());
        assert_eq!(h.go(&desk, "cancel", json!({"id":last["id"]}), &project).unwrap()["status"], "cancelled");
        assert!(!h.folder(&last).join("work").exists());
        until(|| h.folder(&one).join("work/part.bin").exists());
        h.go(&desk, "cancel", json!({"id":one["id"]}), &project).unwrap();
        until(|| read(&h.folder(&one)).unwrap().status == Status::Cancelled);
        // The durable status is saved first. Observe completion of settle()
        // through the same lock as the caller before inspecting the files.
        let settled = desk.0.lock().unwrap();
        assert!(!h.folder(&one).join("work").exists());
        drop(settled);
        desk.0.lock().unwrap().jobs.iter().for_each(|j| j.stop.store(true, Ordering::Release));
        until(|| !desk.0.lock().unwrap().working);
    }
    #[test]
    fn a_source_that_changes_during_the_job_gives_no_result() {
        fn swaps(root: &Path, a: &Path, b: &Tool, c: &Value, d: &AtomicBool, e: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            fs::write(root.join("clip.mp4"), b"\0\0\0 another take, longer").unwrap();
            found(root, a, b, c, d, e)
        }
        let h = home();
        let desk = Desk::default();
        let project = h.save("A", &Value::Null);
        let job = h.add(&desk, &project, swaps).unwrap();
        until(|| read(&h.folder(&job)).unwrap().status == Status::Failed);
        let record = read(&h.folder(&job)).unwrap();
        assert!(record.result.is_null() && record.error.unwrap().contains("changed"));
    }

    fn transcript(folder: &Path) {
        let t = json!({"duration":9.0,"language":"en","model":"small","words":[{"text":"Hello","start":0.0,"end":0.5,"confidence":0.9},
            {"text":"there","start":0.6,"end":0.9,"confidence":0.9}],"segments":[{"words":[0,2]}],"uncertain_times":[],"missed":[],"noisy":[]});
        fs::write(folder.join("work/transcript.json"), t.to_string()).unwrap();
    }
    fn hears(_: &Path, folder: &Path, _: &Tool, _: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        transcript(folder);
        (Ok(json!({"warnings":[]})), Used::default())
    }
    /// Finishes one part, then waits. A continued job hears the rest at once.
    fn slow(_: &Path, folder: &Path, _: &Tool, settings: &Value, stop: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        assert!(settings["file"].is_null() && settings["source"].is_string());
        if let Some(earlier) = settings["resume_from"].as_str() {
            assert!(Path::new(earlier).join("parts/00000.json").is_file());
            transcript(folder);
            return (Ok(json!({"warnings":[]})), Used::default());
        }
        fs::create_dir(folder.join("work/parts")).unwrap();
        fs::write(folder.join("work/parts/00000.json"), "{}").unwrap();
        while !stop.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(10)); }
        (Err(Stopped::Cancelled), Used::default())
    }
    fn listen(h: &Home, desk: &Desk, project: &Value, play: Play) -> Value {
        let ask = asked(h.dir.path(), &json!({"tool":"words","media":h.media,"settings":{"track":0}}), &Origin::default()).unwrap();
        desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, play).unwrap()
    }
    #[test]
    fn corrected_words_are_kept_and_the_list_stays_small() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let desk = Desk::default();
        let job = listen(&h, &desk, &project, hears);
        until(|| read(&h.folder(&job)).unwrap().status == Status::Done);
        let list = h.go(&desk, "watch", json!({}), &project).unwrap();
        assert_eq!(list["jobs"][0]["result"], json!({"duration":9.0,"count":2,"edited":0}));
        assert!(!h.folder(&job).join("work").exists());
        let edits = json!({"fix":{"0":"Hallo"},"add":[]});
        assert_eq!(fix(&h, &desk, &project, &job, 0, "Hallo").unwrap()["edits"], edits);
        assert!(fix(&h, &desk, &project, &job, 9, "x").is_err());
        // They are there after a restart, and not lost among many later jobs.
        let again = Desk::default();
        let all = h.go(&again, "words", json!({"id":job["id"]}), &project).unwrap();
        assert_eq!((&all["words"][0][0], &all["edits"]), (&json!("Hello"), &edits));
        {
            let mut shelf = again.shelf(h.dir.path()).unwrap();
            let one = read(&h.folder(&job)).unwrap();
            for _ in 0..MAX_KEPT + 5 {
                let other = Record { tool: "shots".into(), id: Uuid::new_v4().to_string(), ..one.clone() };
                shelf.jobs.push(Job::new(other, h.dir.path().join("none"), None));
            }
            shelf.trim();
        }
        assert!(h.go(&again, "words", json!({"id":job["id"]}), &project).is_ok());
        assert!(h.go(&again, "words", json!({"id":"x"}), &project).is_err());
    }
    fn fix(h: &Home, desk: &Desk, project: &Value, job: &Value, word: usize, text: &str) -> StudioResult<Value> {
        h.go(desk, "correct", json!({"id":job["id"],"change":{"word":word,"text":text}}), project)
    }
    /// Reads the record without leave to replace it, as a scanner or a backup does.
    fn reader(folder: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        File::options().read(true).share_mode(3).open(folder.join(RECORD)).unwrap()
    }
    #[test]
    fn two_studios_keep_each_others_corrections() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let (one, two) = (Desk::default(), Desk::default());
        let job = listen(&h, &one, &project, hears);
        until(|| read(&h.folder(&job)).unwrap().status == Status::Done);
        let open = |d: &Desk| h.go(d, "words", json!({"id":job["id"]}), &project).unwrap()["edits"].clone();
        assert!(open(&one).is_null() && open(&two).is_null());
        fix(&h, &one, &project, &job, 0, "Hallo").unwrap();
        let both = json!({"fix":{"0":"Hallo","1":"you"},"add":[]});
        assert_eq!(fix(&h, &two, &project, &job, 1, "you").unwrap()["edits"], both);
        assert_eq!(read(&h.folder(&job)).unwrap().edits, both);
        assert_eq!(open(&one), both, "the first one sees it when it looks again");
        // At the same moment, many times.
        std::thread::scope(|s| for (d, w) in [(&one, 0), (&two, 1)] {
            let (h, project, job) = (&h, &project, &job);
            s.spawn(move || for n in 0..15 { fix(h, d, project, job, w, &format!("take {n}")).unwrap(); });
        });
        assert_eq!(read(&h.folder(&job)).unwrap().edits["fix"], json!({"0":"take 14","1":"take 14"}));
    }
    #[test]
    fn a_program_that_reads_the_record_for_a_moment_loses_nothing() {
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        let job = listen(&h, &desk, &project, hears);
        let folder = h.folder(&job);
        until(|| read(&folder).unwrap().status == Status::Done);
        let held = reader(&folder);
        let brief = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(600)); drop(held); });
        fix(&h, &desk, &project, &job, 0, "Hallo").unwrap();
        brief.join().unwrap();
        assert_eq!(read(&folder).unwrap().edits["fix"]["0"], "Hallo");
        // One that does not let go is named, and what was saved before stays.
        let held = reader(&folder);
        let why = fix(&h, &desk, &project, &job, 1, "you").unwrap_err();
        assert!(why.contains("Another program") && !why.contains("free space"), "{why}");
        drop(held);
        assert_eq!(h.go(&desk, "words", json!({"id":job["id"]}), &project).unwrap()["edits"]["fix"], json!({"0":"Hallo"}));
        assert!(fs::read_dir(&folder).unwrap().flatten().all(|f| !f.file_name().to_str().unwrap().ends_with(".tmp")));
    }
    #[test]
    fn a_job_starts_while_another_program_reads_its_record() {
        fn both(a: &Path, b: &Path, tool: &Tool, c: &Value, d: &AtomicBool, e: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            if tool.id == speech::TOOL { hears(a, b, tool, c, d, e) } else { waits(a, b, tool, c, d, e) }
        }
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        // The first one keeps the thread busy, so the second is still waiting when it is read.
        let first = h.add(&desk, &project, both).unwrap();
        until(|| state(&desk, &first) == Status::Running);
        let job = listen(&h, &desk, &project, both);
        let held = reader(&h.folder(&job));
        h.go(&desk, "cancel", json!({"id":first["id"]}), &project).unwrap();
        until(|| !state(&desk, &job).open());
        assert_eq!(state(&desk, &job), Status::Done, "{:?}", h.go(&desk, "watch", json!({}), &project));
        drop(held);
        h.go(&desk, "watch", json!({}), &project).unwrap();
        assert_eq!(read(&h.folder(&job)).unwrap().status, Status::Done);
    }
    #[test]
    fn an_interrupted_job_that_heard_words_goes_on_where_it_stopped() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let first = Desk::default();
        let job = listen(&h, &first, &project, slow);
        let part = h.folder(&job).join("work/parts/00000.json");
        until(|| part.exists());
        first.0.lock().unwrap().jobs.iter_mut().for_each(|j| j.hold = None);
        let again = Desk::default();
        let seen = h.go(&again, "watch", json!({}), &project).unwrap()["jobs"][0].clone();
        assert_eq!((&seen["status"], &seen["resumable"]), (&json!("interrupted"), &json!(true)));
        assert!(part.exists());
        // The real request path decides what to continue. Only the program is a stand-in.
        let next = {
            let mut shelf = again.shelf(h.dir.path()).unwrap();
            let j = shelf.job(&job["id"], project["id"].as_str().unwrap()).unwrap();
            assert!(j.resumable());
            let mut ask = asked(h.dir.path(), &json!({"tool":"words","media":h.media,"settings":{"track":0}}), &Origin::default()).unwrap();
            ask.from = Some(j.record.id.clone());
            ask
        };
        let next = again.add(h.dir.path(), project["id"].as_str().unwrap(), next, slow).unwrap();
        until(|| read(&h.folder(&next)).unwrap().status == Status::Done);
        until(|| !part.exists());
        assert_ne!(next["id"], job["id"]);
        // Cancelling means the person does not want it, so nothing is kept.
        let ask = asked(h.dir.path(), &json!({"tool":"words","media":h.media,"settings":{"track":0},"again":true}), &Origin::default()).unwrap();
        let third = again.add(h.dir.path(), project["id"].as_str().unwrap(), ask, slow).unwrap();
        let part = h.folder(&third).join("work/parts/00000.json");
        until(|| part.exists());
        h.go(&again, "cancel", json!({"id":third["id"]}), &project).unwrap();
        until(|| !part.exists());
        first.0.lock().unwrap().jobs.iter().for_each(|j| j.stop.store(true, Ordering::Release));
    }

    fn seen(h: &Home, desk: &Desk, project: &Value) -> Value { h.go(desk, "watch", json!({}), project).unwrap() }
    fn heard(h: &Home, desk: &Desk, project: &Value, job: &Value) -> Value { h.go(desk, "words", json!({"id":job["id"]}), project).unwrap() }
    /// A finished job that heard words.
    fn spoken(h: &Home, desk: &Desk, project: &Value, play: Play) -> Value {
        let job = listen(h, desk, project, play);
        until(|| read(&h.folder(&job)).is_some_and(|r| r.status == Status::Done));
        job
    }
    /// The same request with "Listen again".
    fn once_more(h: &Home, desk: &Desk, project: &Value, play: Play) -> Value {
        let ask = asked(h.dir.path(), &json!({"tool":"words","media":h.media,"settings":{"track":0},"again":true}), &Origin::default()).unwrap();
        let job = desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, play).unwrap();
        until(|| read(&h.folder(&job)).is_some_and(|r| !r.status.open()));
        job
    }
    fn copy(h: &Home, title: &str) -> Value {
        let saved = h.phase.production_request("save", json!({"title":title,"edit":{},"copy":true})).unwrap();
        json!({"id":saved["id"],"open":null})
    }
    /// Nobody can read the record, as while a program copies it.
    fn shut(folder: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        File::options().read(true).share_mode(0).open(folder.join(RECORD)).unwrap()
    }
    fn folders(h: &Home) -> Vec<String> {
        fs::read_dir(storage(h.dir.path()).unwrap()).unwrap().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().into_string().unwrap()).collect()
    }
    /// Hears when it is told to go on.
    fn later(_: &Path, folder: &Path, _: &Tool, _: &Value, stop: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        fs::write(folder.join("work/part.bin"), "half").unwrap();
        while !stop.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(5)); }
        transcript(folder);
        (Ok(json!({"warnings":[]})), Used::default())
    }
    #[test]
    fn two_studios_on_one_project_listen_once_and_see_the_same_words() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let (one, two) = (Desk::default(), Desk::default());
        // Both have looked before there was anything.
        assert_eq!((&seen(&h, &one, &project)["jobs"], &seen(&h, &two, &project)["jobs"]), (&json!([]), &json!([])));
        let job = listen(&h, &one, &project, later);
        until(|| h.folder(&job).join("work/part.bin").exists());
        let there = seen(&h, &two, &project)["jobs"][0].clone();
        assert_eq!((&there["id"], &there["elsewhere"], &there["status"]), (&job["id"], &json!(true), &json!("running")));
        let same = listen(&h, &two, &project, hears);
        assert_eq!((&same["id"], &same["elsewhere"]), (&job["id"], &json!(true)));
        assert!(h.go(&two, "words", json!({"id":job["id"]}), &project).is_err());
        go_on(&one);
        until(|| seen(&h, &two, &project)["jobs"][0]["status"] == "done");
        let done = seen(&h, &two, &project)["jobs"].clone();
        assert_eq!((done.as_array().unwrap().len(), &done[0]["elsewhere"]), (1, &json!(false)));
        // The words are there, so a click gets them and nothing listens again.
        assert_eq!(listen(&h, &two, &project, finds_nothing)["id"], job["id"]);
        fix(&h, &two, &project, &job, 0, "Hallo").unwrap();
        assert_eq!(heard(&h, &one, &project, &job)["edits"]["fix"], json!({"0":"Hallo"}));
        assert_eq!(folders(&h), [job["id"].as_str().unwrap()]);
        // Another sound track, another language, and "Listen again" are something else.
        for settings in [json!({"track":1}), json!({"track":0,"language":"de"})] {
            let ask = asked(h.dir.path(), &json!({"tool":"words","media":h.media,"settings":settings}), &Origin::default()).unwrap();
            let other = two.add(h.dir.path(), project["id"].as_str().unwrap(), ask, hears).unwrap();
            assert_ne!(other["id"], job["id"]);
            until(|| !state(&two, &other).open());
        }
        assert_ne!(once_more(&h, &two, &project, hears)["id"], job["id"]);
    }
    #[test]
    fn a_click_in_three_studios_at_the_same_moment_makes_one_job() {
        for _ in 0..4 {
            let h = home();
            let project = h.save("A", &Value::Null);
            let desks = [Desk::default(), Desk::default(), Desk::default()];
            desks.iter().for_each(|d| assert_eq!(seen(&h, d, &project)["jobs"], json!([])));
            let ids: Vec<Value> = std::thread::scope(|s| {
                let all: Vec<_> = desks.iter().map(|d| s.spawn(|| listen(&h, d, &project, hears)["id"].clone())).collect();
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            assert_eq!((&ids[1], &ids[2]), (&ids[0], &ids[0]));
            assert_eq!(folders(&h).len(), 1);
            until(|| desks.iter().all(|d| !d.0.lock().unwrap().working));
        }
    }
    #[test]
    fn a_pc_that_stands_still_does_not_use_up_the_wait() {
        let mut looks = 0;
        let got = again(Duration::from_millis(600), || {
            looks += 1;
            if looks == 3 { return Ok(looks); }
            std::thread::sleep(Duration::from_millis(900));
            Err((true, HELD.into()))
        });
        assert_eq!(got, Ok(3));
        // What stays in the way is still named, and a list the page waits on is looked at once.
        let count = |wait: Duration, later: bool| {
            let mut looks = 0;
            assert_eq!(again(wait, || { looks += 1; Err::<(), _>((later, HELD.into())) }).unwrap_err(), HELD);
            looks
        };
        assert_eq!((count(Duration::ZERO, true), count(PATIENCE, false)), (1, 1));
        assert!((2..=5).contains(&count(Duration::from_millis(200), true)));
    }
    #[test]
    fn a_record_in_use_is_neither_missing_nor_heard_again() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let first = Desk::default();
        let job = spoken(&h, &first, &project, hears);
        fix(&h, &first, &project, &job, 0, "Hallo").unwrap();
        let folder = h.folder(&job);
        let held = shut(&folder);
        let desk = Desk::default();
        let list = seen(&h, &desk, &project);
        assert_eq!((&list["jobs"], &list["held"], &list["lost"]["count"]), (&json!([]), &json!(1), &json!(0)));
        let click = |desk: &Desk| h.go(desk, "start", json!({"tool":"words","media":h.media,"settings":{"track":0}}), &project);
        assert_eq!(click(&desk).unwrap_err(), HELD);
        h.go(&desk, "remove-lost", json!({}), &project).unwrap();
        // For a moment only: the same click waits and gets the words.
        let brief = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(700)); drop(held); });
        assert_eq!(click(&desk).unwrap()["id"], job["id"]);
        brief.join().unwrap();
        let list = seen(&h, &desk, &project);
        assert_eq!((&list["held"], &list["jobs"][0]["result"]["edited"]), (&json!(0), &json!(1)));
        // Words that are listed are never shown without what cannot be read now.
        let held = shut(&folder);
        assert_eq!(h.go(&desk, "words", json!({"id":job["id"]}), &project).unwrap_err(), IN_USE);
        assert_eq!(fix(&h, &desk, &project, &job, 1, "you").unwrap_err(), IN_USE);
        // Something that never lets go does not stop all work, and is not offered for removal.
        let late = Desk::default();
        assert_eq!(seen(&h, &late, &project)["held"], 1);
        let long = Instant::now().checked_sub(STUCK).unwrap();
        late.0.lock().unwrap().held.values_mut().for_each(|since| *since = long);
        let list = seen(&h, &late, &project);
        assert_eq!((&list["held"], &list["closed"], &list["lost"]["count"]), (&json!(0), &json!(1), &json!(0)));
        let other = spoken(&h, &late, &project, hears);
        assert_ne!(other["id"], job["id"]);
        drop(held);
        // And the corrections in it arrive in the newer words as soon as it can be read.
        assert_eq!(heard(&h, &late, &project, &other)["edits"]["fix"], json!({"0":"Hallo"}));
        assert_eq!(seen(&h, &late, &project)["closed"], 0);
    }
    #[test]
    fn a_damaged_record_is_not_a_leftover_and_a_restored_copy_reappears() {
        let h = home();
        let project = h.save("Voices", &Value::Null);
        let first = Desk::default();
        let job = spoken(&h, &first, &project, hears);
        fix(&h, &first, &project, &job, 0, "Hallo").unwrap();
        let file = h.folder(&job).join(RECORD);
        let saved = fs::read(&file).unwrap();
        for broken in [vec![0; saved.len()], saved[..saved.len() / 2].to_vec(), b"{".to_vec()] {
            fs::write(&file, &broken).unwrap();
            let desk = Desk::default();
            let list = seen(&h, &desk, &project);
            assert_eq!((&list["closed"], &list["lost"]["count"]), (&json!(1), &json!(0)));
            h.go(&desk, "remove-lost", json!({}), &project).unwrap();
            assert_eq!(fs::read(&file).unwrap(), broken);
            fs::write(&file, &saved).unwrap();
            until(|| seen(&h, &desk, &project)["closed"] == 0);
            assert_eq!(heard(&h, &desk, &project, &job)["edits"]["fix"], json!({"0":"Hallo"}));
        }
    }
    #[test]
    fn a_record_that_windows_does_not_open_is_never_a_leftover() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let job = spoken(&h, &Desk::default(), &project, hears);
        fix(&h, &Desk::default(), &project, &job, 0, "Hallo").unwrap();
        // Classify an explicit Windows PermissionDenied error. Then hold a
        // temporary file lock through the actual list and removal operations.
        let folder = h.folder(&job);
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(matches!(read_record(&folder, Err(denied)), Found::Held));
        let locked = shut(&folder);
        let desk = Desk::default();
        assert_eq!(seen(&h, &desk, &project)["held"], 1);
        let long = Instant::now().checked_sub(STUCK).unwrap();
        desk.0.lock().unwrap().held.values_mut().for_each(|since| *since = long);
        let list = seen(&h, &desk, &project);
        let removed = h.go(&desk, "remove-lost", json!({}), &project);
        drop(locked);
        assert_eq!((&list["held"], &list["closed"], &list["lost"]["count"]), (&json!(0), &json!(1), &json!(0)), "it can hold corrections, so it is not offered for removal");
        removed.unwrap();
        assert_eq!(heard(&h, &desk, &project, &job)["edits"]["fix"], json!({"0":"Hallo"}));
    }
    #[test]
    fn the_same_file_under_a_new_id_has_the_same_words() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let desk = Desk::default();
        let job = spoken(&h, &desk, &project, hears);
        fix(&h, &desk, &project, &job, 0, "Hallo").unwrap();
        // A clip that was pasted into another timeline. Its file has another ID there.
        let start = |media: &Value, again: bool, play: Play| {
            let ask = asked(h.dir.path(), &json!({"tool":"words","media":media,"settings":{"track":0},"again":again}), &Origin::default()).unwrap();
            let job = desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, play).unwrap();
            until(|| read(&h.folder(&job)).is_some_and(|r| r.status == Status::Done));
            job
        };
        let mut pasted = h.media.clone();
        pasted["id"] = json!("asset-2");
        assert_eq!(start(&pasted, false, hears)["id"], job["id"], "nothing listens again");
        // Listened to again there, the correction goes along. Neither ID is lost.
        let second = start(&pasted, true, hears);
        assert_ne!(second["id"], job["id"]);
        assert_eq!(heard(&h, &desk, &project, &second)["edits"]["fix"], json!({"0":"Hallo"}));
        // Another microphone of the same take: another name, but the same size and time.
        let (one, two) = (h.dir.path().join("clip.mp4"), h.dir.path().join("guest.mp4"));
        let other = link(&two, "asset-3");
        let time = fs::metadata(&one).unwrap().modified().unwrap();
        File::options().write(true).open(&two).unwrap().set_modified(time).unwrap();
        assert_eq!(fs::metadata(&two).unwrap().len(), fs::metadata(&one).unwrap().len());
        let third = start(&other, false, hears);
        assert!(third["id"] != job["id"] && third["id"] != second["id"], "it is not the same recording");
        assert!(heard(&h, &desk, &project, &third)["edits"].is_null());
        // Cuts are still for one clip.
        let cuts = |media: &Value| h.go(&desk, "start", json!({"tool":"shots","media":media}), &project).unwrap()["id"].clone();
        assert_ne!(cuts(&h.media), cuts(&pasted));
    }
    #[test]
    fn pages_from_before_can_still_correct() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let desk = Desk::default();
        let job = spoken(&h, &desk, &project, hears);
        let send = |edits: Value| h.go(&desk, "correct", json!({"id":job["id"],"edits":edits}), &project);
        let answer = send(json!({"fix":{"0":"Hallo"},"add":[]})).unwrap();
        assert_eq!((&answer["id"], &answer["result"]["edited"]), (&job["id"], &json!(1)), "they read the job back");
        send(json!({"fix":{"1":"you"},"add":[]})).unwrap();
        assert_eq!(heard(&h, &Desk::default(), &project, &job)["edits"], json!({"fix":{"1":"you"},"add":[],"former":{"0":["Hallo"]}}));
        assert!(send(json!({"fix":{"9":"x"},"add":[]})).is_err());
        assert!(send(json!({"fix":{"0":"x".repeat(10_001)},"add":[]})).is_err());
        // What such a page got is what it sends back.
        let edits = heard(&h, &desk, &project, &job)["edits"].clone();
        send(edits.clone()).unwrap();
        assert_eq!(heard(&h, &desk, &project, &job)["edits"], edits);
    }
    #[test]
    fn a_folder_that_is_being_made_is_left_alone() {
        use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
        let h = home();
        let project = h.save("A", &Value::Null);
        let desk = Desk::default();
        let hour = std::time::SystemTime::now() - Duration::from_secs(3600);
        let make = |inside: &str| {
            let folder = storage(h.dir.path()).unwrap().join(Uuid::new_v4().to_string());
            fs::create_dir_all(folder.join(inside)).unwrap();
            folder
        };
        let age = |folder: &Path| File::options().access_mode(0x100).custom_flags(0x0200_0000).open(folder).unwrap().set_times(fs::FileTimes::new().set_created(hour)).unwrap();
        let folder = make("");
        assert_eq!(seen(&h, &desk, &project)["lost"]["count"], 0);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "a lock here would stop the Studio that makes it");
        // Studio's other processing works here too. Its folder stays empty for as long as it thinks.
        age(&folder);
        for file in [None, Some("master.wav")] {
            if let Some(name) = file { fs::write(folder.join(name), b"sound").unwrap(); }
            for desk in [&desk, &Desk::default()] {
                assert_eq!(seen(&h, desk, &project)["lost"]["count"], 0, "{file:?}");
                h.go(desk, "remove-lost", json!({}), &project).unwrap();
                assert_eq!(fs::read_dir(&folder).unwrap().count(), file.iter().count());
            }
        }
        // It never got further, or something still works in it.
        let folder = make("work");
        age(&folder);
        let hold = claim(&folder).unwrap();
        assert_eq!(seen(&h, &desk, &project)["lost"]["count"], 0);
        drop(hold);
        assert_eq!(seen(&h, &desk, &project)["lost"]["count"], 1);
        h.go(&desk, "remove-lost", json!({}), &project).unwrap();
        assert!(!folder.exists() && seen(&h, &desk, &project)["lost"]["count"] == 0);
        // What another Studio took away is not listed any longer.
        let (one, job) = made(&h, &project);
        assert_eq!(seen(&h, &desk, &project)["jobs"][0]["id"], job["id"]);
        h.go(&desk, "remove", json!({"id":job["id"]}), &project).unwrap();
        assert_eq!(seen(&h, &one, &project)["jobs"], json!([]));
        // Nothing is written that could not be read again.
        let job = spoken(&h, &desk, &project, hears);
        let mut record = read(&h.folder(&job)).unwrap();
        record.error = Some("x".repeat(LARGEST));
        assert!(store(&h.folder(&job), &record, Duration::ZERO).is_err() && read(&h.folder(&job)).unwrap().error.is_none());
    }
    #[test]
    fn a_copy_starts_with_the_words_and_what_was_corrected_in_them() {
        let h = home();
        let desk = Desk::default();
        let a = h.save("A", &Value::Null);
        let job = spoken(&h, &desk, &a, hears);
        fix(&h, &desk, &a, &job, 0, "Hallo").unwrap();
        let b = copy(&h, "B");
        let list = seen(&h, &desk, &b)["jobs"].clone();
        assert_eq!((list.as_array().unwrap().len(), &list[0]["status"], &list[0]["result"]["edited"]), (1, &json!("done"), &json!(1)));
        assert_ne!(list[0]["id"], job["id"]);
        assert_eq!(listen(&h, &desk, &b, finds_nothing)["id"], list[0]["id"], "nothing listens again");
        // From now on each has its own.
        fix(&h, &desk, &b, &list[0], 1, "you").unwrap();
        assert_eq!(read(&h.folder(&job)).unwrap().edits["fix"], json!({"0":"Hallo"}));
        assert_eq!(heard(&h, &desk, &b, &list[0])["edits"]["fix"], json!({"0":"Hallo","1":"you"}));
        assert!(h.go(&desk, "words", json!({"id":job["id"]}), &b).is_err());
        // A copy of the copy, opened by two Studios at once. One set of words, once.
        let c = copy(&h, "C");
        let desks = [Desk::default(), Desk::default()];
        std::thread::scope(|s| desks.iter().for_each(|d| { s.spawn(|| seen(&h, d, &c)); }));
        for d in &desks {
            let list = seen(&h, d, &c)["jobs"].clone();
            assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
            assert_eq!(heard(&h, d, &c, &list[0])["edits"]["fix"], json!({"0":"Hallo","1":"you"}));
        }
        assert!(folders(&h).len() == 3 && folders(&h).iter().all(|n| Uuid::parse_str(n).is_ok()));
        // Words that were heard after the copy was made belong to the project that asked.
        let back = h.phase.production_request("open", json!({"id":a["id"]})).unwrap();
        h.phase.production_request("activate", json!({"open":back["open"],"id":a["id"]})).unwrap();
        let a = json!({"id":a["id"],"open":back["open"]});
        std::thread::sleep(Duration::from_millis(5));
        once_more(&h, &desk, &a, hears);
        let next = h.phase.production_request("open", json!({"id":b["id"]})).unwrap();
        h.phase.production_request("activate", json!({"open":next["open"],"id":b["id"]})).unwrap();
        let b = json!({"id":b["id"],"open":next["open"]});
        assert_eq!(seen(&h, &desk, &b)["jobs"].as_array().unwrap().len(), 1);
        // A project that is not a copy has none.
        let next = h.phase.production_request("new", json!({})).unwrap();
        h.phase.production_request("activate", json!({"open":next["open"]})).unwrap();
        assert_eq!(seen(&h, &desk, &h.save("D", &next["open"]))["jobs"], json!([]));
    }
    #[test]
    fn a_copy_waits_for_words_that_are_in_use_instead_of_listening_again() {
        let h = home();
        let desk = Desk::default();
        let a = h.save("A", &Value::Null);
        let job = spoken(&h, &desk, &a, hears);
        // Several listenings, so that what one took over from the other is known in the copy too.
        fix(&h, &desk, &a, &job, 0, "Hallo").unwrap();
        let second = once_more(&h, &desk, &a, hears);
        assert_eq!(heard(&h, &desk, &a, &second)["kept"], 1);
        h.go(&desk, "correct", json!({"id":second["id"],"change":{"word":0}}), &a).unwrap();
        let b = copy(&h, "B");
        let held = shut(&h.folder(&job));
        let list = seen(&h, &desk, &b);
        assert!(list["held"] == 1 && list["jobs"].as_array().unwrap().len() < 2, "{list}");
        let click = || h.go(&desk, "start", json!({"tool":"words","media":h.media,"settings":{"track":0}}), &b);
        assert_eq!(click().unwrap_err(), HELD);
        drop(held);
        let list = seen(&h, &desk, &b);
        assert_eq!((&list["held"], list["jobs"].as_array().unwrap().len()), (&json!(0), 2));
        // Taken back in the newer words of the first project. It does not come back here.
        let all = heard(&h, &desk, &b, &list["jobs"][0]);
        assert_eq!((all["edits"]["fix"].as_object().map_or(0, |f| f.len()), &all["kept"]), (0, &json!(0)), "{all}");
        assert_eq!(click().unwrap()["id"], list["jobs"][0]["id"]);
    }
    #[test]
    fn corrections_go_with_the_recording_into_newer_words() {
        fn others(_: &Path, folder: &Path, _: &Tool, _: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            let t = json!({"duration":9.0,"language":"en","model":"small","words":[{"text":"Nothing","start":4.0,"end":4.5,"confidence":0.9}],"segments":[{"words":[0,1]}],"uncertain_times":[],"missed":[],"noisy":[]});
            fs::write(folder.join("work/transcript.json"), t.to_string()).unwrap();
            (Ok(json!({"warnings":[]})), Used::default())
        }
        let h = home();
        let project = h.save("A", &Value::Null);
        let (desk, two) = (Desk::default(), Desk::default());
        let job = spoken(&h, &desk, &project, hears);
        fix(&h, &desk, &project, &job, 0, "Hallo").unwrap();
        // The same name, another file.
        fs::write(h.dir.path().join("clip.mp4"), b"\0\0\0 not really a movie, and longer").unwrap();
        let next = spoken(&h, &desk, &project, hears);
        assert_ne!(next["id"], job["id"]);
        let all = heard(&h, &desk, &project, &next);
        assert_eq!((&all["edits"]["fix"], &all["kept"], &all["lost"]), (&json!({"0":"Hallo"}), &json!(1), &Value::Null));
        assert_eq!(read(&h.folder(&next)).unwrap().edits["fix"], json!({"0":"Hallo"}), "it is on the disk before anything else is changed");
        assert_eq!(heard(&h, &desk, &project, &next)["kept"], 0, "it is said once");
        assert_eq!(seen(&h, &desk, &project)["jobs"][0]["result"]["edited"], 1);
        // Another Studio still works with the older words. Both ways in find that too.
        fix(&h, &two, &project, &job, 1, "you").unwrap();
        assert_eq!(heard(&h, &desk, &project, &next)["edits"]["fix"], json!({"0":"Hallo","1":"you"}));
        fix(&h, &two, &project, &job, 1, "ya").unwrap();
        assert_eq!(fix(&h, &desk, &project, &next, 0, "Hey").unwrap()["edits"]["fix"], json!({"0":"Hey","1":"ya"}));
        // A recording in which nobody says that any more.
        fs::write(h.dir.path().join("clip.mp4"), b"\0\0\0 cut").unwrap();
        let last = spoken(&h, &desk, &project, others);
        let all = heard(&h, &desk, &project, &last);
        assert_eq!((&all["edits"]["fix"], &all["lost"]), (&json!({}), &json!([[0.0,"Hello","Hey"],[0.6,"there","ya"]])));
        let answer = h.go(&desk, "correct", json!({"id":last["id"],"change":{"seen":true}}), &project).unwrap();
        assert!(answer["lost"].is_null() && heard(&h, &Desk::default(), &project, &last)["lost"].is_null());
    }

    /// Two versions, the second still being written. Ends when it is told to.
    fn makes(_: &Path, folder: &Path, _: &Tool, _: &Value, stop: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        half(folder);
        while !stop.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(5)); }
        (Err(Stopped::Cancelled), Used::default())
    }
    fn half(folder: &Path) {
        fs::write(folder.join("files/Film_delivery_v01.json"), r#"{"path":"C:/Users/Jo"}"#).unwrap();
        fs::write(folder.join("files/Film_vertical_v01.logiccut-part.mp4"), b"half").unwrap();
        fs::write(folder.join("files/Film_square_v01.mp4"), b"an hour of encoding").unwrap();
    }
    fn complete(_: &Path, folder: &Path, _: &Tool, _: &Value, stop: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        half(folder);
        while !stop.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(5)); }
        let answer = json!({"files":[{"target":"square","file":"Film_square_v01.mp4","bytes":19,"sha256":"ab","path":"C:/Users/Jo/x.mp4","checked":{}}],"failed":[]});
        fs::write(folder.join("work/receipt.json"), answer.to_string()).unwrap();
        (Ok(answer), Used::default())
    }
    fn versions(h: &Home, desk: &Desk, project: &Value, play: Play) -> Value {
        let source = handoff::linked(&h.media).unwrap();
        let ask = Request { tool: tools::find("versions").unwrap(), source, subject: "export-1".into(),
            about: About { title: "Film".into(), video: true, audio: true, ..About::default() }, asked: json!({"places":["square","vertical"],"framing":"fit"}), from: None, again: false };
        desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, play).unwrap()
    }
    fn state(desk: &Desk, job: &Value) -> Status {
        desk.0.lock().unwrap().jobs.iter().find(|j| json!(j.record.id) == job["id"]).unwrap().record.status
    }
    fn go_on(desk: &Desk) { desk.0.lock().unwrap().jobs.iter().for_each(|j| j.stop.store(true, Ordering::Release)); }
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder.join("files")).into_iter().flatten().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
    /// Another Studio finishing at the worst moment: what to write, and where.
    static BETWEEN: Mutex<Option<(PathBuf, Vec<u8>)>> = Mutex::new(None);
    pub(super) fn between(folder: &Path) {
        let mut plan = BETWEEN.lock().unwrap();
        if plan.as_ref().is_some_and(|p| p.0 == folder) {
            let (at, bytes) = plan.take().unwrap();
            fs::write(at.join(RECORD), bytes).unwrap();
        }
    }
    /// A job that finished, seen by this desk.
    fn made(h: &Home, project: &Value) -> (Desk, Value) {
        let desk = Desk::default();
        let job = versions(h, &desk, project, complete);
        go_on(&desk);
        until(|| state(&desk, &job) == Status::Done);
        (desk, job)
    }
    /// Copies of a finished job, as another project's or an older history.
    fn history(h: &Home, from: &Value, count: usize, change: impl Fn(&mut Record)) {
        let base = read(&h.folder(from)).unwrap();
        for _ in 0..count {
            let mut r = base.clone();
            r.id = Uuid::new_v4().to_string();
            change(&mut r);
            let folder = storage(h.dir.path()).unwrap().join(&r.id);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join(RECORD), serde_json::to_vec(&r).unwrap()).unwrap();
        }
    }

    #[test]
    fn a_finished_version_survives_a_save_that_failed() {
        use std::os::windows::fs::OpenOptionsExt;
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        let list = |d: &Desk| h.go(d, "watch", json!({}), &project).unwrap()["jobs"].clone();
        let job = versions(&h, &desk, &project, complete);
        let folder = h.folder(&job);
        until(|| folder.join("files/Film_square_v01.mp4").exists());
        // A reader without delete sharing stops the write, as a full drive does.
        let held = File::options().read(true).share_mode(1).open(folder.join(RECORD)).unwrap();
        go_on(&desk);
        until(|| state(&desk, &job) == Status::Done);
        assert_eq!(list(&desk)[0]["unsaved"], true, "the page has to say so");
        assert_eq!(read(&folder).unwrap().status, Status::Running);
        // Studio ends before it could write.
        desk.0.lock().unwrap().jobs.iter_mut().for_each(|j| j.hold = None);
        drop(held);
        let again = list(&Desk::default());
        assert_eq!((&again[0]["status"], &again[0]["result"]["files"][0]["label"]), (&json!("done"), &json!("Square")));
        assert_eq!(names(&folder), ["Film_square_v01.mp4"]);
        // The first one writes it on the next look, if it lives.
        assert_eq!(list(&desk)[0]["unsaved"], false);
        assert!(!folder.join("work").exists());
        assert!(!fs::read_to_string(folder.join(RECORD)).unwrap().contains("Users/Jo"));
    }
    #[test]
    fn a_second_studio_looks_again_once_it_has_the_lock() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let (one, job) = made(&h, &project);
        let folder = h.folder(&job);
        let done = fs::read(folder.join(RECORD)).unwrap();
        // The first look still says running. The job finishes and lets go before the second.
        let mut r = read(&folder).unwrap();
        r.status = Status::Running;
        fs::write(folder.join(RECORD), serde_json::to_vec(&r).unwrap()).unwrap();
        *BETWEEN.lock().unwrap() = Some((folder.clone(), done.clone()));
        let list = h.go(&Desk::default(), "watch", json!({}), &project).unwrap();
        assert!(BETWEEN.lock().unwrap().is_none(), "the order was not tested");
        assert_eq!(list["jobs"][0]["status"], "done");
        assert_eq!(fs::read(folder.join(RECORD)).unwrap(), done);
        assert!(one.file(h.dir.path(), project["id"].as_str().unwrap(), &json!({"id":job["id"],"index":0})).is_ok());
    }
    #[test]
    fn versions_that_were_finished_are_kept_when_the_job_stops() {
        fn breaks(_: &Path, folder: &Path, _: &Tool, _: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            half(folder);
            (Err(Stopped::Failed(run::FULL.into())), Used::default())
        }
        fn swaps(root: &Path, folder: &Path, b: &Tool, c: &Value, d: &AtomicBool, e: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            let answer = breaks(root, folder, b, c, d, e);
            fs::write(root.join("clip.mp4"), b"\0\0\0 another take, longer").unwrap();
            answer
        }
        let h = home();
        let project = h.save("A", &Value::Null);
        let at = |job: &Value| h.go(&Desk::default(), "watch", json!({}), &project).unwrap()["jobs"].as_array().unwrap().iter().find(|j| j["id"] == job["id"]).unwrap().clone();
        // Cancelled, interrupted and failed.
        let desk = Desk::default();
        let job = versions(&h, &desk, &project, makes);
        until(|| h.folder(&job).join("files/Film_square_v01.mp4").exists());
        go_on(&desk);
        until(|| state(&desk, &job) == Status::Cancelled);
        let first = Desk::default();
        let cut = versions(&h, &first, &project, makes);
        until(|| h.folder(&cut).join("files/Film_square_v01.mp4").exists());
        first.0.lock().unwrap().jobs.iter_mut().for_each(|j| j.hold = None);
        let desk = Desk::default();
        assert_eq!(h.go(&desk, "watch", json!({}), &project).unwrap()["jobs"][0]["status"], "interrupted");
        let full = versions(&h, &desk, &project, breaks);
        until(|| state(&desk, &full) == Status::Failed);
        for job in [&job, &cut, &full] {
            let now = at(job);
            assert_eq!(now["result"]["files"].as_array().unwrap().len(), 1, "{now}");
            assert_eq!((&now["result"]["files"][0]["label"], &now["bytes"]), (&json!("Square"), &json!(19)));
            assert_eq!(names(&h.folder(job)), ["Film_square_v01.mp4"]);
            assert!(desk.file(h.dir.path(), project["id"].as_str().unwrap(), &json!({"id":job["id"],"index":0})).is_ok());
        }
        assert!(at(&full)["error"].as_str().unwrap().contains("almost full"));
        // A source that changed still gives nothing.
        let swapped = versions(&h, &desk, &project, swaps);
        until(|| state(&desk, &swapped) == Status::Failed);
        assert!(at(&swapped)["result"].is_null() && names(&h.folder(&swapped)).is_empty());
        go_on(&first);
    }
    #[test]
    fn a_job_that_made_nothing_is_not_ready() {
        fn none(_: &Path, _: &Path, _: &Tool, _: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            (Ok(json!({"files":[],"failed":[{"target":"square","error":"No luck"},{"target":"vertical","error":"Too odd"}]})), Used::default())
        }
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        let job = versions(&h, &desk, &project, none);
        until(|| !desk.0.lock().unwrap().jobs[0].record.status.open());
        let r = read(&h.folder(&job)).unwrap();
        assert_eq!((r.status, r.error.as_deref()), (Status::Failed, Some("None of the versions could be made.")));
        assert_eq!(r.result["failed"][1]["error"], "Too odd");
    }
    #[test]
    fn versions_are_listed_until_the_person_removes_them() {
        use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
        let h = home();
        let project = h.save("A", &Value::Null);
        let (_, job) = made(&h, &project);
        // Another project works a lot, and so does this one.
        history(&h, &job, 205, |r| { r.created = "2099-01-01T00:00:00.000Z".into(); r.project = "other".into(); });
        history(&h, &job, 205, |r| { r.created = "2099-01-01T00:00:00.000Z".into(); r.result = Value::Null; });
        let lost = storage(h.dir.path()).unwrap().join(Uuid::new_v4().to_string());
        fs::create_dir_all(lost.join("files")).unwrap();
        // An abandoned result has no record at all. A broken record can
        // still hold a person's work, even if only its first byte is readable.
        fs::write(lost.join("files/a.mp4"), vec![0; 5001]).unwrap();
        let hour = std::time::SystemTime::now() - Duration::from_secs(3600);
        File::options().access_mode(0x100).custom_flags(0x0200_0000).open(&lost).unwrap()
            .set_times(fs::FileTimes::new().set_created(hour)).unwrap();
        let damaged = storage(h.dir.path()).unwrap().join(Uuid::new_v4().to_string());
        fs::create_dir_all(damaged.join("files")).unwrap();
        fs::write(damaged.join(RECORD), b"{").unwrap();
        fs::write(damaged.join("files/a.mp4"), vec![0; 5000]).unwrap();
        let desk = Desk::default();
        let list = h.go(&desk, "watch", json!({}), &project).unwrap();
        let jobs = list["jobs"].as_array().unwrap();
        assert_eq!(jobs.len(), MAX_KEPT + 1);
        assert_eq!((&jobs[MAX_KEPT]["id"], &jobs[MAX_KEPT]["bytes"]), (&job["id"], &json!(19)));
        assert_eq!(list["lost"], json!({"count":1,"bytes":5001}));
        assert_eq!(list["closed"], 1);
        assert!(desk.remove(h.dir.path(), "other", &job["id"]).is_err(), "another project cannot remove it");
        let open = h.add(&desk, &project, waits).unwrap();
        assert!(h.go(&desk, "remove", json!({"id":open["id"]}), &project).is_err());
        go_on(&desk);
        h.go(&desk, "remove", json!({"id":job["id"]}), &project).unwrap();
        assert!(!h.folder(&job).exists());
        h.go(&desk, "remove-lost", json!({}), &project).unwrap();
        assert!(!lost.exists());
        assert_eq!(fs::read(damaged.join(RECORD)).unwrap(), b"{".to_vec());
        assert_eq!(fs::read(damaged.join("files/a.mp4")).unwrap(), vec![0; 5000]);
        assert_eq!(h.go(&desk, "watch", json!({}), &project).unwrap()["lost"]["count"], 0);
        // Only this library's own folders can be named.
        for id in ["..", "", "../movies"] { assert!(h.go(&desk, "remove", json!({"id":id}), &project).is_err()); }
    }
    #[test]
    fn a_job_needs_room_and_leaves_some() {
        assert!(enough(Path::new("C:\\"), 0, 0).is_ok());
        let short = enough(Path::new("C:\\"), u64::MAX / 2, 0).unwrap_err();
        assert!(short.contains("GB") && short.contains("fewer versions"), "{short}");
        assert!(enough(Path::new("C:\\"), 0, u64::MAX).unwrap_err().contains("almost full"));
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        let film = About { title: "Film".into(), video: true, seconds: 1e9, width: 3840, height: 2160, fps: 30., ..About::default() };
        let ask = Request { tool: tools::find("versions").unwrap(), source: handoff::linked(&h.media).unwrap(), subject: "e".into(), about: film, asked: json!({"places":["master"],"framing":"fit"}), from: None, again: false };
        assert!(desk.add(h.dir.path(), project["id"].as_str().unwrap(), ask, makes).unwrap_err().contains("on this drive first"));
        assert_eq!(fs::read_dir(storage(h.dir.path()).unwrap()).unwrap().count(), 0);
    }
    #[test]
    fn a_version_that_changed_is_not_offered() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let (desk, job) = made(&h, &project);
        let file = || desk.file(h.dir.path(), project["id"].as_str().unwrap(), &json!({"id":job["id"],"index":0}));
        assert_eq!(file().unwrap().1.as_deref(), Some("ab"));
        assert!(h.go(&desk, "look", json!({"id":job["id"],"index":0}), &project).unwrap()["path"].as_str().unwrap().ends_with("Film_square_v01.mp4"));
        fs::write(h.folder(&job).join("files/Film_square_v01.mp4"), b"cut").unwrap();
        assert_eq!(file().unwrap_err(), handoff::DAMAGED);
    }
    #[test]
    fn an_export_is_used_only_in_its_own_project() {
        use crate::movie::exports::tests::finished;
        let h = home();
        let desk = Desk::default();
        let a = h.save("A", &Value::Null);
        let here = || Origin::new(h.phase.project_session.lock().unwrap().here());
        let id = finished(h.dir.path(), &here(), "film.mp4", b"\0\0\0 film of A");
        let ask = asked(h.dir.path(), &json!({"tool":"check","export":id}), &here()).unwrap();
        assert_eq!((ask.about.seconds, ask.about.silent, ask.about.title.as_str()), (4., true, "Film of A"));
        let next = h.phase.production_request("new", json!({})).unwrap();
        h.phase.production_request("activate", json!({"open":next["open"]})).unwrap();
        let b = h.save("B", &next["open"]);
        for tool in [json!({"tool":"check","export":id}), json!({"tool":"versions","export":id,"settings":{"places":["square"],"framing":"fit"}})] {
            assert!(h.go(&desk, "start", tool, &b).unwrap_err().contains("another project"));
        }
        let _ = a;
        assert_eq!(fs::read_dir(storage(h.dir.path()).unwrap()).unwrap().count(), 0);
    }
    #[test]
    fn a_failure_says_what_to_do_and_shows_no_path() {
        fn broken(_: &Path, _: &Path, _: &Tool, settings: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
            let file = settings["file"].as_str().unwrap();
            (Err(Stopped::Failed(format!("Cannot read this media: [mov @ 0000] moov atom not found {file}: Invalid data"))), Used::default())
        }
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        let job = h.add(&desk, &project, broken).unwrap();
        until(|| state(&desk, &job) == Status::Failed);
        let seen = h.go(&desk, "watch", json!({}), &project).unwrap()["jobs"][0].clone();
        assert_eq!((seen["error"].as_str(), seen["unreadable"].as_bool()), (Some("Studio cannot read this file. It may be damaged."), Some(true)));
        let user = h.dir.path().parent().unwrap().file_name().unwrap().to_str().unwrap().to_owned();
        for text in [seen.to_string(), fs::read_to_string(h.folder(&job).join(RECORD)).unwrap()] {
            assert!(!text.contains("clip.mp4: ") && !text.contains(&format!("{user}\\")), "{text}");
        }
    }
    #[test]
    fn a_text_file_named_like_a_movie_reads_no_other_file() {
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        fs::write(h.dir.path().join("private.mp4"), b"\0\0\0 private").unwrap();
        fs::write(h.dir.path().join("clip.mp4"), "ffconcat version 1.0\nfile private.mp4\n").unwrap();
        assert!(h.add(&desk, &project, finds_nothing).unwrap_err().contains("text, not a recording"));
        // Nor when it takes the place of the clip while the job waits.
        let h = home();
        let project = h.save("A", &Value::Null);
        let first = versions(&h, &desk, &project, waits);
        until(|| state(&desk, &first) == Status::Running);
        let job = h.add(&desk, &project, finds_nothing).unwrap();
        fs::write(h.dir.path().join("clip.mp4"), "ffconcat version 1.0\nfile private.mp4\n").unwrap();
        go_on(&desk);
        until(|| !state(&desk, &job).open());
        assert_eq!(state(&desk, &job), Status::Failed);
    }
    fn finds_nothing(_: &Path, _: &Path, _: &Tool, _: &Value, _: &AtomicBool, _: &Mutex<Live>) -> (Result<Value, Stopped>, Used) {
        panic!("the program must not start")
    }
    #[test]
    fn a_waiting_job_names_only_a_job_that_is_really_running() {
        let h = home();
        let (desk, project) = (Desk::default(), h.save("A", &Value::Null));
        let one = h.add(&desk, &project, waits).unwrap();
        assert!(one["behind"].is_null(), "nothing is in front of the first");
        until(|| state(&desk, &one) == Status::Running);
        let two = versions(&h, &desk, &project, waits);
        assert_eq!((&two["behind"]["id"], &two["behind"]["title"], &two["behind"]["own"]), (&one["id"], &json!("clip.mp4"), &json!(true)));
        go_on(&desk);
        until(|| !desk.0.lock().unwrap().working);
    }
    #[test]
    fn a_record_from_before_these_fields_still_opens() {
        let h = home();
        let project = h.save("A", &Value::Null);
        let (_, job) = made(&h, &project);
        let file = h.folder(&job).join(RECORD);
        let mut old: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        for key in ["detail", "unreadable"] { old.as_object_mut().unwrap().remove(key); }
        for key in ["seconds", "width", "height", "fps", "silent"] { old["about"].as_object_mut().unwrap().remove(key); }
        fs::write(&file, old.to_string()).unwrap();
        assert_eq!(h.go(&Desk::default(), "watch", json!({}), &project).unwrap()["jobs"][0]["status"], "done");
    }
    #[test]
    fn clearing_never_follows_a_link() {
        let d = tempfile::tempdir().unwrap();
        let (job, other) = (d.path().join("job"), d.path().join("other"));
        fs::create_dir_all(job.join("work")).unwrap();
        fs::create_dir(&other).unwrap();
        fs::write(other.join("original.mp4"), b"x").unwrap();
        for at in [job.join("files"), job.join("work").join("inner")] {
            assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&at).arg(&other).output().unwrap().status.success());
        }
        assert!(tools::owned(&job.join("files"), "original.mp4").is_err());
        clear(&job, &["kept.mp4".into()]);
        clear(&job, &[]);
        assert!(other.join("original.mp4").exists() && !job.join("work").exists());
    }
}
