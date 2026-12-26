//! Speech to words and words to caption lines. Nothing here downloads: it finds
//! what is already on this computer, or says plainly what is missing.
use super::{discard, fresh, run, tools::About};
use crate::{logiccut_bridge, process_job::{Limit, ProcessJob}, programs, StudioResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, Mutex},
    time::{Duration, Instant},
};

pub(crate) const TOOL: &str = "words";
pub(crate) const NOT_READY: &str = "Speech recognition is not set up on this computer.";
const UNREADABLE: &str = "The words could not be read. Try again.";
/// Below this the engine was guessing more than hearing.
const UNSURE: f64 = 0.5;
const MOST: usize = 200_000;
/// For one correction. It is refused above this, and never cut. The page says the same.
const LONGEST: usize = 10_000;

/// The engine and model a job will use. The same answer is shown to the person,
/// so what Studio says and what the program does cannot differ.
#[derive(Default)]
struct Setup {
    /// A program that speaks the helper's protocol. It brings its own model.
    program: Option<PathBuf>,
    /// The Python that has faster-whisper.
    python: Option<PathBuf>,
    /// A Python without it, so the page can name the one to add it to.
    bare: Option<PathBuf>,
    model: Option<(String, PathBuf)>,
}
impl Setup {
    fn engine(&self) -> bool { self.program.is_some() || self.python.is_some() }
    fn ready(&self) -> bool { self.program.is_some() || self.python.is_some() && self.model.is_some() }
}

/// Where a person can put a model so that an update of Studio leaves it alone.
fn shelf(root: &Path) -> PathBuf { crate::artifact_dir(root).join("speech-models") }
fn whole(folder: &Path) -> bool {
    ["model.bin", "config.json", "tokenizer.json"].iter().all(|f| folder.join(f).is_file())
}
/// The names and the order of media-transcript, with Studio's own folder first.
fn model(shelf: &Path, beside: Option<PathBuf>, cache: Option<PathBuf>) -> Option<(String, PathBuf)> {
    let list = |folder: &Path| -> Vec<PathBuf> { std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect() };
    let cached = cache.map(|c| list(&c)).unwrap_or_default();
    ["small", "base", "large-v3-turbo", "medium", "large-v3", "tiny", "small.en", "base.en", "tiny.en"].iter().find_map(|name| {
        let ending = format!("--faster-whisper-{name}");
        [Some(shelf.to_owned()), beside.clone()].into_iter().flatten().map(|b| b.join(name))
            .chain(cached.iter().filter(|p| p.to_string_lossy().ends_with(&ending)).flat_map(|p| list(&p.join("snapshots"))))
            .find(|p| p.is_absolute() && whole(p)).map(|p| (name.to_string(), p))
    })
}
/// Ask one Python whether it has faster-whisper, without loading it. `None` is a
/// program that is not a working Python, such as the Windows link to the Store.
fn has_engine(python: &Path) -> Option<bool> {
    let mut cmd = Command::new(python);
    cmd.args(["-B", "-X", "utf8", "-c", "import importlib.util,sys;sys.path[:]=[p for p in sys.path if p not in ('','.')];sys.exit(0 if importlib.util.find_spec('faster_whisper') else 43)"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let Ok((mut child, job)) = ProcessJob::spawn_limited(&mut cmd, "", Limit { memory: 1 << 30, processes: 8 }) else { return None };
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return match status.code() { Some(0) => Some(true), Some(43) => Some(false), _ => None },
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => break,
        }
    }
    job.terminate();
    let _ = child.kill();
    let _ = child.wait();
    None
}
fn var(name: &str) -> Option<PathBuf> { std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from) }
fn setup(root: &Path, probe: fn(&Path) -> Option<bool>) -> Setup {
    if let Some(program) = var("LOGICCUT_SPEECH_ENGINE") {
        return Setup { program: Some(program).filter(|p| p.is_absolute() && p.is_file()), ..Setup::default() };
    }
    // Only the environment, the folder the person chose in the Windows picker, and PATH.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let named = format!("python{}", std::env::consts::EXE_SUFFIX);
    let (python, bare) = choose(var("LOGICCUT_PYTHON").into_iter().chain([logiccut_bridge::python(), programs::find("python")])
        .chain(std::env::split_paths(&path).map(|p| p.join(&named))), probe);
    let model = match var("LOGICCUT_SPEECH_MODEL") {
        Some(p) if p.is_absolute() => whole(&p).then(|| (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), p.clone())),
        _ => {
            let beside = tool(root, "media-transcript").ok().and_then(|p| Some(p.parent()?.join("models")));
            let cache = var("HF_HUB_CACHE").or_else(|| Some(var("HF_HOME")?.join("hub")))
                .or_else(|| Some(var("USERPROFILE")?.join(".cache/huggingface/hub")));
            model(&shelf(root), beside, cache)
        }
    };
    Setup { program: None, python, bare, model }
}
/// The first Python with the engine, or else the first one that works at all.
fn choose(places: impl Iterator<Item = PathBuf>, probe: impl Fn(&Path) -> Option<bool>) -> (Option<PathBuf>, Option<PathBuf>) {
    let (mut seen, mut bare) = (Vec::new(), None);
    for p in places.filter(|p| p.is_absolute() && p.is_file()) {
        if seen.contains(&p) { continue; }
        if seen.len() == 8 { break; }
        match probe(&p) {
            Some(true) => return (Some(p), None),
            Some(false) => bare = bare.or(Some(p.clone())),
            None => {}
        }
        seen.push(p);
    }
    (None, bare)
}
pub(super) fn tool(root: &Path, name: &str) -> StudioResult<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    run::program(name, root, exe.parent().ok_or("Reinstall Studio.")?)
}

