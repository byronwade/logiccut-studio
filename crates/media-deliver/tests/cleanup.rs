mod common;
use common::*;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, time::{Duration, Instant}};

fn bytes(len: usize, mut seed: u64) -> Vec<u8> {
    seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
        v.extend_from_slice(&seed.to_le_bytes());
    }
    v.truncate(len);
    v
}
fn put(p: PathBuf, data: &[u8]) -> PathBuf {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, data).unwrap();
    p
}
fn project(title: &str, files: &[&Path]) -> Value {
    json!({"format": "logiccut.project/1", "paths": files.iter().enumerate().map(|(i, f)| (format!("a{i}"), json!(f))).collect::<serde_json::Map<_, _>>(),
        "movie": {"format": "logiccut.movie/1", "title": title, "rate": "25", "width": 1920, "height": 1080, "tracks": [{"id": format!("{title}-t")}],
            "assets": (0..files.len()).map(|i| json!({"id": format!("a{i}"), "name": "x"})).collect::<Vec<_>>(),
            "clips": (0..files.len()).map(|i| json!({"id": format!("{title}-{i}"), "track": format!("{title}-t"), "kind": "video", "asset": format!("a{i}"), "at": i * 25, "n": 25, "src": 1.0})).collect::<Vec<_>>()}})
}
fn name(v: &Value) -> String {
    Path::new(v["path"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned()
}
fn moves(p: &Value) -> BTreeMap<String, String> {
    p["moves"].as_array().unwrap().iter().map(|m| (name(m), m["kind"].as_str().unwrap().to_owned())).collect()
}
fn kept(p: &Value) -> BTreeMap<String, String> {
    p["kept"].as_array().unwrap().iter().map(|m| (name(m), m["reason"].as_str().unwrap().to_owned())).collect()
}
/// Every file's content, wherever it is, without its place.
fn contents(map: &BTreeMap<String, (Vec<u8>, std::time::SystemTime)>) -> Vec<(Vec<u8>, std::time::SystemTime)> {
    let mut v: Vec<_> = map.iter().filter(|(n, _)| !n.ends_with("moves.jsonl") && !n.ends_with("Read me.txt")).map(|(_, f)| f.clone()).collect();
    v.sort();
    v
}

struct Lab {
    dir: tempfile::TempDir,
    root: PathBuf,
    projects: Vec<PathBuf>,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Footage é");
    let at = |n: &str| root.join(n);
    let used = put(at("used/interview.mp4"), &bytes(300_000, 1));
    let second = put(at("used/interview b.mp4"), &bytes(300_000, 1)); // an exact copy both projects need
    put(at("used/interview.wav"), &bytes(50_000, 2)); // separate sound beside a used file
    put(at("used/interview.srt"), b"caption");
    put(at("downloads/interview (1).mp4"), &bytes(300_000, 1));
    put(at("downloads/interview (1).xmp"), b"notes");
    put(at("downloads/almost.mp4"), &{ let mut b = bytes(300_000, 1); b[150_000] ^= 1; b }); // one bit away from a copy
    put(at("old/unused.mov"), &bytes(200_000, 3));
    put(at("old/unused.mov.xmp"), b"grade");
    put(at("old/notes.txt"), b"my notes");
    put(at("old/other.prproj"), b"a project Studio cannot read");
    put(at("CARD/DCIM/100/C0001.MP4"), &bytes(90_000, 4));
    put(at("backup/C0001.MP4"), &bytes(90_000, 4));
    for i in 1..=8 {
        put(at(&format!("shot/f_{i:04}.png")), &bytes(9_000, if i < 5 { 5 } else { i })); // held frames repeat
        put(at(&format!("anim/g_{i:04}.png")), &bytes(9_100, 50 + i));
    }
    put(at("empty.mp4"), b"");
    fs::hard_link(&used, at("used/link.mp4")).unwrap();
    put(at("card copy.mov.logiccut-part"), &bytes(70_000, 6));
    let source = put(at("cam/big.mov"), &bytes(120_000, 7));
    let proxy = |folder: &str, source: &Path, stamp: (u64, i64)| {
        put(at(&format!("{folder}/proxy.mov")), &bytes(20_000, folder.len() as u64));
        put(at(&format!("{folder}/receipt.json")), json!({"preset": "proxy-make", "proxy": {"file": "proxy.mov", "bytes": 20_000},
            "source": {"path": source, "bytes": stamp.0, "modified_ms": stamp.1}}).to_string().as_bytes());
    };
    let now = source.metadata().unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    proxy("proxies/fresh", &source, (120_000, now));
    proxy("proxies/stale one", &source, (110_000, now));
    proxy("proxies/orphaned proxy", &at("cam/lost.mov"), (5, 5));
    let first = put(at("projects/first.json"), project("First", &[&used, &source, &at("anim/g_0001.png")]).to_string().as_bytes());
    let copy = put(at("projects/copy.json"), project("Copy of first", &[&used, &source, &at("anim/g_0001.png")]).to_string().as_bytes());
    let other = put(at("projects/second.json"), project("Second", &[&second, &at("gone.mp4")]).to_string().as_bytes());
    Lab { dir, root, projects: vec![first, copy, other] }
}
impl Lab {
    fn plan(&self, n: &str) -> (Value, PathBuf) {
        let out = self.dir.path().join(n);
        let p = job("cleanup-plan", &out, json!({"folders": [self.root], "projects": self.projects, "min_age_minutes": 0}));
        assert!(p["error"].is_null(), "{p}");
        (p, out.join("receipt.json"))
    }
}

#[test]
fn the_preview_is_exact_and_everything_comes_back() {
    let lab = lab();
    let before = snapshot(&lab.root);
    let (p, file) = lab.plan("plan");
    assert_eq!(snapshot(&lab.root), before, "a plan moves nothing");
    let want: BTreeMap<String, String> = [("interview (1).mp4", "duplicate"), ("C0001.MP4", "duplicate"), ("almost.mp4", "unused"), ("unused.mov", "unused"), ("empty.mp4", "unused"),
        ("card copy.mov.logiccut-part", "stale cache"), ("proxy.mov", "stale cache")].map(|(a, b)| (a.to_owned(), b.to_owned())).into();
    let mut got = moves(&p);
    // The eight frames of the sequence nobody uses go together, as unused media and not as copies of each other.
    let frames: Vec<_> = got.iter().filter(|(n, _)| n.starts_with("f_")).map(|(n, k)| (n.clone(), k.clone())).collect();
    assert!(frames.iter().all(|f| f.1 == "unused"), "{frames:?}");
    got.retain(|n, _| !n.starts_with("f_") );
    // Only the stale proxy goes. The fresh one is in use, and the last may be all that is left of its original.
    let proxies: Vec<_> = p["moves"].as_array().unwrap().iter().map(|m| m["path"].as_str().unwrap()).filter(|m| m.ends_with("proxy.mov")).collect();
    assert!(proxies.len() == 1 && proxies[0].contains("stale one"), "{proxies:?}");
    assert_eq!(got, want, "{:#}", p["kept"]);
    let k = kept(&p);
    for (n, why) in [("interview b.mp4", "Relink"), ("interview.wav", "shares its name"), ("link.mp4", "another name"), ("g_0002.png", "sequence"), ("C0001.MP4", "card")] {
        assert!(k.get(n).is_some_and(|r| r.contains(why)), "{n}: {:?}", k.get(n));
    }
    assert_eq!(p["missing_media"].as_array().unwrap().len(), 1);
    assert_eq!(p["same_edits"].as_array().unwrap().len(), 1, "{}", p["same_edits"]);
    assert_eq!(p["same_edits"][0].as_array().unwrap().len(), 2);

    let holding = lab.dir.path().join("hold");
    let a = job("cleanup-apply", &lab.dir.path().join("apply"), json!({"plan": file, "holding": holding}));
    assert_eq!(a["complete"], true, "{a}");
    let listed: Vec<String> = p["moves"].as_array().unwrap().iter().flat_map(|m| std::iter::once(m).chain(m["along"].as_array().unwrap())).map(|m| m["path"].as_str().unwrap().to_owned()).collect();
    let moved: Vec<String> = a["moved"].as_array().unwrap().iter().map(|m| m["from"].as_str().unwrap().to_owned()).collect();
    assert_eq!(listed, moved, "exactly the preview, nothing else");
    assert_eq!(a["bytes_moved"], p["bytes_to_free"]);
    assert!(moved.iter().any(|m| m.ends_with("interview (1).xmp")) && moved.iter().any(|m| m.ends_with("unused.mov.xmp")));
    let after = snapshot(&lab.root);
    assert_eq!(after.len() + moved.len(), before.len());
    assert!(after.iter().all(|(n, f)| before[n] == *f));
    assert_eq!(contents(&before), { let mut v = contents(&after); v.extend(contents(&snapshot(&holding))); v.sort(); v }, "every file still exists somewhere");
    // Every project still finds everything it found before.
    let again = lab.plan("again").0;
    assert_eq!(again["missing_media"], p["missing_media"]);

    let batch = a["holding"].as_str().unwrap();
    let look = job("cleanup-restore", &lab.dir.path().join("look"), json!({"holding": batch, "preview": true}));
    assert_eq!(look["restored"].as_array().unwrap().len(), moved.len());
    assert_eq!(snapshot(&lab.root), after);
    // Someone made a new file under an old name. It must win, and the held one must stay safe.
    let taken = lab.root.join("old/unused.mov");
    fs::write(&taken, "new work").unwrap();
    let r = job("cleanup-restore", &lab.dir.path().join("back"), json!({"holding": batch}));
    assert_eq!((&r["complete"], &r["still_held"]), (&json!(false), &json!(1)), "{r}");
    assert_eq!(fs::read(&taken).unwrap(), b"new work");
    fs::remove_file(&taken).unwrap();
    let r = job("cleanup-restore", &lab.dir.path().join("back2"), json!({"holding": batch}));
    assert_eq!((&r["complete"], &r["restored"].as_array().unwrap().len()), (&json!(true), &1), "{r}");
    assert_eq!(snapshot(&lab.root), before, "names, contents and dates are all as they were");
}

#[test]
fn changed_locked_and_unknown_things_stay_put() {
    let lab = lab();
    let (p, file) = lab.plan("plan");
    // The copy that was to stay is edited, a file is replaced, and another is open in a program.
    let card = lab.root.join("CARD/DCIM/100/C0001.MP4");
    let mut b = fs::read(&card).unwrap();
    b[45_000] ^= 1;
    let time = card.metadata().unwrap().modified().unwrap();
    fs::write(&card, b).unwrap();
    fs::File::options().write(true).open(&card).unwrap().set_modified(time).unwrap(); // even with its date put back
    fs::write(lab.root.join("downloads/almost.mp4"), "new").unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let open = fs::File::options().read(true).share_mode(1).open(lab.root.join("old/unused.mov")).unwrap();
    let a = job("cleanup-apply", &lab.dir.path().join("apply"), json!({"plan": file}));
    drop(open);
    let why: BTreeMap<String, String> = a["skipped"].as_array().unwrap().iter().map(|s| (name(s), s["reason"].as_str().unwrap().to_owned())).collect();
    assert_eq!(why.len(), 3, "{why:?}");
    assert!(why["C0001.MP4"].contains("changed") && why["almost.mp4"].contains("changed") && why["unused.mov"].contains("Another program"), "{why:?}");
    // The default holding folder is inside the searched folder, and is not searched again.
    assert!(a["holding"].as_str().unwrap().contains("LogicCut holding"));
    assert!(lab.plan("next").0["moves"].as_array().unwrap().iter().all(|m| !m["path"].as_str().unwrap().contains("LogicCut holding")));
    // A project saved after the plan was made may use anything.
    fs::write(&lab.projects[0], fs::read_to_string(&lab.projects[0]).unwrap() + " ").unwrap();
    let r = job("cleanup-apply", &lab.dir.path().join("late"), json!({"plan": file}));
    assert!(error(&r).contains("new plan"), "{r}");
    // Without projects nothing can be called unused. With an unreadable one nothing is planned at all.
    let r = job("cleanup-plan", &lab.dir.path().join("none"), json!({"folders": [lab.root], "min_age_minutes": 0}));
    assert!(!moves(&r).values().any(|k| k == "unused"), "{r}");
    let r = job("cleanup-plan", &lab.dir.path().join("bad"), json!({"folders": [lab.root], "projects": [lab.root.join("old/notes.txt")]}));
    assert!(r["error"].is_string());
    // New files are left alone by default.
    let r = job("cleanup-plan", &lab.dir.path().join("new"), json!({"folders": [lab.root], "projects": lab.projects}));
    assert_eq!(r["moves"], json!([]), "{r}");
    assert!(p["moves"].as_array().unwrap().len() > 5);
}

#[test]
fn choosing_some_and_named_caches() {
    let lab = lab();
    let cache = lab.dir.path().join("cache");
    let old = put(cache.join("wave.dat"), b"peaks");
    put(cache.join("new.dat"), b"peaks");
    put(cache.join("edit.prproj"), b"someone's project");
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(90 * 86400);
    for f in ["wave.dat", "edit.prproj"] {
        fs::File::options().write(true).open(cache.join(f)).unwrap().set_modified(long_ago).unwrap();
    }
    let out = lab.dir.path().join("p");
    let p = job("cleanup-plan", &out, json!({"folders": [lab.root], "caches": [cache], "projects": lab.projects, "min_age_minutes": 0}));
    let of = |n: &str| p["moves"].as_array().unwrap().iter().find(|m| name(m) == n).map(|m| m["id"].clone());
    assert!(of("wave.dat").is_some() && of("new.dat").is_none() && of("edit.prproj").is_none());
    let a = job("cleanup-apply", &lab.dir.path().join("a"), json!({"plan": out.join("receipt.json"), "holding": lab.dir.path().join("h"), "only": [of("wave.dat")]}));
    assert_eq!((a["moved"].as_array().unwrap().len(), old.exists()), (1, false), "{a}");
    let bad = job("cleanup-apply", &lab.dir.path().join("b"), json!({"plan": out.join("receipt.json"), "only": [9999]}));
    assert!(error(&bad).contains("no item"));
}

#[test]
fn being_killed_at_any_moment_loses_nothing() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    let used = put(root.join("used.mp4"), &bytes(4000, 1));
    for i in 0..3000u64 {
        put(root.join(format!("{:02}/clip {i}.mp4", i % 40)), &bytes(2000 + (i % 7) as usize, i / 2 + 10));
    }
    let projects = json!([project("P", &[&used])]);
    let before = snapshot(&root);
    let clock = Instant::now();
    let p = job("cleanup-plan", &d.path().join("plan"), json!({"folders": [root], "projects": projects, "min_age_minutes": 0}));
    assert_eq!(p["moves"].as_array().unwrap().len(), 3000);
    println!("plan of 3001 files: {:?}", clock.elapsed());
    let plan = d.path().join("plan/receipt.json");
    let hold = d.path().join("hold");
    let count = |p: &Path| fs::read_dir(p).map_or(0, |e| e.flatten().map(|e| if e.path().is_dir() { fs::read_dir(e.path()).unwrap().count() } else { 0 }).sum::<usize>());
    let mut stops = Vec::new();
    // 0 is killed while it is still starting. The rest are killed after that many files have moved.
    for (round, stop) in [0usize, 1, 150, 1200, 2500].into_iter().enumerate() {
        let batch = hold.join(format!("Cleanup {:03}", round + 1));
        let kill_after = |preset: &str, config: Value, ready: &dyn Fn() -> bool| {
            let mut child = start(preset, &d.path().join(format!("{preset}{round}")), &config);
            let begin = Instant::now();
            while !ready() && child.try_wait().unwrap().is_none() {
                assert!(begin.elapsed() < Duration::from_secs(60));
            }
            let _ = child.kill();
            child.wait().unwrap();
        };
        kill_after("cleanup-apply", json!({"plan": plan, "holding": hold}), &|| if stop == 0 { batch.exists() } else { count(&batch) >= stop });
        let there = count(&batch);
        stops.push(there);
        let now = { let mut v = contents(&snapshot(&root)); if batch.exists() { v.extend(contents(&snapshot(&batch))); } v.sort(); v };
        assert!(now == contents(&before), "stopped after {there} moves");
        assert_eq!(fs::read(&used).unwrap(), before["used.mp4"].0);
        if !batch.join("moves.jsonl").exists() || fs::read_to_string(batch.join("moves.jsonl")).unwrap().is_empty() {
            assert_eq!(snapshot(&root), before);
            continue;
        }
        // Stop the restore half way too, then finish it.
        if there > 100 {
            kill_after("cleanup-restore", json!({"holding": batch}), &|| count(&batch) < there / 2);
            println!("  restore stopped with {} of {there} still held", count(&batch));
        }
        let r = job("cleanup-restore", &d.path().join(format!("r{round}")), json!({"holding": batch}));
        assert_eq!((&r["complete"], &r["still_held"]), (&json!(true), &json!(0)), "{r}");
        assert!(snapshot(&root) == before, "not everything came back after {there} moves");
    }
    println!("killed after {stops:?} of 3000 moves");
    assert!(stops.iter().filter(|s| (1..3000).contains(*s)).count() >= 3, "the kills must land in the middle: {stops:?}");
    let a = job("cleanup-apply", &d.path().join("full"), json!({"plan": plan, "holding": hold}));
    let r = job("cleanup-restore", &d.path().join("fullback"), json!({"holding": a["holding"]}));
    println!("full run of 3000: apply {} s, restore {} s", a["seconds"], r["seconds"]);
    assert!(snapshot(&root) == before);
}

#[test]
fn restore_never_says_complete_with_files_still_held() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let used = aged(r.join("used.mp4"), b"used");
    for i in 0..5u8 {
        aged(r.join(format!("clip {i}.mp4")), &vec![i; 500 + i as usize]);
    }
    job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "projects": [listing("P", &[&used])]}));
    let a = job("cleanup-apply", &d.path().join("a"), json!({"plan": d.path().join("p/receipt.json"), "holding": d.path().join("h")}));
    assert_eq!(a["moved"].as_array().unwrap().len(), 5, "{a}");
    // One damaged line in the middle of the list.
    let list = Path::new(a["holding"].as_str().unwrap()).join("moves.jsonl");
    let mut lines: Vec<String> = fs::read_to_string(&list).unwrap().lines().map(str::to_owned).collect();
    lines[2].pop();
    fs::write(&list, lines.join("\n")).unwrap();
    let back = job("cleanup-restore", &d.path().join("b"), json!({"holding": a["holding"]}));
    let here = fs::read_dir(&r).unwrap().count();
    assert_eq!((here, &back["complete"], &back["still_held"], &back["unreadable_lines"]), (5, &json!(false), &json!(1), &json!(1)), "only the damaged line costs its file: {back}");
    let left = Path::new(back["problems"][0]["held_as"].as_str().unwrap());
    assert!(left.is_file() && back["problems"][0]["reason"].as_str().unwrap().contains("damaged"), "{back}");
    // Put back by hand, as the message says. A broken first line changes nothing about that.
    fs::rename(left, r.join("clip 1.mp4")).unwrap();
    lines[0].pop();
    fs::write(&list, lines.join("\n")).unwrap();
    let back = job("cleanup-restore", &d.path().join("c"), json!({"holding": a["holding"]}));
    assert_eq!((&back["complete"], &back["still_held"]), (&json!(true), &json!(0)), "{back}");
}

