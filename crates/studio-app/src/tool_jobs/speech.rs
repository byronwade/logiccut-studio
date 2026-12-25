//! Speech to words and words to caption lines. Nothing here downloads: it finds
//! what is already on this computer, or says plainly what is missing.
use super::{discard, fresh, run, tools::About};
use crate::{logiccut_bridge, process_job::{Limit, ProcessJob}, programs, StudioResult};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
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
fn tool(root: &Path, name: &str) -> StudioResult<PathBuf> {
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
fn tidy(text: &str) -> String { text.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned() }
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

/// What the person changed: other text for a word, by its number, and words
/// typed for a place that was missed. Empty text takes a word out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edits { fix: Map<String, Value>, add: Vec<(f64, f64, String)> }
pub(crate) fn edits(asked: &Value, result: &Value) -> StudioResult<Value> {
    const BAD: &str = "This correction does not fit these words. Open the captions again.";
    let e: Edits = serde_json::from_value(asked.clone()).map_err(|_| BAD)?;
    let count = result["words"].as_array().map_or(0, Vec::len);
    let end = result["duration"].as_f64().unwrap_or(0.) + 1.;
    let mut fix = Map::new();
    for (key, text) in e.fix {
        let i: usize = key.parse().map_err(|_| BAD)?;
        if i >= count { return Err(BAD.into()); }
        fix.insert(i.to_string(), json!(tidy(text.as_str().ok_or(BAD)?)));
    }
    if e.add.len() > 5000 { return Err(BAD.into()); }
    let mut add = Vec::new();
    for (from, to, text) in e.add {
        let text = tidy(&text);
        if !(from >= 0. && from < to && to <= end) || text.is_empty() { return Err(BAD.into()); }
        add.push(json!([from, to, text]));
    }
    Ok(if fix.is_empty() && add.is_empty() { Value::Null } else { json!({"fix":fix,"add":add}) })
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
        let good = edits(&json!({"fix":{"1":" bee\n","0":""},"add":[[4.0,5.0,"two words"]]}), &r).unwrap();
        assert_eq!(good, json!({"fix":{"0":"","1":"bee"},"add":[[4.0,5.0,"two words"]]}));
        assert!(edits(&json!({"fix":{},"add":[]}), &r).unwrap().is_null());
        for bad in [json!({"fix":{"2":"x"},"add":[]}), json!({"fix":{"0":1},"add":[]}), json!({"fix":{},"add":[[5.0,4.0,"x"]]}),
            json!({"fix":{},"add":[[4.0,50.0,"x"]]}), json!({"fix":{},"add":[[4.0,5.0," "]]}), json!({"fix":{}}), json!(null)] {
            assert!(edits(&bad, &r).is_err(), "{bad}");
        }
    }
}