/// What the page shows. `paces` are the length and time of earlier jobs, for an estimate.
pub(crate) fn describe(root: &Path, paces: Vec<[f64; 2]>) -> Value {
    let s = setup(root, has_engine);
    let folder = shelf(root);
    // It must exist before a person can open it and put a model there.
    if !s.ready() { let _ = std::fs::create_dir_all(&folder); }
    let show = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
    json!({"ready":s.ready(),"engine":s.engine(),"model":s.model.as_ref().map(|m| &m.0),"own":s.program.is_some(),
        "python":s.python.as_deref().or(s.bare.as_deref()).map(show),"folder":show(&folder),"paces":paces})
}
/// Give the program exactly what `describe` found. It runs with no PATH of its own.
pub(crate) fn prepare(root: &Path, cmd: &mut Command) -> StudioResult<()> {
    let s = setup(root, has_engine);
    if !s.ready() { return Err(NOT_READY.into()); }
    if let Some(python) = s.python { cmd.env("LOGICCUT_PYTHON", python); }
    if let Some((_, model)) = s.model { cmd.env("LOGICCUT_SPEECH_MODEL", model); }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    #[serde(default)]
    track: u8,
    #[serde(default)]
    language: Option<String>,
}
pub(crate) fn settings(asked: &Value, about: &About) -> StudioResult<Value> {
    let a: Asked = serde_json::from_value(asked.clone()).map_err(|_| "Choose a sound track and a language.")?;
    if !about.audio { return Err(SILENT.into()); }
    if a.track > 63 || a.language.as_ref().is_some_and(|l| !(2..=3).contains(&l.len()) || !l.bytes().all(|b| b.is_ascii_lowercase())) {
        return Err("Choose a sound track and a language.".into());
    }
    // Half of the processor, so the editor and a recording stay smooth.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(1, 8);
    Ok(json!({"track":a.track,"language":a.language,"threads":threads}))
}
pub(super) fn track(asked: &Value) -> u64 { asked["track"].as_u64().unwrap_or(0) }
/// Whether words that are there already are what is asked for. Without a language any will do.
pub(super) fn answers(had: &Value, asked: &Value) -> bool {
    track(had) == track(asked) && (asked["language"].is_null() || had["language"] == asked["language"])
}
pub(crate) const SILENT: &str = "This clip has no sound, so it has no words.";