#[test]
fn a_letter_lost_from_an_old_path_does_not_misplace_the_file() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let used = aged(r.join("used.mp4"), b"used");
    let clips = ["day one/clip 1.mp4", "day two/clip 2.mp4"].map(|n| aged(r.join(n), n.as_bytes()));
    let before = snapshot(&r);
    job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "projects": [listing("P", &[&used])]}));
    for (n, (good, bad)) in [(r"\\clip 1.mp4", r"\\clip .mp4"), ("day one", "day ne")].into_iter().enumerate() {
        let a = job("cleanup-apply", &d.path().join(format!("a{n}")), json!({"plan": d.path().join("p/receipt.json"), "holding": d.path().join("h")}));
        let list = Path::new(a["holding"].as_str().unwrap()).join("moves.jsonl");
        let text = fs::read_to_string(&list).unwrap();
        assert_eq!(text.matches(good).count(), 1, "{text}");
        fs::write(&list, text.replace(good, bad)).unwrap();
        let b = job("cleanup-restore", &d.path().join(format!("b{n}")), json!({"holding": a["holding"]}));
        let mut expected = before.clone();
        expected.remove("day one/clip 1.mp4");
        assert!(snapshot(&r) == expected && !r.join("day ne").exists(), "a file or folder is in the wrong place: {b}");
        assert_eq!((&b["complete"], &b["still_held"], b["damaged_lines"].as_array().unwrap().len()), (&json!(false), &json!(1), 1), "{b}");
        let held = Path::new(b["problems"][0]["held_as"].as_str().unwrap());
        assert_eq!(fs::read(held).unwrap(), b"day one/clip 1.mp4", "held and named: {b}");
        fs::rename(held, &clips[0]).unwrap();
    }
}

