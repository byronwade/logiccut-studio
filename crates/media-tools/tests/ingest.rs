mod common;
use common::*;
use serde_json::{json, Value};
use std::{fs, time::{Duration, Instant}};

fn noise(len: usize, mut seed: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
        v.extend_from_slice(&seed.to_le_bytes());
    }
    v.truncate(len);
    v
}
/// Windows' own hashing, so the check does not reuse this crate's code.
fn certutil(p: &std::path::Path) -> String {
    let o = std::process::Command::new("certutil").arg("-hashfile").arg(p).arg("SHA256").output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().nth(1).unwrap().replace(' ', "").trim().to_owned()
}

#[test]
fn killed_copy_resumes_and_matches() {
    let d = tempfile::tempdir().unwrap();
    let (src, dst) = (d.path().join("big.mov"), d.path().join("safe"));
    fs::write(&src, noise(700 << 20, 7)).unwrap();
    let (hash, time) = (certutil(&src), fs::metadata(&src).unwrap().modified().unwrap());
    let config = json!({"sources": [src], "destination": dst});
    let part = dst.join("big.mov.logiccut-part");
    let mut child = start("ingest", &d.path().join("a"), &config);
    let begin = Instant::now();
    while fs::metadata(&part).map_or(0, |m| m.len()) < 60 << 20 {
        assert!(begin.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let partial = fs::metadata(&part).unwrap().len();
    assert!(partial < 700 << 20 && !dst.join("big.mov").exists(), "a half copy must not look finished");
    // Damage a byte already written: the retry has to notice.
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut f = fs::OpenOptions::new().write(true).open(&part).unwrap();
        f.seek(SeekFrom::Start(30 << 20)).unwrap();
        f.write_all(&[0; 64]).unwrap();
    }
    let begin = Instant::now();
    let r = job("ingest", &d.path().join("b"), config.clone());
    println!("killed at {} MB; retry kept {} MB and took {:?}", partial >> 20, r["files"][0]["resumed_bytes"].as_u64().unwrap() >> 20, begin.elapsed());
    assert_eq!(r["complete"], true, "{r}");
    assert_eq!(r["files"][0]["resumed_bytes"], 30 << 20);
    assert_eq!(r["files"][0]["sha256"], hash);
    assert_eq!(certutil(&dst.join("big.mov")), hash);
    assert_eq!(certutil(&src), hash);
    assert_eq!(fs::metadata(&src).unwrap().modified().unwrap(), time);
    assert!(!part.exists());
    let again = job("ingest", &d.path().join("c"), config);
    assert_eq!(again["files"][0]["already_there"], true);
}

#[test]
fn card_layout_duplicates_and_conflicts() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("CARD é 01");
    fs::create_dir_all(card.join("DCIM/100")).unwrap();
    fs::write(card.join("DCIM/100/A.mp4"), noise(3_000_001, 1)).unwrap();
    fs::write(card.join("DCIM/100/A copy.mp4"), noise(3_000_001, 1)).unwrap();
    fs::write(card.join("DCIM/100/B.mp4"), noise(3_000_001, 2)).unwrap();
    fs::write(card.join("empty.xml"), b"").unwrap();
    let dst = d.path().join("safe");
    fs::create_dir_all(dst.join("CARD é 01/DCIM/100")).unwrap();
    let other = dst.join("CARD é 01/DCIM/100/B.mp4");
    fs::write(&other, b"someone else's file").unwrap();
    let r = job("ingest", &d.path().join("a"), json!({"sources": [card], "destination": dst}));
    assert_eq!((&r["complete"], &r["duplicates"]), (&json!(false), &json!(1)), "{r}");
    assert_eq!(r["files"].as_array().unwrap().len(), 3);
    assert_eq!(r["failed"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read(&other).unwrap(), b"someone else's file");
    assert!(fs::read_to_string(d.path().join("a/manifest.sha256")).unwrap().contains("CARD é 01/DCIM/100/A.mp4"));
    let inside = job("ingest", &d.path().join("b"), json!({"sources": [card], "destination": card.join("x")}));
    assert!(inside["error"].as_str().unwrap().contains("contain"), "{inside}");
    assert!(job("ingest", &d.path().join("a"), json!({}))["error"].as_str().unwrap().contains("already"));
}

#[test]
fn ingest_never_replaces_a_manifest_already_in_the_folder() {
    let d = tempfile::tempdir().unwrap();
    let (src, out) = (d.path().join("a.mov"), d.path().join("out"));
    fs::create_dir(&out).unwrap();
    fs::write(&src, b"clip").unwrap();
    fs::write(out.join("manifest.sha256"), b"earlier list").unwrap();
    job("ingest", &out, json!({"sources": [src], "destination": d.path().join("safe")}));
    assert_eq!(fs::read(out.join("manifest.sha256")).unwrap(), b"earlier list");
}

#[test]
fn ingest_never_replaces_a_file_that_only_looks_like_a_partial_copy() {
    let d = tempfile::tempdir().unwrap();
    let (src, safe) = (d.path().join("a.mov"), d.path().join("safe"));
    fs::create_dir(&safe).unwrap();
    // Copied here earlier, complete and verified, from a folder that held an interrupted copy.
    let held = d.path().join("a.mov.logiccut-part");
    fs::write(&held, b"the only surviving half of a clip").unwrap();
    assert_eq!(job("ingest", &d.path().join("1"), json!({"sources": [held], "destination": safe}))["complete"], true);
    fs::write(&src, b"another clip").unwrap();
    job("ingest", &d.path().join("2"), json!({"sources": [src], "destination": safe}));
    assert!(safe.join("a.mov.logiccut-part").exists(), "a verified copy was overwritten and renamed");
}

#[test]
fn a_file_copied_onto_itself_is_not_a_backup() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("only.mov");
    fs::write(&src, b"one copy in the world").unwrap();
    let r = job("ingest", &d.path().join("out"), json!({"sources": [src], "destination": d.path()}));
    assert_ne!(r["complete"], true, "{r}");
}