#[derive(Deserialize)]
struct Word { text: String, start: f64, end: f64, confidence: f64 }
#[derive(Deserialize)]
struct Segment { words: [usize; 2] }
#[derive(Deserialize)]
struct Transcript {
    duration: f64,
    language: Option<String>,
    model: String,
    words: Vec<Word>,
    segments: Vec<Segment>,
    uncertain_times: Vec<usize>,
    missed: Vec<[f64; 2]>,
    noisy: Vec<[f64; 2]>,
}
/// Nothing is left out but what cannot be seen. A person's words are never cut short.
fn tidy(text: &str) -> String { text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_owned() }
/// The transcript is in the work folder, which goes away. Keep it in the record.
/// Each word is its text, start, end, and 1 for a doubtful time plus 2 for a doubtful word.
pub(crate) fn heard(raw: &Value, _: &About, files: &Path) -> StudioResult<Value> {
    let file = files.with_file_name("work").join("transcript.json");
    if std::fs::metadata(&file).map_err(|_| UNREADABLE)?.len() > 256 << 20 { return Err(UNREADABLE.into()); }
    let t: Transcript = serde_json::from_slice(&std::fs::read(file).map_err(|_| UNREADABLE)?).map_err(|_| UNREADABLE)?;
    if t.words.len() > MOST { return Err("This is too long for one set of words. Split the recording first.".into()); }
    if t.words.iter().any(|w| !(0. ..=w.end).contains(&w.start) || !w.end.is_finite()) { return Err(UNREADABLE.into()); }
    let doubtful: std::collections::HashSet<usize> = t.uncertain_times.into_iter().collect();
    let words: Vec<_> = t.words.iter().enumerate()
        .map(|(i, w)| json!([tidy(&w.text), w.start, w.end, doubtful.contains(&i) as u8 + 2 * (w.confidence < UNSURE) as u8])).collect();
    Ok(json!({"duration":t.duration,"language":t.language,"model":t.model,"words":words,
        "ends":t.segments.iter().map(|s| s.words[1].min(t.words.len())).collect::<Vec<_>>(),
        "missed":t.missed,"noisy":t.noisy,"short":raw["warnings"].as_array().into_iter().flatten().any(|w| w.as_str().is_some_and(|w| w.starts_with("Only ")))}))
}
/// The list is asked for twice a second, so it carries counts and not the words.
pub(crate) fn brief(result: &Value, edits: &Value) -> Value {
    let count = |v: &Value| v.as_array().map_or(0, Vec::len);
    if !result.is_object() { return Value::Null; }
    json!({"duration":result["duration"],"count":count(&result["words"]),"edited":edits["fix"].as_object().map_or(0, Map::len) + count(&edits["add"])})
}

