//! Every tool Studio can run. A tool that is not in this list cannot start.
//! To add one, follow crates/CONNECTING.md.
use super::run::Limits;
use crate::StudioResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Takes {
    /// A file in the media library, named by its media ID and ticket.
    Clip,
    /// A finished export, named by its job ID.
    Export,
}
/// What Studio already knows about the source.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct About {
    pub title: String,
    pub video: bool,
    pub audio: bool,
    /// Only for an export Studio made itself. Zero or false when not known.
    #[serde(default)]
    pub seconds: f64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub fps: f64,
    /// Studio always writes a sound track, so this comes from the timeline.
    #[serde(default)]
    pub silent: bool,
}
pub(crate) struct Tool {
    /// The only name the page can use.
    pub id: &'static str,
    pub program: &'static str,
    pub preset: &'static str,
    /// Shown until the program reports a stage of its own.
    pub stage: &'static str,
    pub takes: Takes,
    /// The name this program reads its source file from.
    pub source: &'static str,
    /// Gives the program a second private folder, as `destination`, for files the person keeps.
    pub makes_files: bool,
    pub limits: Limits,
    /// Check what the page asked for and build the program's settings from it.
    /// The source and the output folder are added later and cannot be set here.
    pub settings: fn(&Value, &About) -> StudioResult<Value>,
    /// Bytes this will probably write. Checked against the free space before it starts.
    pub need: fn(&Value, &About) -> u64,
    /// Turn the program's answer into plain words and safe file names.
    pub result: fn(&Value, &About, &Path) -> StudioResult<Value>,
}

const MB: u64 = 1024 * 1024;
const REPORT: Limits = Limits { memory: 4096 * MB, processes: 12, output: 64 * MB, reserve: 512 * MB, idle: 300. };
pub(crate) const TOOLS: &[Tool] = &[
    Tool {
        id: "shots", program: "media-tools", preset: "shots", stage: "Looking for cuts",
        takes: Takes::Clip, source: "file", makes_files: false, limits: REPORT, settings: nothing, need: little, result: shots,
    },
    Tool {
        id: "check", program: "media-tools", preset: "qc", stage: "Checking the whole file",
        takes: Takes::Export, source: "file", makes_files: false, limits: REPORT, settings: check, need: little, result: checked,
    },
    Tool {
        id: "versions", program: "media-deliver", preset: "deliver", stage: "Getting ready",
        takes: Takes::Export, source: "file", makes_files: true,
        limits: Limits { memory: 16384 * MB, processes: 24, output: 200 * 1024 * MB, reserve: 4096 * MB, idle: 300. },
        settings: versions, need: room, result: delivered,
    },
    Tool {
        id: super::speech::TOOL, program: "media-transcript", preset: "transcribe", stage: "Listening",
        takes: Takes::Clip, source: "source", makes_files: false,
        // It listens to two minutes at a time, and a slow computer says nothing in between.
        limits: Limits { memory: 16384 * MB, processes: 24, output: 512 * MB, reserve: 512 * MB, idle: 1800. },
        settings: super::speech::settings, need: little, result: super::speech::heard,
    },
    Tool {
        id: super::cut::PAUSES, program: "media-textedit", preset: "silence", stage: "Measuring the sound",
        takes: Takes::Clip, source: "file", makes_files: false, limits: REPORT,
        settings: super::cut::settings, need: little, result: super::cut::pauses,
    },
];
pub(crate) fn find(id: &str) -> StudioResult<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id).ok_or("Choose a tool in Studio.".into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}
fn nothing(asked: &Value, _: &About) -> StudioResult<Value> {
    serde_json::from_value::<Nothing>(asked.clone()).map_err(|_| "This tool has no settings.")?;
    Ok(json!({}))
}
fn little(_: &Value, _: &About) -> u64 { 0 }
fn check(asked: &Value, about: &About) -> StudioResult<Value> {
    nothing(asked, about)?;
    Ok(json!({"expect_video":about.video,"expect_audio":about.audio}))
}