/// Two cards, one clip name, one destination, at the same time.
#[test]
fn a_verified_copy_stays_as_verified_while_another_copy_runs() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n);
    let mut data: Vec<u8> = (0..300u32 << 18).flat_map(|i| i.wrapping_mul(2654435761).to_le_bytes()).collect();
    for card in ["A", "B"] {
        fs::create_dir(p(card)).unwrap();
        let end = data.len() - (1 << 20);
        data[end..].fill(card.as_bytes()[0]);
        fs::write(p(card).join("C0001.mp4"), &data).unwrap();
    }
    drop(data);
    for i in 0..16u64 {
        let safe = p(&format!("safe{i}"));
        let run = |card: &str| start("ingest", &p(&format!("{card}{i}")), &json!({"sources": [p(card).join("C0001.mp4")], "destination": safe}));
        let a = run("A");
        std::thread::sleep(std::time::Duration::from_millis(50 * i));
        let b = run("B");
        for child in [a, b] {
            let r: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
            if r["complete"] == true {
                let now = media_tools::ingest::hash_file(&safe.join("C0001.mp4")).unwrap();
                assert_eq!(r["files"][0]["sha256"], now, "delay {} ms: verified, then changed on disk", 50 * i);
            }
        }
        fs::remove_dir_all(&safe).unwrap();
    }
}

#[test]
fn ingest_handles_long_paths() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    let deep = card.join("d".repeat(90)).join("e".repeat(90));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join(format!("{}.mov", "c".repeat(60))), b"clip").unwrap();
    let r = job("ingest", &d.path().join("out"), json!({"sources": [card], "destination": d.path().join("safe")}));
    assert_eq!(r["complete"], true, "{r}");
}

#[cfg(windows)]
#[test]
fn ingest_reports_on_a_name_that_is_not_valid_text() {
    use std::os::windows::ffi::OsStringExt;
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    fs::write(card.join(std::ffi::OsString::from_wide(&[0x62, 0xD800, 0x2E, 0x6D])), b"clip").unwrap();
    let done = start("ingest", &d.path().join("out"), &json!({"sources": [card], "destination": d.path().join("safe")})).wait_with_output().unwrap();
    assert!(serde_json::from_slice::<Value>(&done.stdout).is_ok(), "no result at all: {:?}", done.status);
}

#[cfg(windows)]
#[test]
fn one_locked_folder_does_not_stop_the_whole_card() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    let locked = card.join("System Volume Information");
    fs::create_dir_all(&locked).unwrap();
    fs::write(card.join("a.mov"), b"clip").unwrap();
    let user = std::env::var("USERNAME").unwrap();
    let access = |args: [&str; 2]| assert!(std::process::Command::new("icacls").arg(&locked).args(args).output().unwrap().status.success());
    access(["/deny", &format!("{user}:(RD)")]);
    let r = job("ingest", &d.path().join("out"), json!({"sources": [card], "destination": d.path().join("safe")}));
    access(["/remove:d", &user]);
    assert!(d.path().join("safe/card/a.mov").exists(), "{r}");
}

#[test]
fn a_refused_copy_leaves_the_card_untouched() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    fs::write(card.join("a.mov"), b"clip").unwrap();
    assert!(job("ingest", &d.path().join("out"), json!({"sources": [card], "destination": card.join("backup")}))["error"].is_string());
    assert!(!card.join("backup").exists(), "a folder was made on the source card");
}

/// Windows allows a name that ends in a dot, but opening it the usual way opens its neighbor.
#[cfg(windows)]
#[test]
fn a_name_ending_in_a_dot_is_not_reported_as_copied_with_other_content() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    let dotted = format!(r"\\?\{}\clip.", card.display());
    fs::write(card.join("clip"), b"neighbor").unwrap();
    fs::write(&dotted, b"the real content").unwrap();
    let r = job("ingest", &d.path().join("out"), json!({"sources": [card], "destination": d.path().join("safe")}));
    let copy = fs::read(format!(r"\\?\{}\safe\card\clip.", d.path().display())).unwrap_or_default();
    fs::remove_file(&dotted).unwrap();
    assert!(r["complete"] != true || copy == b"the real content", "{r}");
}

