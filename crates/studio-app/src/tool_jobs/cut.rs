//! Cutting words out of the movie, and finding its pauses. The program measures and calculates.
//! Nothing here changes the movie: the page does that, in one step that can be undone.
use super::{apart, carry, discard, fresh, is_link, run, speech, tools::{explain, About, Takes, UNREADABLE}, Desk, Record, Status, GONE};
use crate::{movie::handoff, programs, StudioResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::Path, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}};
use uuid::Uuid;

pub(super) const PAUSES: &str = "pauses";
const PROGRAM: &str = "media-textedit";
const LEVELS: &str = "levels.bin";
const MOST: usize = 5000;
const CHOOSE: &str = "Select the words to cut first.";
const CHANGED: &str = "These words changed. Select them again.";
const STOPPED: &str = "Cancelled. Nothing was changed.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    /// The finished job that heard the words.
    id: String,
    /// Words by their number as they were heard, so a typed word before them cannot move the choice.
    words: Vec<usize>,
    #[serde(default)]
    typed: Vec<(f64, f64, String)>,
    /// Of the movie. A recording with a frame rate of its own keeps that one.
    fps: f64,
    /// Seconds that stay on each side.
    #[serde(default = "room")]
    room: f64,
}
fn room() -> f64 { 0.08 }

/// Every word that can be heard, in order, and which of them go as [first, after last].
/// A word that was only taken out of the captions is still in the sound, so it is in here.
fn spoken(result: &Value, edits: &Value, a: &Asked) -> StudioResult<(Vec<Value>, Vec<[usize; 2]>)> {
    let heard = result["words"].as_array().ok_or(UNREADABLE)?;
    if a.words.iter().any(|i| *i >= heard.len()) { return Err(CHANGED.into()); }
    let picked: std::collections::HashSet<_> = a.words.iter().collect();
    let mut all = heard.iter().enumerate()
        .map(|(i, w)| Some((w[1].as_f64()?, w[2].as_f64()?, w[0].as_str()?.to_owned(), picked.contains(&i))))
        .collect::<Option<Vec<_>>>().ok_or(UNREADABLE)?;
    let mut left: Vec<_> = a.typed.iter().collect();
    for x in speech::Edits::of(edits)?.add {
        let at = left.iter().position(|y| (x.0 - y.0).abs() < 1e-6 && (x.1 - y.1).abs() < 1e-6 && x.2 == y.2.trim());
        if let Some(at) = at { left.remove(at); }
        all.push((x.0, x.1, x.2, at.is_some()));
    }
    if !left.is_empty() { return Err(CHANGED.into()); }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ranges: Vec<[usize; 2]> = Vec::new();
    for i in (0..all.len()).filter(|i| all[*i].3) {
        match ranges.last_mut() { Some(r) if r[1] == i => r[1] = i + 1, _ => ranges.push([i, i + 1]) }
    }
    if ranges.is_empty() { return Err(CHOOSE.into()); }
    Ok((all.into_iter().map(|w| json!({"text":w.2,"start":w.0,"end":w.1})).collect(), ranges))
}

/// What no part of the edit plays, also before the first part and after the last. In seconds of the
/// recording, and whether the cut goes through sound.
fn gone(edit: &Value) -> Option<Vec<(f64, f64, bool)>> {
    let (media, line) = (&edit["media"], &edit["timeline"]);
    let fps = media["rate"][0].as_f64()? / media["rate"][1].as_f64()?;
    let end = media["frames"].as_i64()?;
    let (mut at, mut out) = (0, Vec::new());
    for (i, s) in line["segments"].as_array()?.iter().enumerate() {
        let (from, frames) = (s["source"].as_i64()?, s["frames"].as_i64()?);
        if from > at { out.push((at as f64 / fps, from as f64 / fps, i > 0 && line["joins"][i - 1]["rough"] == true)); }
        at = at.max(from + frames);
    }
    if end > at { out.push((at as f64 / fps, end as f64 / fps, false)); }
    Some(out)
}

/// The recording is measured once. What was measured stays with its words and goes with them.
fn keep(made: &Path, folder: &Path) {
    let files = folder.join("files");
    if apart(folder).is_err() { return; }
    let _ = fs::create_dir(&files);
    if !is_link(&files) { let _ = fs::rename(made, files.join(LEVELS)); }
}