const PLACES: &[(&str, &str)] = &[
    ("youtube-1080p", "YouTube 1080p"),
    ("youtube-4k", "YouTube 4K"),
    ("vertical", "Vertical short"),
    ("square", "Square"),
    ("podcast", "Podcast sound"),
    ("master", "High-quality copy"),
];
fn place(id: &str) -> &str {
    PLACES.iter().find(|p| p.0 == id).map_or(id, |p| p.1)
}
/// "vertical: Encoding" in the words the person chose it by.
pub(crate) fn stage(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).take(80).collect();
    match clean.split_once(": ") {
        Some((name, rest)) => format!("{}: {rest}", place(name)),
        None => clean,
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Framing { Fill, Fit, Blur }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Versions {
    places: Vec<String>,
    framing: Framing,
}
fn versions(asked: &Value, about: &About) -> StudioResult<Value> {
    let v: Versions = serde_json::from_value(asked.clone()).map_err(|_| "Choose the versions to make.")?;
    let known = v.places.iter().all(|p| PLACES.iter().any(|k| k.0 == p));
    let unique: std::collections::HashSet<_> = v.places.iter().collect();
    if v.places.is_empty() || !known || unique.len() != v.places.len() {
        return Err("Choose the versions to make.".into());
    }
    if !about.audio && v.places.iter().any(|p| p == "podcast") {
        return Err("This export has no sound, so it cannot become a podcast.".into());
    }
    if about.silent && v.places.iter().any(|p| p == "podcast") {
        return Err("This export is silent, so it cannot become a podcast.".into());
    }
    if !about.video && v.places.iter().any(|p| p != "podcast") {
        return Err("This export has no picture. Choose the podcast version.".into());
    }
    let fit = match v.framing { Framing::Fill => "fill", Framing::Fit => "fit", Framing::Blur => "blur" };
    let targets: Vec<_> = v.places.iter().map(|p| json!({"preset":p,"fit":fit})).collect();
    Ok(json!({"title":about.title,"targets":targets,"encoder":"auto"}))
}

/// A real ProRes master of a detailed 4K film was 0.46 bytes for each pixel of
/// each frame. The others are generous for the sizes these presets make.
fn room(asked: &Value, about: &About) -> u64 {
    let fps = if about.fps > 0. { about.fps } else { 30. };
    let bytes = |place: &str| {
        let (pixels, each) = match place {
            "podcast" => return 40_000.,
            "master" => (about.width as f64 * about.height as f64 * fps, 0.5),
            "youtube-4k" => (3840. * 2160. * fps.min(60.), 0.06),
            "square" => (1080. * 1080. * fps.min(60.), 0.06),
            _ => (1920. * 1080. * fps.min(60.), 0.06),
        };
        pixels * each + 300_000.
    };
    let each: f64 = asked["places"].as_array().into_iter().flatten().filter_map(Value::as_str).map(bytes).sum();
    (each * about.seconds.max(0.)) as u64
}

/// A program's message in words a person can act on.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Why {
    pub text: String,
    /// The program's own words, without paths, for the curious.
    pub detail: Option<String>,
    /// The source cannot be opened, so trying again will not help.
    pub unreadable: bool,
}
pub(crate) fn explain(takes: Takes, raw: &str) -> Why {
    let raw = super::run::plain(raw, &[]);
    let has = |words: &[&str]| words.iter().any(|w| raw.contains(w));
    if has(&["Cannot read this media", "moov atom", "Invalid data found", "no frames that can be read"]) {
        let text = match takes {
            Takes::Export => "This export is damaged and cannot be opened. Export it again.",
            Takes::Clip => "Studio cannot read this file. It may be damaged.",
        };
        return Why { text: text.into(), detail: Some(raw), unreadable: true };
    }
    if has(&["has no sound to transcribe"]) {
        return Why { text: super::speech::SILENT.into(), detail: None, unreadable: true };
    }
    if has(&["has no sound to check", "has no sound track"]) {
        return Why { text: "This clip has no sound, so it has no pauses.".into(), detail: None, unreadable: true };
    }
    let text = if has(&["No speech engine is installed", "No speech model is installed", "complete speech model", "LOGICCUT_SPEECH_ENGINE"]) {
        super::speech::NOT_READY
    } else if has(&["Python is installed but cannot start"]) {
        "The Python that runs speech recognition cannot start. Repair it, or choose another one."
    } else if has(&["The job to continue"]) {
        "Studio could not continue the earlier work. Try again to start over."
    } else if has(&["speech engine stopped", "speech engine took too long", "speech engine gave", "speech engine cannot start"]) {
        "Speech recognition stopped before it finished. Close other large programs and try again."
    } else if has(&["too long for Windows"]) {
        "The movie title is too long for the file names. Use a shorter title and export again."
    } else if has(&["FFmpeg failed", "Cannot start FFmpeg", " @ ", "os error", "Cannot write", "Cannot save", "Cannot create"]) {
        "Studio could not finish this file. Check the free space on this drive and try again."
    } else {
        return Why { text: raw, ..Why::default() };
    };
    Why { text: text.into(), detail: Some(raw), unreadable: false }
}