#[test]
fn the_job_record_never_replaces_a_verified_copy() {
    let d = tempfile::tempdir().unwrap();
    let safe = d.path().join("safe");
    let names = ["manifest.sha256", "receipt.json"];
    for n in names { fs::write(d.path().join(n), b"written by the camera").unwrap() }
    let r = job("ingest", &safe, json!({"sources": names.map(|n| d.path().join(n)), "destination": safe}));
    let changed: Vec<_> = names.into_iter().filter(|n| fs::read(safe.join(n)).unwrap_or_default() != b"written by the camera").collect();
    assert!(r["complete"] != true || changed.is_empty(), "reported as verified, then replaced: {changed:?}");
}

#[test]
fn a_hard_link_is_not_a_second_copy() {
    let d = tempfile::tempdir().unwrap();
    let (src, safe) = (d.path().join("only.mov"), d.path().join("safe"));
    fs::create_dir(&safe).unwrap();
    fs::write(&src, b"one copy in the world").unwrap();
    fs::hard_link(&src, safe.join("only.mov")).unwrap();
    let r = job("ingest", &d.path().join("out"), json!({"sources": [src], "destination": safe}));
    assert_eq!(r["complete"], false, "{r}");
}

#[test]
fn empty_folders_are_kept() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("card/DCIM/100")).unwrap();
    let r = job("ingest", &d.path().join("out"), json!({"sources": [d.path().join("card")], "destination": d.path().join("safe")}));
    assert_eq!((&r["complete"], &r["empty_folders"]), (&json!(true), &json!(1)), "{r}");
    assert!(d.path().join("safe/card/DCIM/100").is_dir());
}

#[test]
fn a_job_folder_inside_the_card_is_refused_before_it_is_made() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    fs::write(card.join("a.mov"), b"clip").unwrap();
    let r = job("ingest", &card.join("jobs/1"), json!({"sources": [card], "destination": d.path().join("safe")}));
    assert!(r["error"].as_str().unwrap().contains("cannot be inside the source"), "{r}");
    assert_eq!(fs::read_dir(&card).unwrap().count(), 1, "a folder was made on the source card");
}

/// Every clip is copied whole, but the card changes before the job ends.
#[test]
fn a_clip_changed_after_its_copy_is_not_called_preserved() {
    let d = tempfile::tempdir().unwrap();
    let (first, last, safe) = (d.path().join("1.mov"), d.path().join("2.mov"), d.path().join("safe"));
    fs::write(&first, noise(300_000, 1)).unwrap();
    fs::write(&last, noise(400 << 20, 2)).unwrap();
    let config = json!({"sources": [first, last], "destination": safe});
    let child = start("ingest", &d.path().join("a"), &config);
    let begin = Instant::now();
    while !safe.join("1.mov").exists() {
        assert!(begin.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(1));
    }
    fs::write(&first, noise(300_000, 3)).unwrap();
    let r: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!((&r["complete"], &r["original_preserved"]), (&json!(true), &json!(false)), "{r}");
    let again = job("ingest", &d.path().join("b"), json!({"sources": [last], "destination": safe}));
    assert_eq!(again["original_preserved"], true, "{again}");
}

#[cfg(windows)]
#[test]
fn a_held_clip_is_named_in_plain_words_and_the_rest_is_copied() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    for n in ["held.mov", "part.mov", "free.mov"] { fs::write(card.join(n), noise(3 << 20, 4)).unwrap() }
    let _held = fs::OpenOptions::new().read(true).share_mode(0).open(card.join("held.mov")).unwrap();
    let _part = lock(&card.join("part.mov"), 2 << 20);
    let r = job("ingest", &d.path().join("out"), json!({"sources": [card], "destination": d.path().join("safe")}));
    let errors: Vec<_> = r["failed"].as_array().unwrap().iter().map(|f| f["error"].as_str().unwrap()).collect();
    assert_eq!(errors, ["held.mov", "part.mov"].map(|n| format!("Another program is using {n}. Close it there, then try again.")));
    assert_eq!((&r["complete"], r["files"].as_array().unwrap().len()), (&json!(false), 1), "{r}");
}

#[test]
fn no_way_of_writing_the_card_leaves_a_folder_on_it() {
    let d = tempfile::tempdir().unwrap();
    let card = d.path().join("card");
    fs::create_dir(&card).unwrap();
    fs::write(card.join("a.mov"), b"clip").unwrap();
    let text = card.to_str().unwrap();
    let up = d.path().join("other").join("..").join("card");
    for sources in [json!([up]), json!([format!(r"\\?\{text}")]), json!([format!(r"\\localhost\{}", text.replacen(':', "$", 1))]), json!(text), json!([{"file": text}])] {
        let r = job("ingest", &card.join("job"), json!({"sources": sources, "destination": d.path().join("safe")}));
        assert!(r["error"].is_string(), "{sources}: {r}");
        assert!(!card.join("job").exists(), "{sources} left a folder on the card");
    }
}