const LONG: &str = "This is longer than 10,000 characters. Type it in two or more parts.";
const BAD: &str = "This correction does not fit these words. Open the captions again.";
/// What the person changed: other text for a word, by its number, and words
/// typed for a place that was missed. Empty text takes a word out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edits {
    pub(super) fix: BTreeMap<usize, String>,
    pub(super) add: Vec<(f64, f64, String)>,
    /// Corrections of an earlier listening that have no place in these words: when it was,
    /// what was heard, and what the person made of it. They stay until the person has seen them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) lost: Vec<(f64, String, String)>,
    /// What was already taken over from each earlier listening. Only what differs is new.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) earlier: BTreeMap<String, Edits>,
    /// What a word was corrected to before it was changed again. Captions on the timeline can
    /// still say that, and only what is known to be a word of this recording leaves them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) former: BTreeMap<usize, Vec<String>>,
    /// The same for typed words that were changed or taken out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) gone: Vec<(f64, f64, String)>,
}
/// So many earlier texts of one word are kept, and so many typed passages of one recording.
const FORMER: usize = 12;
const GONE: usize = 500;
impl Edits {
    pub(super) fn of(saved: &Value) -> StudioResult<Self> {
        if saved.is_null() { return Ok(Self::default()); }
        serde_json::from_value(saved.clone()).map_err(|_| BAD.into())
    }
    fn was(&mut self, i: usize, text: String, now: Option<&String>) {
        let list = self.former.entry(i).or_default();
        list.retain(|t| *t != text && Some(t) != now);
        if !text.is_empty() && Some(&text) != now { list.push(text); }
        let over = list.len().saturating_sub(FORMER);
        list.drain(..over);
        if list.is_empty() { self.former.remove(&i); }
    }
    fn went(&mut self, x: (f64, f64, String)) {
        self.gone.retain(|y| *y != x);
        self.gone.push(x);
        let over = self.gone.len().saturating_sub(GONE);
        self.gone.drain(..over);
    }
    /// What the record keeps: nothing at all when nothing was changed.
    pub(super) fn keep(self, result: &Value) -> StudioResult<Value> {
        let count = result["words"].as_array().map_or(0, Vec::len);
        let end = result["duration"].as_f64().unwrap_or(0.) + 1.;
        let fix = self.fix.iter().map(|(i, text)| if *i < count { Ok((*i, tidy(text))) } else { Err(BAD.into()) }).collect::<StudioResult<_>>()?;
        if self.add.len() > 5000 { return Err("There is no room for more typed words in this recording.".into()); }
        let add = self.add.iter().map(|(from, to, text)| {
            let text = tidy(text);
            if !(*from >= 0. && from < to && *to <= end) || text.is_empty() { return Err(BAD.into()); }
            Ok((*from, *to, text))
        }).collect::<StudioResult<_>>()?;
        let former = self.former.into_iter().filter(|(i, list)| *i < count && !list.is_empty()).collect();
        let all = Self { fix, add, former, ..self };
        if all == Self::default() { return Ok(Value::Null); }
        serde_json::to_value(all).map_err(|e| e.to_string())
    }
}
/// What the page works with. It does not need to know what came from where.
pub(super) fn shown(edits: &Value) -> Value {
    if edits.is_null() { return Value::Null; }
    let mut all = json!({"fix":edits["fix"],"add":edits["add"]});
    for k in ["former", "gone"] { if !edits[k].is_null() { all[k] = edits[k].clone(); } }
    all
}
/// All corrections at once, as pages from before single changes send them. What such a page does
/// not know of stays.
pub(super) fn replaced(saved: &Value, asked: &Value, result: &Value) -> StudioResult<Value> {
    let (mut all, new) = (Edits::of(saved)?, Edits::of(asked)?);
    if new.fix.values().chain(new.add.iter().map(|a| &a.2)).any(|text| text.chars().count() > LONGEST) { return Err(LONG.into()); }
    for (i, text) in std::mem::replace(&mut all.fix, new.fix.clone()) { if new.fix.get(&i) != Some(&text) { all.was(i, text, new.fix.get(&i)); } }
    for x in std::mem::replace(&mut all.add, new.add.clone()) { if !new.add.contains(&x) { all.went(x); } }
    all.keep(result)
}