pub(super) const UNREADABLE: &str = "The tool finished but its answer could not be read. Try again.";
#[derive(Deserialize)]
struct Boundary {
    time: f64,
    #[serde(rename = "type")]
    kind: String,
    start: f64,
    end: f64,
    sure: bool,
}
fn shots(raw: &Value, _: &About, _: &Path) -> StudioResult<Value> {
    let found: Vec<Boundary> = serde_json::from_value(raw["boundaries"].clone()).map_err(|_| UNREADABLE)?;
    let length = raw["duration"].as_f64().filter(|d| *d > 0.).ok_or(UNREADABLE)?;
    let cuts: Vec<_> = found.iter().take(20000)
        .filter(|b| [b.time, b.start, b.end].iter().all(|t| t.is_finite() && *t >= 0.))
        // A steady zoom can look like a dissolve, so only a hard cut is ever sure.
        .map(|b| json!({"time":b.time,"start":b.start,"end":b.end,"sure":b.sure && b.kind == "cut",
            "kind":match b.kind.as_str() { "dissolve" => "Dissolve", "fade" => "Fade", _ => "Cut" }}))
        .collect();
    Ok(json!({"duration":length,"cuts":cuts,"more":found.len() > 20000}))
}

fn seconds(n: f64) -> String {
    let n = (n * 10.).round() / 10.;
    if n >= 60. { return format!("{}:{:02} minutes", n as u64 / 60, n as u64 % 60); }
    format!("{n} second{}", if n == 1. { "" } else { "s" })
}
/// What was looked at, in words that are true whatever was found.
fn checked(raw: &Value, about: &About, _: &Path) -> StudioResult<Value> {
    let file = raw["files"].get(0).ok_or(UNREADABLE)?;
    let flags = file["flags"].as_array().ok_or(UNREADABLE)?;
    let has = |kind: &str| flags.iter().any(|f| f["type"] == kind);
    let several = flags.iter().any(|f| f["audio_track"].as_u64().is_some_and(|n| n > 0));
    let found: Vec<_> = flags.iter().take(2000).map(|f| {
        let mut text = match f["type"].as_str().unwrap_or("") {
            "black" => "The picture is black",
            "frozen" => "The picture does not move",
            "silence" => "Silent",
            "clipping" => "The sound is distorted from being too loud",
            "cut_short" => "The sound ends before it should",
            "length_mismatch" => "The picture and the sound have different lengths",
            "missing_video" => "The picture is missing",
            "missing_audio" => "The sound is missing",
            "missing_media" => "The file is no longer there",
            "unreadable_media" => "The file cannot be opened",
            "damaged_media" => "Part of the file is damaged",
            _ => "Something else needs a look",
        }.to_owned();
        if several {
            if let Some(n) = f["audio_track"].as_u64() { text += &format!(" on sound track {}", n + 1); }
        }
        // "Silent" alone reads like the whole film.
        if let (true, Some(a), Some(b)) = (f["type"] == "silence", f["start"].as_f64(), f["end"].as_f64()) {
            text += &format!(" for {}", seconds(b - a));
        }
        json!({"text":text,"start":f["start"].as_f64(),"end":f["end"].as_f64()})
    }).collect();
    if has("unreadable_media") || has("missing_media") {
        return Ok(json!({"found":found,"checked":[],
            "unchecked":["The picture and the sound, because the file could not be opened"]}));
    }
    let (video, audio) = (about.video && !has("missing_video"), about.audio && !has("missing_audio"));
    let mut done = vec!["Reading the whole file"];
    let mut not = Vec::new();
    if video { done.push("Black or frozen picture"); } else { not.push("The picture. This file has none"); }
    if audio { done.push("Silence, distortion and sound that ends early"); } else { not.push("The sound. This file has none"); }
    if video && audio { done.push("Picture and sound length"); }
    if video { not.push("Picture that was cut short"); }
    if audio { not.extend(["Very slight distortion", "Overall loudness"]); }
    not.push("Focus, color, spelling and lip sync");
    Ok(json!({"found":found,"checked":done,"unchecked":not,"duration":file["duration"].as_f64()}))
}