/// The settings, the job's folder and a way to stop it.
pub(super) type Go = fn(&Path, &Path, &Value, &AtomicBool) -> Result<Value, run::Stopped>;
pub(super) fn go(root: &Path, folder: &Path, settings: &Value, stop: &AtomicBool) -> Result<Value, run::Stopped> {
    let work = folder.join("work");
    let limits = run::Limits { memory: 4 << 30, processes: 6, output: 256 << 20, reserve: 64 << 20, idle: 300. };
    let cmd = run::command(&speech::tool(root, PROGRAM)?, "edit", &work, &programs::find("ffmpeg"))?;
    run::run(cmd, settings.to_string().into_bytes(), folder, &work, limits, stop, &Mutex::default()).0
}

impl Desk {
    /// Only the newest question counts. An older one that still measures stops.
    fn quick(&self) -> StudioResult<Arc<AtomicBool>> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut shelf = self.0.lock().map_err(|_| "Reopen Studio before continuing.")?;
        if let Some(old) = shelf.quick.replace(stop.clone()) { old.store(true, Ordering::Release); }
        Ok(stop)
    }
    pub(super) fn stop_cut(&self) -> StudioResult<Value> {
        if let Some(old) = self.0.lock().map_err(|_| "Reopen Studio before continuing.")?.quick.take() { old.store(true, Ordering::Release); }
        Ok(json!({"stopped":true}))
    }
    /// Which times go when these words are cut. It does not wait behind a long job in the list and
    /// leaves no record.
    pub(super) fn cut(&self, root: &Path, project: &str, args: &Value, go: Go) -> StudioResult<Value> {
        let a: Asked = serde_json::from_value(args.clone()).map_err(|_| CHOOSE)?;
        if !(1. ..=240.).contains(&a.fps) || !(0. ..=1.).contains(&a.room) { return Err(CHOOSE.into()); }
        let list = self.heard(root, project, &json!(a.id))?;
        let edits = carry::merged(&list).map(|m| m.0);
        let (home, record) = list.into_iter().next_back().ok_or(GONE)?;
        let (words, ranges) = spoken(&record.result, edits.as_ref().unwrap_or(&record.edits), &a)?;
        let source = handoff::linked(&record.source)?;
        let mut settings = json!({"file":source.path(),"track":speech::track(&record.asked),"fps":a.fps,"handle":a.room,"words":words,"ops":[{"op":"remove","ranges":ranges}]});
        let known = home.join("files").join(LEVELS);
        // The program looks inside and measures again when it belongs to another state of the file.
        if apart(&home).is_ok() && !is_link(&home.join("files")) && known.is_file() { settings["levels"] = json!(known); }
        let stop = self.quick()?;
        let (_, folder, hold) = fresh(root)?;
        let answer = go(root, &folder, &settings, &stop).map(|answer| {
            let work = folder.join("work");
            let edit = fs::read(work.join("edit.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            if work.join(LEVELS).is_file() { keep(&work.join(LEVELS), &home); }
            (answer, edit)
        });
        let _ = discard(&folder, hold);
        let (answer, edit) = answer.map_err(|why| match why {
            run::Stopped::Failed(raw) if raw.contains("remove the whole recording") => "That would remove everything. Delete the clip instead.".into(),
            run::Stopped::Failed(raw) => explain(Takes::Clip, &raw).text,
            _ => STOPPED.to_owned(),
        })?;
        source.verify()?;
        let gone = edit.as_ref().and_then(gone).ok_or(UNREADABLE)?;
        Ok(json!({"gone":gone,"seconds":answer["seconds_removed"],"uneven":answer["variable_frame_rate"] == true,"damaged":!answer["warning"].is_null()}))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pauses {
    #[serde(default)]
    track: u8,
    /// Seconds: what counts as a pause, and what is left of one between words and between sentences.
    shortest: f64,
    keep: f64,
    sentence: f64,
    /// Music counts as silence.
    #[serde(default)]
    music: bool,
    /// The person has seen that most of the recording would go.
    #[serde(default)]
    sure: bool,
    /// The finished job that heard the words. Without it the pauses are found by the sound alone.
    #[serde(default)]
    words: Option<String>,
}
fn asked(value: &Value) -> StudioResult<Pauses> {
    let p: Pauses = serde_json::from_value(value.clone()).map_err(|_| "Choose which pauses to look for.")?;
    let good = p.track <= 63 && (0.2..=30.).contains(&p.shortest) && [p.keep, p.sentence].iter().all(|k| (0.1..=10.).contains(k))
        && p.words.as_ref().is_none_or(|w| Uuid::parse_str(w).is_ok());
    if good { Ok(p) } else { Err("Choose which pauses to look for.".into()) }
}
pub(super) fn settings(value: &Value, about: &About) -> StudioResult<Value> {
    let p = asked(value)?;
    if !about.audio { return Err("This clip has no sound, so it has no pauses.".into()); }
    Ok(json!({"track":p.track,"min_silence":p.shortest,"keep_pause":p.keep,"sentence_pause":p.sentence,"cut_music":p.music,"confirm_large_cut":p.sure}))
}
/// Give the program the words of the same recording, and the places where words may have been missed.
/// A pause never goes through those. Without them it goes by the sound alone.
pub(super) fn prepare(folder: &Path, record: &Record, settings: &mut Value) {
    let Some(home) = words_of(folder, record) else { return };
    let Some(heard) = super::read(&home) else { return };
    let whole = Asked { id: String::new(), words: vec![0], typed: vec![], fps: 30., room: room() };
    if let Ok((words, _)) = spoken(&heard.result, &heard.edits, &whole) { settings["words"] = json!(words); }
    settings["protect"] = ["missed", "noisy"].iter().filter_map(|k| heard.result[k].as_array()).flatten().cloned().collect();
}
/// The same measuring serves the words of this recording.
pub(super) fn finish(folder: &Path, record: &Record) {
    let made = folder.join("work").join(LEVELS);
    if let Some(home) = words_of(folder, record).filter(|_| made.is_file()) { keep(&made, &home); }
}
fn words_of(folder: &Path, record: &Record) -> Option<std::path::PathBuf> {
    let p = asked(&record.asked).ok()?;
    let home = folder.parent()?.join(p.words?);
    let heard = super::read(&home)?;
    let fits = heard.tool == speech::TOOL && heard.status == Status::Done && heard.project == record.project
        && heard.of_same(&record.subject, &record.source, &record.about.title) && speech::track(&heard.asked) == p.track as u64;
    fits.then_some(home)
}

#[derive(Deserialize)]
struct Silence { start: f64, end: f64, cut: (f64, f64), sentence_end: bool, safe: bool, sound_on_tracks: Vec<usize> }
pub(super) fn pauses(raw: &Value, _: &About, _: &Path) -> StudioResult<Value> {
    let found: Vec<Silence> = serde_json::from_value(raw["silences"].clone()).map_err(|_| UNREADABLE)?;
    let length = raw["duration"].as_f64().filter(|d| *d > 0.).ok_or(UNREADABLE)?;
    let fits = |s: &Silence| s.start >= 0. && s.start <= s.cut.0 && s.cut.0 < s.cut.1 && s.cut.1 <= s.end && s.end <= length + 1.;
    if !found.iter().all(fits) { return Err(UNREADABLE.into()); }
    let list: Vec<_> = found.iter().take(MOST)
        .map(|s| json!([s.start, s.end, s.cut.0, s.cut.1, s.sentence_end as u8 + 2 * !s.safe as u8 + 4 * !s.sound_on_tracks.is_empty() as u8])).collect();
    let ask = &raw["needs_confirmation"];
    // The list is asked for twice a second, so a pause is its start, its end, what goes of it, and 1 for the
    // end of a sentence plus 2 for one to listen to plus 4 for sound on another track of the file.
    Ok(json!({"duration":length,"pauses":list,"more":found.len() > MOST,"left":raw["pauses_left_alone"],
        "most":(ask["reason"] == "large_cut").then(|| ask["seconds"].clone()),
        "notes":raw["warnings"].as_array().into_iter().flatten().filter_map(|w| w["code"].as_str()).collect::<Vec<_>>(),
        "unchecked":raw["tracks_not_checked"],"sounds":raw["background_sound"],"damaged":!raw["warning"].is_null()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn about(audio: bool) -> About { About { title: "Talk".into(), video: true, audio, ..About::default() } }
    fn ask(words: &[usize], typed: &[(f64, f64, &str)]) -> Asked {
        Asked { id: String::new(), words: words.to_vec(), typed: typed.iter().map(|t| (t.0, t.1, t.2.to_owned())).collect(), fps: 30., room: 0.08 }
    }
    fn talk() -> Value { json!({"duration":9.0,"words":[["one",0.5,0.9,0],["two",1.0,1.4,0],["three",3.0,3.4,1],["four",3.5,3.9,0]]}) }
    #[test]
    fn a_typed_word_never_moves_what_was_chosen() {
        let edits = json!({"fix":{"1":""},"add":[[2.0,2.5,"and a half"]]});
        let (list, ranges) = spoken(&talk(), &edits, &ask(&[2], &[])).unwrap();
        assert_eq!(list.iter().map(|w| w["text"].as_str().unwrap()).collect::<Vec<_>>(), ["one", "two", "and a half", "three", "four"]);
        assert_eq!(ranges, [[3, 4]], "three is the fourth word that can be heard");
        assert_eq!(spoken(&talk(), &Value::Null, &ask(&[2], &[])).unwrap().1, [[2, 3]]);
        assert_eq!(spoken(&talk(), &edits, &ask(&[3, 1, 2], &[(2.0, 2.5, "and a half")])).unwrap().1, [[1, 5]]);
        assert_eq!(spoken(&talk(), &edits, &ask(&[0, 3], &[])).unwrap().1, [[0, 1], [4, 5]]);
    }
    #[test]
    fn words_that_are_no_longer_there_are_refused() {
        let edits = json!({"fix":{},"add":[[2.0,2.5,"and a half"]]});
        assert_eq!(spoken(&talk(), &edits, &ask(&[4], &[])).unwrap_err(), CHANGED);
        assert_eq!(spoken(&talk(), &edits, &ask(&[1], &[(2.0, 2.5, "and a third")])).unwrap_err(), CHANGED);
        assert_eq!(spoken(&talk(), &edits, &ask(&[], &[(2.0, 2.5, "and a half"), (2.0, 2.5, "and a half")])).unwrap_err(), CHANGED);
        assert_eq!(spoken(&talk(), &edits, &ask(&[], &[])).unwrap_err(), CHOOSE);
    }
    #[test]
    fn what_goes_is_everything_that_no_part_plays() {
        let edit = |segments: Value, joins: Value| json!({"media":{"rate":[30000, 1001],"frames":300},"timeline":{"segments":segments,"joins":joins}});
        let s = |source: i64, frames: i64| json!({"source":source,"frames":frames});
        let t = |f: i64| f as f64 * 1001. / 30000.;
        let all = gone(&edit(json!([s(30, 60), s(120, 30)]), json!([{"rough":true}]))).unwrap();
        assert_eq!(all.len(), 3);
        for (got, want) in all.iter().zip([(t(0), t(30), false), (t(90), t(120), true), (t(150), t(300), false)]) {
            assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9 && got.2 == want.2, "{got:?} {want:?}");
        }
        assert!(gone(&edit(json!([s(0, 300)]), json!([]))).unwrap().is_empty());
        assert!(gone(&json!({"media":{}})).is_none());
    }
    #[test]
    fn only_listed_settings_reach_the_pause_finder() {
        let good = json!({"track":1,"shortest":0.75,"keep":0.35,"sentence":0.6});
        let made = settings(&good, &about(true)).unwrap();
        assert_eq!((&made["min_silence"], &made["confirm_large_cut"], &made["track"]), (&json!(0.75), &json!(false), &json!(1)));
        assert!(settings(&good, &about(false)).unwrap_err().contains("no sound"));
        for (key, value) in [("shortest", json!(0.1)), ("keep", json!(11)), ("sentence", json!(0)), ("track", json!(64)), ("words", json!("../x")), ("file", json!("C:/a.mp4")), ("margin_db", json!(3))] {
            let mut bad = good.clone();
            bad[key] = value;
            assert!(settings(&bad, &about(true)).is_err(), "{bad}");
        }
    }
    #[test]
    fn a_pause_that_needs_listening_says_so_and_no_path_is_passed_on() {
        let raw = |cut: Value| json!({"file":"C:/private/talk.mp4","levels":"C:/private/levels.bin","duration":60.0,"pauses_left_alone":3,"tracks_not_checked":[2],
            "silences":[{"start":4.0,"end":6.0,"cut":cut,"pause_kept":0.35,"sentence_end":true,"loudest_db":-50.0,"above_quietest_db":3.0,"safe":false,"listen":true,"sound_on_tracks":[1]}],
            "background_sound":[],"needs_confirmation":{"reason":"listen","seconds":1.6,"share":0.02,"listen":[[4.2,5.8]]},"warnings":[{"code":"listen_first","message":"Listen first"}],"warning":null});
        let got = pauses(&raw(json!([4.2, 5.8])), &about(true), Path::new("")).unwrap();
        assert!(!got.to_string().contains("private"));
        assert_eq!((&got["pauses"], &got["most"], &got["notes"]), (&json!([[4.0, 6.0, 4.2, 5.8, 7]]), &Value::Null, &json!(["listen_first"])));
        for bad in [json!([5.8, 4.2]), json!([3.9, 5.0]), json!([5.0, 6.1])] { assert!(pauses(&raw(bad), &about(true), Path::new("")).is_err()); }
        assert!(pauses(&json!({}), &about(true), Path::new("")).is_err());
    }
}