/// One change by the person. The rest of the corrections stay as they are on the
/// disk, so two Studios never write over each other.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    /// A word by its number, and its new text. No text brings back what was heard.
    #[serde(default)]
    word: Option<usize>,
    #[serde(default)]
    text: Option<String>,
    /// Typed words: what they are now, and what they were.
    #[serde(default)]
    add: Option<(f64, f64, String)>,
    #[serde(default)]
    was: Option<(f64, f64, String)>,
    /// The person has seen which earlier corrections found no place.
    #[serde(default)]
    seen: bool,
}
pub(crate) fn amend(saved: &Value, change: &Value, result: &Value) -> StudioResult<Value> {
    let c: Change = serde_json::from_value(change.clone()).map_err(|_| BAD)?;
    let mut all = Edits::of(saved)?;
    if c.text.iter().chain(c.add.iter().map(|a| &a.2)).any(|text| text.chars().count() > LONGEST) {
        return Err(LONG.into());
    }
    match (c.word, c.add, c.was) {
        (None, None, None) if c.seen && c.text.is_none() => all.lost.clear(),
        _ if c.seen => return Err(BAD.into()),
        (Some(i), None, None) => {
            let text = c.text.as_deref().map(tidy);
            let before = match &text {
                Some(text) => all.fix.insert(i, text.clone()),
                None => all.fix.remove(&i),
            };
            if let Some(before) = before { all.was(i, before, text.as_ref()); }
        }
        (None, add, was) if c.text.is_none() && (add.is_some() || was.is_some()) => {
            let find = |list: &[(f64, f64, String)], x: &(f64, f64, String)| list.iter()
                .position(|y| (x.0 - y.0).abs() < 1e-6 && (x.1 - y.1).abs() < 1e-6 && tidy(&x.2) == tidy(&y.2));
            let at = was.as_ref().and_then(|w| find(&all.add, w));
            // The same words twice are one correction that was sent twice.
            let add = add.filter(|a| find(&all.add, a).is_none());
            match (at, add) {
                (Some(i), Some(a)) => { let x = std::mem::replace(&mut all.add[i], a); all.went(x); }
                (Some(i), None) => { let x = all.add.remove(i); all.went(x); }
                (None, Some(a)) => all.add.push(a),
                (None, None) => {}
            }
        }
        _ => return Err(BAD.into()),
    }
    all.keep(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit { words: Vec<(String, f64, f64)>, fps: String, duration: f64, chars: u32, lines: u32, #[serde(default)] language: Option<String> }
/// Timed words to caption lines. It takes a moment and changes nothing, so it does
/// not wait behind a long job in the list and leaves no record.
pub(crate) fn fit(root: &Path, asked: &Value) -> StudioResult<Value> {
    let f: Fit = serde_json::from_value(asked.clone()).map_err(|_| "Choose the words to turn into captions.")?;
    if f.words.is_empty() || f.words.len() > MOST || !(10..=60).contains(&f.chars) || !(1..=3).contains(&f.lines) || f.fps.len() > 20 {
        return Err("Choose the words to turn into captions.".into());
    }
    let words: Vec<_> = f.words.iter().map(|w| json!({"text":tidy(&w.0),"start":w.1,"end":w.2})).collect();
    let mut input = json!({"words":words,"fps":f.fps,"duration":f.duration,"max_chars":f.chars,"max_lines":f.lines,"format":"vtt"});
    // It decides which small words may not end a line. Without one the lines are English.
    if let Some(l) = f.language.filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase())) { input["language"] = json!(l); }
    let (_, folder, hold) = fresh(root)?;
    let work = folder.join("work");
    let limits = run::Limits { memory: 4 << 30, processes: 6, output: 256 << 20, reserve: 64 << 20, idle: 120. };
    let answer = tool(root, "media-captions").and_then(|program| run::command(&program, "captions-fit", &work, &programs::find("ffmpeg")))
        .map(|cmd| run::run(cmd, input.to_string().into_bytes(), &folder, &work, limits, &AtomicBool::new(false), &Mutex::default()).0);
    let _ = discard(&folder, hold);
    let answer = match answer? {
        Ok(v) => v,
        Err(run::Stopped::Failed(why)) => return Err(why),
        Err(_) => return Err("The captions were not made. Try again.".into()),
    };
    let cues = answer["track"]["cues"].as_array().ok_or("The captions could not be read. Try again.")?.iter().map(|c| {
        let text = match c["text"].as_str() {
            Some(t) => t.to_owned(),
            None => c["runs"].as_array()?.iter().filter_map(|r| r["text"].as_str()).collect(),
        };
        Some(json!([c["start"].as_f64()?, c["end"].as_f64()?, text]))
    }).collect::<Option<Vec<_>>>().ok_or("The captions could not be read. Try again.")?;
    Ok(json!({"cues":cues}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(folder: &Path, files: &[&str]) {
        std::fs::create_dir_all(folder).unwrap();
        for f in files { std::fs::write(folder.join(f), "x").unwrap(); }
    }
    const ALL: &[&str] = &["model.bin", "config.json", "tokenizer.json"];

    #[test]
    fn a_model_is_found_in_each_place_and_only_when_it_is_whole() {
        let d = tempfile::tempdir().unwrap();
        let (shelf, beside, cache) = (d.path().join("shelf"), d.path().join("models"), d.path().join("hub"));
        let look = || model(&shelf, Some(beside.clone()), Some(cache.clone())).map(|m| (m.0, m.1));
        assert!(look().is_none());
        put(&shelf.join("small"), &ALL[..2]);
        put(&shelf.join("my-own"), ALL);
        assert!(look().is_none(), "half a model, or one with another name");
        let snap = cache.join("models--Systran--faster-whisper-base/snapshots/abc");
        put(&snap, ALL);
        assert_eq!(look().unwrap(), ("base".into(), snap));
        put(&beside.join("small"), ALL);
        assert_eq!(look().unwrap().1, beside.join("small"), "small comes before base");
        put(&shelf.join("small"), ALL);
        assert_eq!(look().unwrap().1, shelf.join("small"));
    }
    #[test]
    fn ready_needs_both_and_a_bare_python_is_not_enough() {
        let some = Some(PathBuf::from("p"));
        let m = Some(("small".to_owned(), PathBuf::from("m")));
        assert!(!Setup { bare: some.clone(), model: m.clone(), ..Setup::default() }.ready());
        assert!(!Setup { python: some.clone(), ..Setup::default() }.ready());
        assert!(Setup { python: some.clone(), model: m, ..Setup::default() }.ready());
        assert!(Setup { program: some, ..Setup::default() }.ready());
        assert_eq!(has_engine(Path::new("C:/nothing/python.exe")), None);
    }
    #[cfg(windows)]
    #[test]
    fn a_program_that_only_has_the_name_of_python_is_passed_over() {
        // Windows puts a python.exe on every PC that only opens the Store.
        assert_eq!(has_engine(&programs::system("where.exe")), None);
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        for n in ["store", "plain", "other", "whole"] { std::fs::write(at(n), "").unwrap(); }
        let probe = |p: &Path| match p.file_name()?.to_str()? { "whole" => Some(true), "store" => None, _ => Some(false) };
        let look = |names: &[&str]| choose(names.iter().map(|n| at(n)), probe);
        assert_eq!(look(&["store"]), (None, None));
        assert_eq!(look(&["gone", "store", "plain", "other"]), (None, Some(at("plain"))));
        assert_eq!(look(&["store", "plain", "whole"]), (Some(at("whole")), None));
    }
    #[test]
    fn only_a_track_and_a_language_can_be_asked_for() {
        let about = About { audio: true, ..About::default() };
        let ok = settings(&json!({"track":1,"language":"en"}), &about).unwrap();
        assert_eq!((ok["track"].as_u64(), ok["language"].as_str()), (Some(1), Some("en")));
        assert!(settings(&json!({}), &about).unwrap()["language"].is_null());
        for bad in [json!({"model":"C:/x"}), json!({"track":64}), json!({"track":-1}), json!({"language":"English"}),
            json!({"device":"cuda"}), json!({"resume_from":"C:/x"}), json!({"source":"C:/x"}), json!(null)] {
            assert!(settings(&bad, &about).is_err(), "{bad}");
        }
        assert_eq!(settings(&json!({}), &About::default()).unwrap_err(), SILENT);
    }
    #[test]
    fn words_are_kept_with_their_doubts() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("work")).unwrap();
        let word = |text: &str, start: f64, confidence: f64| json!({"text":text,"start":start,"end":start + 0.4,"confidence":confidence});
        let mut t = json!({"source":"C:/Users/Jo/a.mp4","duration":9.0,"language":"en","engine":"x","model":"small","video":{},
            "segments":[{"text":"","start":0,"end":1,"words":[0,2]},{"text":"","start":2,"end":3,"words":[2,3]}],
            "words":[word("Hello\u{7}", 0., 0.9), word("there", 1., 0.2), word("you", 2., 0.9)],
            "uncertain_times":[1,2],"missed":[[4.0,5.5]],"noisy":[]});
        let file = d.path().join("work/transcript.json");
        std::fs::write(&file, t.to_string()).unwrap();
        let read = || heard(&json!({"warnings":["Only 5 seconds of sound could be read."]}), &About::default(), &d.path().join("files"));
        let r = read().unwrap();
        assert_eq!(r["words"], json!([["Hello",0.0,0.4,0],["there",1.0,1.4,3],["you",2.0,2.4,1]]));
        assert_eq!((&r["ends"], &r["missed"], &r["short"]), (&json!([2, 3]), &json!([[4.0, 5.5]]), &json!(true)));
        assert!(!r.to_string().contains("Jo"), "no path is kept");
        assert_eq!(brief(&r, &json!({"fix":{"0":"Hi"},"add":[[4,5,"x"]]})), json!({"duration":9.0,"count":3,"edited":2}));
        t["words"][0]["start"] = json!(-1);
        std::fs::write(&file, t.to_string()).unwrap();
        assert!(read().is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(read().is_err());
    }
    #[test]
    fn a_correction_has_to_fit_the_words() {
        let r = json!({"duration":9.0,"words":[["a",0,1,0],["b",1,2,0]]});
        let edits = |asked: &Value, r: &Value| Edits::of(asked)?.keep(r);
        let good = edits(&json!({"fix":{"1":" bee\n","0":""},"add":[[4.0,5.0,"two words"]]}), &r).unwrap();
        assert_eq!(good, json!({"fix":{"0":"","1":"bee"},"add":[[4.0,5.0,"two words"]]}));
        assert!(edits(&json!({"fix":{},"add":[]}), &r).unwrap().is_null());
        for bad in [json!({"fix":{"2":"x"},"add":[]}), json!({"fix":{"0":1},"add":[]}), json!({"fix":{},"add":[[5.0,4.0,"x"]]}),
            json!({"fix":{},"add":[[4.0,50.0,"x"]]}), json!({"fix":{},"add":[[4.0,5.0," "]]}), json!({"fix":{}}), json!({"fix":{},"add":[],"more":1})] {
            assert!(edits(&bad, &r).is_err(), "{bad}");
        }
    }
    #[test]
    fn long_text_is_kept_whole_or_refused_and_never_cut() {
        let r = json!({"duration":9.0,"words":[["a",0,1,0]]});
        let long = "and after the meeting we went outside ".repeat(40);
        let long = long.trim();
        assert!(long.chars().count() > 1500);
        let typed = amend(&Value::Null, &json!({"add":[4.0,5.0,long]}), &r).unwrap();
        assert_eq!(typed["add"][0][2], long);
        let both = amend(&typed, &json!({"word":0,"text":long}), &r).unwrap();
        assert_eq!((&both["fix"]["0"], &both["add"][0][2]), (&json!(long), &json!(long)));
        let most = "\u{e9}".repeat(LONGEST);
        assert_eq!(amend(&Value::Null, &json!({"word":0,"text":most}), &r).unwrap()["fix"]["0"], most);
        for change in [json!({"word":0,"text":format!("{most}x")}), json!({"add":[4.0,5.0,format!("{most}x")]})] {
            assert!(amend(&typed, &change, &r).unwrap_err().contains("10,000"));
        }
        // Two passages that begin alike are two passages.
        let two = amend(&typed, &json!({"add":[4.0,5.0,format!("{long} again")]}), &r).unwrap();
        assert_eq!(two["add"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn what_a_word_was_corrected_to_before_stays_known() {
        // Captions on the timeline can still say it.
        let r = json!({"duration":9.0,"words":[["a",0,1,0],["b",1,2,0]]});
        let turn = |saved: &Value, change: Value| amend(saved, &change, &r).unwrap();
        let one = turn(&Value::Null, json!({"word":0,"text":"Rumpelstiltskin"}));
        assert_eq!(one, json!({"fix":{"0":"Rumpelstiltskin"},"add":[]}), "what was heard is known without it");
        let out = turn(&one, json!({"word":0,"text":""}));
        assert_eq!(out, json!({"fix":{"0":""},"add":[],"former":{"0":["Rumpelstiltskin"]}}));
        assert_eq!(shown(&out), out);
        // Taken back, it is a correction again and no earlier one.
        assert_eq!(turn(&out, json!({"word":0,"text":" Rumpelstiltskin\n"})), one);
        let heard = turn(&one, json!({"word":0}));
        assert_eq!(heard, json!({"fix":{},"add":[],"former":{"0":["Rumpelstiltskin"]}}));
        assert_eq!(brief(&json!({"words":r["words"],"duration":9.0}), &heard)["edited"], 0);
        // The same for typed words.
        let typed = turn(&Value::Null, json!({"add":[4.0,5.0,"the big red tomatoes"]}));
        let less = turn(&typed, json!({"was":[4.0,5.0,"the big red tomatoes"],"add":[4.0,5.0,"tomatoes"]}));
        assert_eq!(less, json!({"fix":{},"add":[[4.0,5.0,"tomatoes"]],"gone":[[4.0,5.0,"the big red tomatoes"]]}));
        assert_eq!(turn(&less, json!({"was":[4.0,5.0,"tomatoes"]}))["gone"].as_array().unwrap().len(), 2);
        // There is an end to it.
        let mut all = Value::Null;
        for i in 0..700 {
            all = turn(&all, json!({"word":1,"text":format!("b{i}")}));
            all = turn(&all, json!({"add":[4.0,5.0,format!("c{i}")]}));
            all = turn(&all, json!({"was":[4.0,5.0,format!("c{i}")]}));
        }
        assert_eq!((all["former"]["1"].as_array().unwrap().len(), all["gone"].as_array().unwrap().len()), (FORMER, GONE));
        assert_eq!((&all["former"]["1"][FORMER - 1], &all["gone"][GONE - 1][2]), (&json!("b698"), &json!("c699")));
    }
    #[test]
    fn a_long_word_that_was_heard_is_kept_whole() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("work")).unwrap();
        let long = "a".repeat(700);
        let t = json!({"duration":9.0,"language":null,"model":"small","segments":[],"words":[{"text":long,"start":0.0,"end":1.0,"confidence":0.9}],
            "uncertain_times":[],"missed":[],"noisy":[]});
        std::fs::write(d.path().join("work/transcript.json"), t.to_string()).unwrap();
        assert_eq!(heard(&json!({}), &About::default(), &d.path().join("files")).unwrap()["words"][0][0], long);
    }
    #[test]
    fn one_change_leaves_the_others_alone() {
        let r = json!({"duration":9.0,"words":[["a",0,1,0],["b",1,2,0]]});
        let go = |saved: &Value, change: Value| amend(saved, &change, &r).unwrap();
        let one = go(&Value::Null, json!({"word":0,"text":"A"}));
        let two = go(&one, json!({"word":1,"text":""}));
        assert_eq!(two, json!({"fix":{"0":"A","1":""},"add":[]}));
        assert_eq!(go(&two, json!({"word":0,"text":null})), json!({"fix":{"1":""},"add":[],"former":{"0":["A"]}}));
        let typed = go(&two, json!({"add":[4.0,5.0," new words "]}));
        assert_eq!(typed["add"], json!([[4.0,5.0,"new words"]]));
        assert_eq!(go(&typed, json!({"add":[4.0,5.0,"new words"]})), typed, "sent twice");
        let other = go(&typed, json!({"add":[6.0,7.0,"more"]}));
        assert_eq!(go(&other, json!({"add":[4.0,5.0,"better"],"was":[4.0,5.0,"new words"]}))["add"], json!([[4.0,5.0,"better"],[6.0,7.0,"more"]]));
        assert_eq!(go(&other, json!({"add":null,"was":[4.0,5.0,"new words"]}))["add"], json!([[6.0,7.0,"more"]]));
        // The other Studio changed it first. Both stay, because a word too many is easier to see than one too few.
        assert_eq!(go(&typed, json!({"add":[4.0,5.0,"mine"],"was":[4.0,5.0,"old"]}))["add"].as_array().unwrap().len(), 2);
        for bad in [json!({}), json!(null), json!({"word":2,"text":"x"}), json!({"text":"x"}), json!({"word":0,"add":[1,2,"x"]}), json!({"add":[4,50,"x"]}), json!({"add":[4,5," "]}), json!({"fix":{},"add":[]}), json!({"seen":true,"word":0,"text":"x"}), json!({"seen":true,"text":"x"})] {
            assert!(amend(&two, &bad, &r).is_err(), "{bad}");
        }
        // What found no place, and what came from where, stay through any other change.
        let mut full = two.clone();
        (full["lost"], full["earlier"]) = (json!([[1.0,"b","bee"]]), json!({"x":{"fix":{"1":"bee"},"add":[]}}));
        let next = go(&full, json!({"word":0,"text":"Aa"}));
        assert_eq!((&next["lost"], &next["earlier"], &next["fix"]["0"]), (&full["lost"], &full["earlier"], &json!("Aa")));
        let seen = go(&next, json!({"seen":true}));
        assert!(seen["lost"].is_null() && seen["earlier"] == full["earlier"] && seen["fix"] == next["fix"]);
        assert_eq!(shown(&seen), json!({"fix":next["fix"],"add":[],"former":{"0":["A"]}}));
    }
}