#[test]
fn a_used_file_on_a_network_path_is_not_unused() {
    // The loopback share stands in for a mapped network drive. Without it there is nothing to test.
    let d = tempfile::tempdir().unwrap();
    aged(d.path().join("real/used.mp4"), b"used");
    aged(d.path().join("real/spare.mp4"), b"nobody uses this");
    let share = format!(r"\\localhost\{}", d.path().join("real").to_str().unwrap().replacen(':', "$", 1));
    let nas = d.path().join("nas");
    if !Path::new(&share).is_dir() || std::os::windows::fs::symlink_dir(&share, &nas).is_err() {
        println!("skipped: no loopback share here");
        return;
    }
    for place in ["real", "nas"] {
        let top = d.path().join(place);
        let p = job("cleanup-plan", &d.path().join(format!("p {place}")), json!({"folders": [top], "projects": [listing("P", &[&top.join("used.mp4")])]}));
        let spare = top.join("spare.mp4");
        assert_eq!(moving(&p), [spare.to_str().unwrap().replace('\\', "/")], "{place}: only the spare file, under the name the person knows");
        // What moves has to be able to come back.
        let a = job("cleanup-apply", &d.path().join(format!("a {place}")), json!({"plan": d.path().join(format!("p {place}/receipt.json"))}));
        assert!(a["complete"] == true && !spare.exists(), "{a}");
        let b = job("cleanup-restore", &d.path().join(format!("b {place}")), json!({"holding": a["holding"]}));
        assert!(b["complete"] == true && spare.exists(), "{b}");
    }
}