/// A finished file directly inside this job's own folder, and nothing else.
pub(crate) fn owned(folder: &Path, name: &str) -> StudioResult<std::path::PathBuf> {
    let gone = "This version is no longer in the Studio library.";
    let item = Path::new(name);
    if item.file_name().and_then(|n| n.to_str()) != Some(name) || name.contains([':', '/', '\\']) {
        return Err(gone.into());
    }
    // Its files, the job's folder or the folder of all jobs can become a link.
    if folder.ancestors().take(3).any(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink())) {
        return Err(crate::linked_media::LINKED.into());
    }
    let file = folder.join(name).canonicalize().map_err(|_| gone)?;
    let extension = file.extension().and_then(|e| e.to_str()).unwrap_or("");
    if file.parent() != Some(folder.canonicalize().map_err(|_| gone)?.as_path())
        || !file.is_file()
        || !["mp4", "mov", "mp3"].contains(&extension)
    {
        return Err(gone.into());
    }
    Ok(folder.join(name))
}
/// Make sure the file is on the disk, not only in memory, before it is called done.
fn flushed(file: &Path) -> std::io::Result<u64> {
    let file = std::fs::File::options().write(true).open(file)?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}
const PART: &str = ".logiccut-part.";
/// Versions that were finished before the job stopped. The program gives a file
/// its real name only after it has checked it, so those are safe to keep.
pub(crate) fn kept(asked: &Value, folder: &Path) -> Value {
    let places: Vec<&str> = asked["places"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut files: Vec<(usize, Value)> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok().filter(|n| !n.contains(PART))?;
        let at = name.rsplit_once("_v").and_then(|(head, _)| places.iter().position(|p| head.ends_with(&format!("_{p}"))))?;
        if !e.file_type().ok()?.is_file() { return None; }
        let bytes = flushed(&owned(folder, &name).ok()?).ok().filter(|b| *b > 0)?;
        Some((at, json!({"name":name,"label":place(places[at]),"place":places[at],"bytes":bytes,"notes":[]})))
    }).collect();
    if files.is_empty() { return Value::Null; }
    files.sort_by_key(|f| f.0);
    json!({"files":files.into_iter().map(|f| f.1).collect::<Vec<_>>(),"failed":[]})
}
fn delivered(raw: &Value, _: &About, folder: &Path) -> StudioResult<Value> {
    let label = |v: &Value| place(v["target"].as_str().unwrap_or("Version")).to_owned();
    let mut files = Vec::new();
    for f in raw["files"].as_array().ok_or(UNREADABLE)? {
        let name = f["file"].as_str().ok_or(UNREADABLE)?;
        let size = flushed(&owned(folder, name)?).map_err(|_| "A finished version could not be saved safely. Check the drive and try again.")?;
        if f["bytes"].as_u64() != Some(size) {
            return Err("A finished version changed before it could be recorded. Try again.".into());
        }
        let c = &f["checked"];
        let mut notes: Vec<String> = f["notes"].as_array().into_iter().flatten()
            .filter_map(|n| n.as_str())
            // The program says master. Here that is the name of one of the choices.
            .map(|n| super::run::plain(n, &[folder]).replace("The master", "Your export").replace("the master", "your export")).collect();
        // The one note that matters is shown. The rest is one step away.
        let cut = notes.iter().position(|n| n.contains("% of the picture is cut off")).map(|i| notes.remove(i));
        if f["loudness_on_target"] == false && f["loudness"]["note"].is_null() {
            notes.push("The sound could not reach the usual loudness for this place.".into());
        }
        files.push(json!({"name":name,"label":label(f),"place":f["target"].as_str(),"bytes":size,"sha256":f["sha256"].as_str(),"width":c["width"].as_u64(),
            "height":c["height"].as_u64(),"duration":c["duration"].as_f64(),"notes":notes,"cut":cut}));
    }
    let failed: Vec<_> = raw["failed"].as_array().into_iter().flatten()
        .map(|f| {
            let why = explain(Takes::Export, f["error"].as_str().unwrap_or("It could not be made."));
            json!({"label":label(f),"error":why.text,"detail":why.detail})
        })
        .collect();
    if files.is_empty() && failed.is_empty() { return Err(UNREADABLE.into()); }
    Ok(json!({"files":files,"failed":failed}))
}