#[test]
fn nothing_is_listed_as_both_kept_and_moving() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let used = aged(r.join("used.mp4"), b"used");
    let proxy = aged(r.join("cache/x/proxy.mov"), &[7; 300]);
    aged(r.join("cache/x/receipt.json"), json!({"preset": "proxy-make", "proxy": {"file": "proxy.mov", "bytes": 300}, "source": {"path": r.join("lost.mov"), "bytes": 5, "modified_ms": 5}}).to_string().as_bytes());
    let p = job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "caches": [r.join("cache")], "projects": [listing("P", &[&used])]}));
    assert!(p["kept"].to_string().contains("may be the only copy"), "{p}");
    let going = moving(&p);
    assert!(!going.iter().any(|m| m.contains("cache/x/")), "{} is kept as maybe the only copy, and moved: {going:?}", proxy.display());
}

#[test]
fn cleanup_leaves_a_finished_archive_whole() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    fs::create_dir(&r).unwrap();
    let (clip, file) = (r.join("clip.mp4"), r.join("trip.json"));
    movie(&clip, 4);
    age(&clip);
    fs::write(&file, listing("Trip", &[&clip]).to_string()).unwrap();
    let a = job("archive-make", &d.path().join("a"), json!({"project": file, "destination": r.join("safe"), "threads": 2}));
    assert_eq!(a["complete"], true, "{a}");
    // A finished delivery is not leftover media either, but the same kind of file without its list is.
    let made = job("deliver", &d.path().join("e"), json!({"file": clip, "destination": r.join("exports"), "targets": ["podcast"], "threads": 2}));
    assert_eq!(made["complete"], true, "{made}");
    aged(r.join("exports/other.mp3"), b"nobody uses this");
    let p = job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "projects": [file], "min_age_minutes": 0}));
    assert_eq!(moving(&p).iter().map(|m| m.rsplit('/').next().unwrap()).collect::<Vec<_>>(), ["other.mp3"]);
    for inside in ["media", ""] {
        let p = job("cleanup-plan", &d.path().join(format!("in{inside}")), json!({"folders": [Path::new(a["archive"].as_str().unwrap()).join(inside)], "projects": [file], "min_age_minutes": 0}));
        assert_eq!(moving(&p), Vec::<String>::new(), "searching inside the archive");
    }
    job("cleanup-apply", &d.path().join("m"), json!({"plan": d.path().join("p/receipt.json"), "holding": d.path().join("h")}));
    let v = job("archive-verify", &d.path().join("v"), json!({"archive": a["archive"], "proof": false}));
    assert_eq!(v["complete"], true, "cleanup took the archive apart: {}", v["problems"]);
}

#[test]
fn a_camera_card_is_kept_whole_wherever_the_search_starts() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let used = aged(d.path().join("used.mp4"), b"used");
    aged(r.join("DCIM/100/C0001.MP4"), b"camera");
    aged(r.join("spare.mp4"), b"nobody uses this");
    let spare = [r.join("spare.mp4").to_str().unwrap().replace('\\', "/")];
    for (n, top) in [&["r"][..], &["r/DCIM"], &["r/DCIM/100"], &["r/DCIM", "r"], &["r", "r/DCIM"]].iter().enumerate() {
        let p = job("cleanup-plan", &d.path().join(format!("p{n}")), json!({"folders": top.iter().map(|t| d.path().join(t)).collect::<Vec<_>>(), "projects": [listing("P", &[&used])]}));
        assert_eq!(moving(&p), if top.contains(&"r") { &spare[..] } else { &[] }, "searching {top:?}");
    }
}

#[test]
fn a_missing_nested_project_stops_the_search_for_unused_media() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let shot = aged(r.join("shot.mp4"), b"used by the nested project");
    let inner = d.path().join("intro.json");
    fs::write(&inner, listing("Intro", &[&shot]).to_string()).unwrap();
    let config = json!({"folders": [r], "projects": [listing("Film", &[&inner])]});
    assert!(moving(&job("cleanup-plan", &d.path().join("p1"), config.clone())).is_empty());
    fs::rename(&inner, d.path().join("away")).unwrap();
    let p = job("cleanup-plan", &d.path().join("p2"), config);
    assert!(error(&p).contains("Film uses another project that is missing"), "its media now counts as unused: {p}");
}