#[cfg(all(test, windows))]
#[path = "job_link_tests.rs"]
mod link_tests;
#[cfg(test)]
mod tests {
    use super::*;
    fn about(video: bool, audio: bool) -> About { About { title: "Film".into(), video, audio, ..About::default() } }
    #[test]
    fn only_listed_tools_and_listed_settings_are_accepted() {
        for name in ["", "qc", "deliver", "archive", "media-tools", "../shots", "cmd.exe"] {
            assert!(find(name).is_err(), "{name}");
        }
        let versions = find("versions").unwrap().settings;
        let good = json!({"places":["vertical","podcast"],"framing":"blur"});
        let made = versions(&good, &about(true, true)).unwrap();
        assert_eq!(made["targets"][0], json!({"preset":"vertical","fit":"blur"}));
        assert_eq!(made.as_object().unwrap().len(), 3);
        for bad in [
            json!(null), json!({"places":[],"framing":"fit"}), json!({"places":["tiktok"],"framing":"fit"}),
            json!({"places":["square","square"],"framing":"fit"}), json!({"places":["square"],"framing":"stretch"}),
            json!({"places":["square"],"framing":"fit","destination":"C:/Windows"}),
            json!({"places":["square"],"framing":"fit","file":"C:/a.mp4"}), json!({"places":["square"],"framing":"fit","encoder":"x"}),
        ] {
            assert!(versions(&bad, &about(true, true)).is_err(), "{bad}");
        }
        assert!(versions(&good, &about(true, false)).is_err());
        assert!(versions(&good, &about(false, true)).is_err());
        let silent = About { silent: true, ..about(true, true) };
        assert!(versions(&good, &silent).unwrap_err().contains("silent"));
        assert!(versions(&json!({"places":["vertical"],"framing":"blur"}), &silent).is_ok());
        for id in ["shots", "check"] {
            let f = find(id).unwrap().settings;
            assert!(f(&json!({}), &about(true, true)).is_ok());
            assert!(f(&json!({"file":"C:/private.mp4"}), &about(true, true)).is_err());
        }
    }
    #[test]
    fn a_check_says_what_it_did_not_look_at() {
        let run = |flags: Value, a: About| checked(&json!({"files":[{"duration":4.0,"flags":flags}]}), &a, Path::new("")).unwrap();
        let clean = run(json!([]), about(true, true));
        assert_eq!(clean["found"], json!([]));
        assert!(clean["unchecked"].to_string().contains("lip sync") && clean["unchecked"].to_string().contains("slight distortion"));
        let silent = run(json!([{"type":"missing_audio"}]), about(true, true));
        assert!(silent["unchecked"].to_string().contains("The sound. This file has none"));
        assert!(!silent["checked"].to_string().contains("Silence"));
        // Words that stay true when the thing that was looked at is wrong.
        let uneven = run(json!([{"type":"length_mismatch"},{"type":"damaged_media"},{"type":"silence","start":1.0,"end":3.0}]), about(true, true));
        assert_eq!(uneven["checked"], json!(["Reading the whole file","Black or frozen picture","Silence, distortion and sound that ends early","Picture and sound length"]));
        assert_eq!(uneven["found"][2]["text"], "Silent for 2 seconds");
        let broken = run(json!([{"type":"unreadable_media","detail":"x"}]), about(true, true));
        assert_eq!(broken["checked"], json!([]));
        assert!(checked(&json!({}), &about(true, true), Path::new("")).is_err());
    }
    #[test]
    fn only_a_hard_cut_is_ever_sure() {
        let mark = |kind: &str, sure: bool| json!({"time":1.0,"type":kind,"start":1.0,"end":1.0,"sure":sure});
        let r = shots(&json!({"duration":4.0,"boundaries":[mark("cut", true),mark("dissolve", true),mark("fade", true),mark("cut", false)]}), &about(true, true), Path::new("")).unwrap();
        assert_eq!(r["cuts"].as_array().unwrap().iter().map(|c| c["sure"] == true).collect::<Vec<_>>(), [true, false, false, false]);
    }
    #[test]
    fn a_program_message_becomes_plain_words() {
        let raw = r"Cannot read this media: [mov,mp4 @ 0000027f] moov atom not found C:\Users\Jo Smith\Broken.mp4: Invalid data found when processing input";
        for (takes, part) in [(Takes::Export, "Export it again"), (Takes::Clip, "may be damaged")] {
            let why = explain(takes, raw);
            assert!(why.unreadable && why.text.contains(part), "{why:?}");
            assert!(!why.detail.unwrap().contains("Jo Smith"));
        }
        assert_eq!(explain(Takes::Clip, "Try a shorter file.").text, "Try a shorter file.");
        let other = explain(Takes::Export, "FFmpeg failed: [h264 @ 0x1] no");
        assert!(!other.unreadable && !other.text.contains("FFmpeg") && other.detail.is_some());
    }
    #[test]
    fn speech_problems_say_what_to_do() {
        for raw in ["No speech engine is installed. Install faster-whisper for Python, or set LOGICCUT_PYTHON to one that has it.",
            "No speech model is installed. Add one, or set LOGICCUT_SPEECH_MODEL to its folder.", "That folder does not hold a complete speech model"] {
            assert_eq!(explain(Takes::Clip, raw).text, super::super::speech::NOT_READY);
        }
        let silent = explain(Takes::Clip, "This recording has no sound to transcribe");
        assert!(silent.unreadable && silent.text.contains("no sound"));
        let ended = explain(Takes::Clip, "The speech engine stopped. Finished parts are kept. Run this job again to continue.");
        assert!(!ended.text.contains("kept") && ended.detail.is_some());
    }
    #[test]
    fn a_long_4k_master_is_measured_before_it_starts() {
        let film = About { seconds: 3600., width: 3840, height: 2160, fps: 30., ..about(true, true) };
        let gb = |places: Value| room(&json!({"places":places}), &film) / 1_000_000_000;
        // The real program wrote about 114 MB a second for this size.
        assert!((410..480).contains(&gb(json!(["master"]))), "{}", gb(json!(["master"])));
        assert!(gb(json!(["youtube-1080p"])) < 20 && gb(json!(["podcast"])) == 0);
        assert_eq!(room(&json!({"places":["master"]}), &about(true, true)), 0);
    }
    #[test]
    fn a_result_can_only_name_a_file_in_its_own_folder() {
        let d = tempfile::tempdir().unwrap();
        let folder = d.path().join("files");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("film.mp4"), b"film").unwrap();
        std::fs::write(folder.join("list.json"), b"{}").unwrap();
        std::fs::write(d.path().join("other.mp4"), b"film").unwrap();
        assert!(owned(&folder, "film.mp4").is_ok());
        for bad in ["../other.mp4", "..\\other.mp4", "list.json", "missing.mp4", "", "..", "film.mp4:x"] {
            assert!(owned(&folder, bad).is_err(), "{bad}");
        }
        let raw = |name: &str, bytes: u64| json!({"files":[{"target":"square","file":name,"bytes":bytes,"checked":{}}],"failed":[]});
        assert_eq!(delivered(&raw("film.mp4", 4), &about(true, true), &folder).unwrap()["files"][0]["label"], "Square");
        assert!(delivered(&raw("film.mp4", 5), &about(true, true), &folder).is_err());
        assert!(delivered(&raw("../other.mp4", 4), &about(true, true), &folder).is_err());
    }
}