#[test]
fn one_strange_name_does_not_stop_cleanup() {
    use std::os::windows::ffi::OsStringExt;
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let used = aged(r.join("used.mp4"), b"used");
    // Windows allows half of a character pair in a name.
    let mut name: Vec<u16> = "bad".encode_utf16().chain([0xd800]).collect();
    name.extend(".mp4".encode_utf16());
    aged(r.join(std::ffi::OsString::from_wide(&name)), b"odd");
    let p = job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "projects": [listing("P", &[&used])]}));
    assert_eq!((moving(&p), p["skipped"].as_array().unwrap().len()), (vec![], 1), "left alone, and said so: {p}");
}

#[test]
fn nested_projects_are_read_once_each() {
    // Eight small project files, each using the one below three times.
    let d = tempfile::tempdir().unwrap();
    let clip = aged(d.path().join("r/clip.mp4"), b"x");
    let mut below = d.path().join("p0.json");
    fs::write(&below, listing("0", &[&clip]).to_string()).unwrap();
    for i in 1..8 {
        let next = d.path().join(format!("p{i}.json"));
        fs::write(&next, listing(&i.to_string(), &[&below, &below, &below]).to_string()).unwrap();
        below = next;
    }
    let clock = Instant::now();
    let p = job("cleanup-plan", &d.path().join("p"), json!({"folders": [d.path().join("r")], "projects": [below]}));
    assert!(p["error"].is_null(), "{p}");
    assert!(clock.elapsed() < Duration::from_secs(10), "8 tiny files took {:?}", clock.elapsed());
}

#[test]
fn a_moved_file_and_short_sequences_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let frame = aged(r.join("shot/s_0001.png"), b"frame 1");
    for i in 2..=4 {
        aged(r.join(format!("shot/s_{i:04}.png")), format!("frame {i}").as_bytes());
        aged(r.join(format!("other/t_{i:04}.png")), format!("another {i}").as_bytes());
    }
    // The project still points at the old place. One copy has the lost name, and an older one does not.
    aged(r.join("a/copy.mp4"), b"the trip");
    aged(r.join("new place/Trip.mp4"), b"the trip");
    let p = job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "projects": [listing("P", &[&frame, &r.join("old/trip.mp4")])]}));
    let names: Vec<String> = moving(&p).iter().map(|m| m.rsplit('/').next().unwrap().to_owned()).collect();
    assert_eq!(names, ["copy.mp4", "t_0002.png", "t_0003.png", "t_0004.png"]);
    assert!(p["kept"].as_array().unwrap().iter().any(|k| name(k) == "Trip.mp4" && k["reason"].as_str().unwrap().contains("missing")), "{}", p["kept"]);
}

#[test]
fn impossible_dates_and_times_are_not_a_crash() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("r");
    let used = aged(r.join("used.mp4"), b"used");
    // Year 1601 is what a damaged date often becomes, and 2300 is past what 64 bits of nanoseconds hold.
    for (name, year) in [("first.mp4", 1602), ("last.mp4", 2300)] {
        let file = aged(r.join(name), name.as_bytes());
        let years = Duration::from_secs((year as i64 - 1970).unsigned_abs() * 31_556_952);
        let time = if year < 1970 { std::time::UNIX_EPOCH - years } else { std::time::UNIX_EPOCH + years };
        fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
    }
    let p = job("cleanup-plan", &d.path().join("p"), json!({"folders": [r], "projects": [listing("P", &[&used])]}));
    assert_eq!(moving(&p).len(), 1, "the one from the future is too new: {p}");
    let mut far = listing("P", &[&used]);
    for key in ["at", "n"] {
        far["movie"]["clips"][0][key] = json!(u64::MAX);
        assert!(error(&job("project-render", &d.path().join(key), json!({"project": far}))).contains("unusable timing"));
    }
}
