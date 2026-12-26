mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

const NTSC: f64 = 30000. / 1001.;

/// When the first picture shows, counted from the start of the file as players do.
fn first_picture(file: &Path) -> f64 {
    first_time(file, "v:0", "packet=pts_time") - first_time(file, "v:0", "format=start_time")
}
fn first_time(file: &Path, stream: &str, what: &str) -> f64 {
    let out = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", stream, "-read_intervals", "%+1", "-show_entries", what, "-of", "csv=p=0"]).arg(file).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).fold(f64::MAX, f64::min)
}

/// The largest offset in seconds between sound and picture, and how many uncut stretches were checked.
/// The number in each picture says which moment is shown, so the edit list is not trusted here.
/// `late` is when the source shows its first picture.
fn sync(shown: &[i64], heard: &[f32], truth: &[f32], fps: f64, late: f64) -> (f64, usize) {
    let (mut from, mut worst, mut checked) = (0, 0f64, 0);
    let (reach, size) = (2400, 3600);
    for i in 1..=shown.len() {
        if i < shown.len() && shown[i] == shown[i - 1] + 1 {
            continue;
        }
        let middle = (from + i) / 2;
        let out = (middle as f64 / fps * SR as f64) as usize;
        let source = ((shown[middle] as f64 / fps + late) * SR as f64) as usize;
        if i - from >= 5 && out > reach + size && out + reach + size < heard.len() {
            let (l, match_) = lag(&heard[out - size / 2 - reach..out + size / 2 + reach], &truth[source - size / 2..source + size / 2], reach);
            if match_ > 0.9 {
                worst = worst.max(l.abs() as f64 / SR as f64);
                checked += 1;
            }
        }
        from = i;
    }
    (worst, checked)
}

/// Remove and move many words, then check the finished file against the recording itself:
/// the number in each picture says which moment is shown, and the sound there must be that moment.
#[test]
fn hundreds_of_cuts_stay_in_step() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("talk.mp4");
    let (sound, words) = babble(360., 11);
    numbered(&src, "30000/1001", (360. * NTSC) as usize, &sound, &["-c:a", "aac", "-b:a", "192k"]);
    let count = words.len();
    let gone: Vec<usize> = (0..count).filter(|i| i % 20 >= 2 && i % 2 == 1).collect();
    let ops = json!([
        { "op": "remove", "ranges": gone.iter().map(|i| [*i, i + 1]).collect::<Vec<_>>() },
        { "op": "move", "ranges": [[40, 44]], "before": 20 },
        { "op": "move", "ranges": [[100, 101], [60, 63]], "before": null },
    ]);
    let edit = good("edit", &d.path().join("e"), json!({ "file": src, "words": words, "ops": ops }));
    println!("{edit}");
    let made = good("preview", &d.path().join("p"), json!({ "edit": edit["edit"], "height": 72, "crf": 18, "sound": "aac" }));
    println!("{made}");
    let file = Path::new(made["output"].as_str().unwrap());
    let shown = numbers(file);
    let heard = samples(file, SR, 1);
    let truth = samples(&src, SR, 1);
    let cuts = shown.windows(2).filter(|w| w[1] != w[0] + 1).count();
    assert_eq!(shown.len() as i64, edit["frames"].as_i64().unwrap());
    assert!(cuts >= 300, "{cuts}");
    let drift = heard.len() as f64 / SR as f64 - shown.len() as f64 / NTSC;
    assert!(drift.abs() < 0.04, "{drift}");

    let (worst, checked) = sync(&shown, &heard, &truth, NTSC, first_picture(&src));
    println!("{cuts} cuts, {checked} stretches checked, worst sound offset {:.2} ms, length difference {:.2} ms", worst * 1000., drift * 1000.);
    assert!(checked as f64 > cuts as f64 * 0.7);
    assert!(worst < 0.5 / NTSC, "{worst}");

    // Every kept word plays once, in the new order, at the time the edit gives for it.
    let placed = load(&edit["edit"])["timeline"]["words"].as_array().unwrap().clone();
    let mut wanted: Vec<usize> = (0..count).filter(|i| !gone.contains(i)).collect();
    let block: Vec<usize> = (40..44).filter(|i| !gone.contains(i)).collect();
    wanted.retain(|i| !block.contains(i));
    let at = wanted.iter().position(|i| *i == 20).unwrap();
    wanted.splice(at..at, block);
    let block: Vec<usize> = [100, 60, 61, 62].into_iter().filter(|i| !gone.contains(i)).collect();
    wanted.retain(|i| !block.contains(i));
    wanted.extend(block);
    assert_eq!(placed.iter().map(|w| w["id"].as_u64().unwrap() as usize).collect::<Vec<_>>(), wanted);
    let mut weakest = 1f64;
    for w in &placed {
        let source = &words[w["id"].as_u64().unwrap() as usize];
        let (a, b) = (source["start"].as_f64().unwrap() + 0.03, source["end"].as_f64().unwrap() - 0.03);
        let out = ((w["start"].as_f64().unwrap() + 0.03) * SR as f64) as usize;
        let part = &truth[(a * SR as f64) as usize..(b * SR as f64) as usize];
        let (_, m) = lag(&heard[out - 100..(out + part.len() + 100).min(heard.len())], part, 100);
        weakest = weakest.min(m);
    }
    println!("weakest kept word match {weakest:.4}");
    assert!(weakest > 0.98);
}

/// Samples in the finished sound must be the recording's own, away from the crossfades.
#[test]
fn sound_is_sample_exact_even_for_compressed_sources() {
    let d = tempfile::tempdir().unwrap();
    let (sound, words) = babble(60., 5);
    for (name, codec) in [("a.wav", "pcm_f32le"), ("b.m4a", "aac"), ("c.mp3", "libmp3lame"), ("d.mkv", "libopus")] {
        let src = d.path().join(name);
        write_sound(&src, &sound, "1", codec);
        // The last part moves to the front, so rendering has to jump back.
        let ops = json!([{ "op": "move", "ranges": [[80, 95]], "before": 2 }, { "op": "remove", "ranges": [[30, 31], [50, 55]] }]);
        let edit = good("edit", &d.path().join(format!("e-{name}")), json!({ "file": src, "words": words, "ops": ops }));
        let made = good("preview", &d.path().join(format!("p-{name}")), json!({ "edit": edit["edit"], "sound": "pcm" }));
        let heard = samples(Path::new(made["output"].as_str().unwrap()), SR, 1);
        let truth = samples(&src, SR, 1);
        let t = load(&edit["edit"])["timeline"].clone();
        assert_eq!(heard.len() as i64, t["samples"].as_i64().unwrap(), "{name}");
        // Matroska keeps times to a millisecond, so a jump back there can land that far off.
        let allowed = if name.ends_with("mkv") { 48 } else { 0 };
        let (mut worst, mut moved) = (0f32, 0);
        for s in t["segments"].as_array().unwrap() {
            let get = |k: &str| s[k].as_u64().unwrap() as usize;
            let (a, b, n) = (get("at_sample") + 600, get("source_sample") + 600, get("samples") - 1200);
            let n = n.min(truth.len().saturating_sub(b + allowed));
            let error = |shift: i64| {
                let from = (b as i64 + shift) as usize;
                heard[a..a + n].iter().zip(&truth[from..from + n]).fold(0f32, |m, (x, y)| m.max((x - y).abs()))
            };
            let (e, shift) = (-(allowed as i64)..=allowed as i64).map(|k| (error(k), k)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            worst = worst.max(e);
            moved = moved.max(shift.abs());
        }
        println!("{name}: {} segments, largest sample difference {worst:e}, largest shift {moved} samples", t["segments"].as_array().unwrap().len());
        assert!(worst < 1e-3, "{name}: {worst}");
    }
}

#[test]
fn undo_redo_and_restore_bring_everything_back() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("talk.mp4");
    let (sound, words) = babble(30., 3);
    numbered(&src, "25", 750, &sound, &["-c:a", "aac"]);
    let before = std::fs::read(&src).unwrap();
    let mut n = 0;
    let mut step = |config: Value| {
        n += 1;
        good("edit", &d.path().join(format!("e{n}")), config)
    };
    let timeline = |r: &Value| load(&r["edit"])["timeline"].clone();
    let clean = step(json!({ "file": src, "words": words }));
    assert_eq!((clean["changed"].as_bool(), clean["segments"].as_u64(), clean["frames"].as_u64()), (Some(false), Some(1), Some(750)));
    let one = step(json!({ "previous": clean["edit"], "ops": [{ "op": "remove", "ranges": [[3, 6]] }] }));
    let two = step(json!({ "previous": one["edit"], "ops": [{ "op": "move", "ranges": [[10, 14]], "before": 1 }] }));
    let three = step(json!({ "previous": two["edit"], "ops": [{ "op": "trim", "times": [[20.0, 21.0]] }] }));
    assert_eq!(three["can_undo"], 3);
    let back = step(json!({ "previous": three["edit"], "undo": 1 }));
    assert_eq!(timeline(&back), timeline(&two));
    let back = step(json!({ "previous": back["edit"], "undo": 1 }));
    assert_eq!(timeline(&back), timeline(&one));
    let again = step(json!({ "previous": back["edit"], "redo": 2 }));
    assert_eq!(timeline(&again), timeline(&three));
    let zero = step(json!({ "previous": three["edit"], "undo": 3 }));
    assert_eq!(timeline(&zero), timeline(&clean));
    let all = step(json!({ "previous": three["edit"], "ops": [{ "op": "restore_all" }] }));
    assert_eq!(timeline(&all), timeline(&clean));
    let undone = step(json!({ "previous": all["edit"], "undo": 1 }));
    assert_eq!(timeline(&undone), timeline(&three));
    // Put back only the removed words, then only the trimmed time.
    let part = step(json!({ "previous": one["edit"], "ops": [{ "op": "restore", "ranges": [[3, 6]] }] }));
    assert_eq!(timeline(&part), timeline(&clean));
    let trimmed = step(json!({ "previous": clean["edit"], "ops": [{ "op": "trim", "times": [[20.0, 21.0]] }, { "op": "restore", "times": [[20.2, 20.4]] }] }));
    assert_eq!(timeline(&trimmed), timeline(&clean));

    // The restored preview is the whole exchange again: same pictures and same sound.
    let made = good("preview", &d.path().join("p"), json!({ "edit": all["edit"], "height": 72, "sound": "pcm" }));
    let file = Path::new(made["output"].as_str().unwrap());
    assert_eq!(numbers(file), (0..750).collect::<Vec<_>>());
    let (heard, truth) = (samples(file, SR, 1), samples(&src, SR, 1));
    let same = heard.len().min(truth.len());
    assert!(same >= 30 * SR - 1 && heard[..same].iter().zip(&truth).all(|(a, b)| (a - b).abs() < 1e-6));
    assert_eq!(std::fs::read(&src).unwrap(), before);
}

/// The biggest jump away from a smooth curve, compared with the clean tone.
fn roughness(sound: &[f32]) -> f32 {
    sound.windows(3).map(|w| (w[0] - 2. * w[1] + w[2]).abs()).fold(0., f32::max)
}

#[test]
fn joins_do_not_click() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("tone.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=f=173:r=48000:d=20", "-af", "volume=4", "-c:a", "pcm_f32le", text(&src)]);
    let times: Vec<_> = (1..19).map(|i| [i as f64, i as f64 + 0.31 + 0.013 * i as f64]).collect();
    let edit = good("edit", &d.path().join("e"), json!({ "file": src, "ops": [{ "op": "trim", "times": times }] }));
    let mut result = Vec::new();
    for fade in [0., 12.] {
        let made = good("preview", &d.path().join(format!("p{fade}")), json!({ "edit": edit["edit"], "crossfade_ms": fade, "sound": "pcm" }));
        let heard = samples(Path::new(made["output"].as_str().unwrap()), SR, 1);
        let inner = &heard[4800..heard.len() - 4800];
        let level = |s: &[f32]| (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt();
        let usual = level(inner);
        let loudest = inner.chunks_exact(555).map(level).fold(0., f32::max) / usual;
        result.push((roughness(inner), loudest));
    }
    let clean = roughness(&samples(&src, SR, 1)[4800..48000]);
    println!("roughness: clean {clean:.5}, hard cuts {:.5}, crossfades {:.5}; loudest moment {:.2}x", result[0].0, result[1].0, result[1].1);
    assert!(result[0].0 > clean * 50., "the control must click");
    assert!(result[1].0 < clean * 3.);
    assert!(result[1].1 < 1.2);
}

/// A small change encodes only the pieces beside it, and playing around one cut costs little.
#[test]
fn a_change_reuses_finished_pieces() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("talk.mp4");
    let (sound, words) = babble(120., 8);
    numbered(&src, "30", 3600, &sound, &[]);
    let cache = d.path().join("cache");
    let first = good("edit", &d.path().join("e1"), json!({ "file": src, "words": words, "ops": [{ "op": "remove", "ranges": [[50, 51], [150, 153]] }] }));
    let a = good("preview", &d.path().join("p1"), json!({ "edit": first["edit"], "height": 72, "cache": cache }));
    let second = good("edit", &d.path().join("e2"), json!({ "previous": first["edit"], "ops": [{ "op": "remove", "ranges": [[20, 21]] }] }));
    let b = good("preview", &d.path().join("p2"), json!({ "edit": second["edit"], "height": 72, "cache": cache }));
    println!("first {a}\nsecond {b}");
    assert!(a["frames_encoded"].as_i64().unwrap() > 3000);
    assert!(b["pieces_encoded"].as_u64().unwrap() <= 2 && b["frames_encoded"].as_i64().unwrap() <= 600);
    let expect: Vec<i64> = load(&second["edit"])["timeline"]["segments"].as_array().unwrap().iter()
        .flat_map(|s| { let f = s["source"].as_i64().unwrap(); f..f + s["frames"].as_i64().unwrap() }).collect();
    assert_eq!(numbers(Path::new(b["output"].as_str().unwrap())), expect);
    let c = good("preview", &d.path().join("p3"), json!({ "edit": second["edit"], "height": 72, "cache": cache, "start": 10.0, "seconds": 4.0 }));
    assert_eq!(numbers(Path::new(c["output"].as_str().unwrap())), expect[300..420]);
}

#[test]
fn awkward_recordings_keep_their_timing() {
    let d = tempfile::tempdir().unwrap();
    let (sound, words) = babble(20., 21);
    let plain = d.path().join("plain.mp4");
    numbered(&plain, "30", 600, &sound, &["-c:a", "aac"]);
    // The same recording with frames missing, a late start, and sound that outlasts the picture.
    let varying = d.path().join("varying.mkv");
    ffmpeg(&["-i", text(&plain), "-vf", "select='not(between(mod(n,30),10,16))'", "-fps_mode", "vfr", "-c:v", "libx264", "-bf", "2", "-c:a", "copy", text(&varying)]);
    let late = d.path().join("late.ts");
    ffmpeg(&["-i", text(&plain), "-c", "copy", "-output_ts_offset", "7.3", text(&late)]);
    let long = d.path().join("long.mp4");
    ffmpeg(&["-t", "12", "-i", text(&plain), "-i", text(&plain), "-map", "0:v", "-map", "1:a", "-c", "copy", text(&long)]);
    let ops = json!([{ "op": "remove", "ranges": [[5, 7], [20, 21]] }]);
    for src in [&varying, &late, &long] {
        let real = numbers(src);
        let name = src.file_name().unwrap().to_str().unwrap();
        let edit = good("edit", &d.path().join(format!("e-{name}")), json!({ "file": src, "words": words, "ops": ops }));
        let made = good("preview", &d.path().join(format!("p-{name}")), json!({ "edit": edit["edit"], "height": 72 }));
        assert!(edit["warning"].is_null(), "{name}: {}", edit["warning"]);
        let shown = numbers(Path::new(made["output"].as_str().unwrap()));
        let expect: Vec<i64> = load(&edit["edit"])["timeline"]["segments"].as_array().unwrap().iter()
            .flat_map(|s| { let f = s["source"].as_i64().unwrap(); f..f + s["frames"].as_i64().unwrap() })
            // A missing frame means the one before it is still on screen.
            .map(|f| *real.iter().rfind(|r| **r <= f).unwrap())
            .collect();
        let worst = shown.iter().zip(&expect).map(|(a, b)| (a - b).abs()).max().unwrap();
        println!("{name}: {} source pictures, {} frames, largest picture error {worst} frames", real.len(), shown.len());
        assert_eq!(shown.len(), expect.len(), "{name}");
        assert!(worst <= 1, "{name}: {worst}");
    }
}

/// A capture without an index that starts late, with a late part played first. Uses the default sound.
#[test]
fn jumps_in_a_stream_file_stay_in_step() {
    let d = tempfile::tempdir().unwrap();
    let (sound, words) = babble(90., 31);
    let plain = d.path().join("plain.mp4");
    numbered(&plain, "30", 2700, &sound, &["-c:a", "aac", "-b:a", "192k"]);
    let n = words.len();
    let ops = json!([
        { "op": "remove", "ranges": (3..n).step_by(4).map(|i| [i, i + 1]).collect::<Vec<_>>() },
        { "op": "move", "ranges": [[n - 30, n - 10]], "before": 0 },
        { "op": "move", "ranges": [[n / 2, n / 2 + 8]], "before": 20 },
    ]);
    // The last two start their sound 0.4 s after the picture, or the picture 0.4 s after the sound.
    for (name, behind) in [("late.ts", None), ("late.mkv", None), ("late.flv", None), ("sound.ts", Some("1:a")), ("picture.ts", Some("1:v"))] {
        let src = d.path().join(name);
        let (p, other) = (text(&plain), if behind == Some("1:v") { "0:a" } else { "0:v" });
        match behind {
            None => ffmpeg(&["-i", p, "-c", "copy", "-output_ts_offset", "7.3", text(&src)]),
            Some(b) => ffmpeg(&["-i", p, "-itsoffset", "0.4", "-i", p, "-map", other, "-map", b, "-c", "copy", text(&src)]),
        };
        let edit = good("edit", &d.path().join(format!("e-{name}")), json!({ "file": src, "words": words, "ops": ops }));
        let made = good("preview", &d.path().join(format!("p-{name}")), json!({ "edit": edit["edit"], "height": 72 }));
        assert!(edit["warning"].is_null(), "{name}: {}", edit["warning"]);
        assert!((edit["duration_before"].as_f64().unwrap() - 90.).abs() < 0.5, "{name}: {}", edit["duration_before"]);
        let file = Path::new(made["output"].as_str().unwrap());
        let (shown, heard, mut truth) = (numbers(file), samples(file, SR, 1), samples(&src, SR, 1));
        if behind == Some("1:a") {
            // Read alone, a stream file's sound counts from its own start. Put the late start back.
            let start = |what: &str| first_time(&src, "a:0", what);
            truth.splice(0..0, vec![0.; ((start("packet=pts_time") - start("format=start_time")) * SR as f64).round() as usize]);
        }
        let late = first_picture(&src);
        let (worst, checked) = sync(&shown, &heard, &truth, 30., late);
        println!("{name}: first picture at {:.1} ms, {} cuts, {checked} stretches checked, worst sound offset {:.2} ms", late * 1000., made["cuts"], worst * 1000.);
        assert_eq!(shown.len() as i64, edit["frames"].as_i64().unwrap());
        assert!(checked as f64 > made["cuts"].as_f64().unwrap() * 0.7);
        assert!(worst < 0.5 / 30., "{name}");
    }
}

#[test]
fn mistakes_are_explained() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.wav");
    let (sound, words) = babble(6., 2);
    write_sound(&src, &sound, "1", "pcm_s16le");
    let n = words.len();
    let mut i = 0;
    let mut fails = |config: Value, part: &str| {
        i += 1;
        let r = job("edit", &d.path().join(format!("x{i}")), config);
        assert!(r["error"].as_str().is_some_and(|e| e.contains(part)), "wanted {part}: {r}");
    };
    fails(json!({ "file": src, "words": words, "ops": [{ "op": "remove", "ranges": [[0, n + 1]] }] }), "not in this transcript");
    fails(json!({ "file": src, "words": words, "ops": [{ "op": "remove", "ranges": [[0, n]] }] }), "whole recording");
    fails(json!({ "file": src, "words": words, "ops": [{ "op": "erase" }] }), "Cannot read these edit steps");
    fails(json!({ "file": src, "words": words, "undo": 1 }), "nothing more to undo");
    fails(json!({ "file": src, "words": words, "ops": [{ "op": "fillers", "approved": [{ "range": [1, 2], "text": "um" }] }] }), "no longer matches");
    fails(json!({ "file": src, "words": [{ "text": "a", "start": 3, "end": 4 }, { "text": "b", "start": 1, "end": 2 }] }), "out of order");
    fails(json!({ "file": src, "words": [{ "text": "a", "start": 300, "end": 301 }] }), "past the end");
    fails(json!({ "file": d.path().join("none.wav") }), "existing");
    fails(json!({ "file": src, "track": 3 }), "no sound track");
    let edit = good("edit", &d.path().join("ok"), json!({ "file": src, "words": words, "ops": [{ "op": "remove", "ranges": [[1, 2]] }] }));
    ffmpeg(&["-f", "lavfi", "-i", "sine=d=3", text(&src)]);
    fails(json!({ "previous": edit["edit"] }), "changed since");
    let r = job("preview", &d.path().join("p"), json!({ "edit": edit["edit"] }));
    assert!(r["error"].as_str().unwrap().contains("changed since"), "{r}");
}

/// A folder without a receipt can still hold a person's files.
#[test]
fn files_already_in_the_job_folder_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp4");
    let (sound, list) = babble(4., 1);
    numbered(&src, "30", 120, &sound, &[]);
    let edit = good("edit", &d.path().join("e"), json!({ "file": src, "words": list }));
    let transcript = json!({ "words": list }).to_string();
    let mut lost = Vec::new();
    for (preset, name) in [("edit", "edit.json"), ("edit", "levels.bin"), ("silence", "levels.bin"), ("preview", "picture.h264"), ("preview", "progress.json"), ("preview", "preview.mp4")] {
        let folder = d.path().join(format!("{preset}-{name}"));
        std::fs::create_dir(&folder).unwrap();
        let mine = folder.join(name);
        std::fs::write(&mine, &transcript).unwrap();
        let r = job(preset, &folder, match preset {
            "edit" => json!({ "file": src, "transcript": if name == "edit.json" { json!(mine) } else { Value::Null } }),
            "silence" => json!({ "file": src }),
            _ => json!({ "edit": edit["edit"], "height": 72 }),
        });
        assert!(r["error"].as_str().is_some_and(|e| e.contains(name)), "{r}");
        match std::fs::read_to_string(&mine) {
            Ok(now) if now == transcript => {}
            Ok(_) => lost.push(format!("{preset} overwrote {name}")),
            Err(_) => lost.push(format!("{preset} deleted or replaced {name}")),
        }
    }
    assert!(lost.is_empty(), "{lost:?}");
}

/// Word 5 is cut. Moving word 1 "before word 5" belongs between 4 and 6, not at the very end.
#[test]
fn a_move_next_to_a_cut_word_stays_there() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.wav");
    write_sound(&src, &vec![0.01; 6 * SR], "1", "pcm_s16le");
    let ops = json!([{ "op": "remove", "ranges": [[5, 6]] }, { "op": "move", "ranges": [[1, 2]], "before": 5 }]);
    let edit = good("edit", &d.path().join("e"), json!({ "file": src, "words": spaced("a b c d e f g h i j"), "ops": ops }));
    let order: Vec<u64> = load(&edit["edit"])["timeline"]["words"].as_array().unwrap().iter().map(|w| w["id"].as_u64().unwrap()).collect();
    assert_eq!(order, [0, 2, 3, 4, 1, 6, 7, 8, 9]);
    // Restoring word 5 puts it after the word that was moved before it.
    let back = good("edit", &d.path().join("b"), json!({ "previous": edit["edit"], "ops": [{ "op": "restore", "ranges": [[5, 6]] }] }));
    let order: Vec<u64> = load(&back["edit"])["timeline"]["words"].as_array().unwrap().iter().map(|w| w["id"].as_u64().unwrap()).collect();
    assert_eq!(order, [0, 2, 3, 4, 1, 5, 6, 7, 8, 9]);
}

/// The length of a plain .aac or headerless .mp3 file is only a guess from its bit rate.
#[test]
fn a_plain_aac_file_keeps_its_ending() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("voice.aac");
    let mp3 = d.path().join("voice.mp3");
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=a=0.3:r=48000:d=30:seed=1", "-f", "lavfi", "-i", "sine=f=300:r=48000:d=30",
        "-filter_complex", "[0][1]concat=n=2:v=0:a=1", "-c:a", "aac", "-q:a", "1", text(&src)]);
    let real = samples(&src, SR, 1).len() as f64 / SR as f64;
    let edit = good("edit", &d.path().join("e"), json!({ "file": src }));
    let made = good("preview", &d.path().join("p"), json!({ "edit": edit["edit"], "sound": "pcm" }));
    let kept = samples(&output(&made), SR, 1).len() as f64 / SR as f64;
    assert!((real - kept).abs() < 0.1, "the recording is {real:.1} s and the unedited preview is {kept:.1} s (changed: {})", edit["changed"]);
    // Here the guess is too long. That is no reason to call the file cut off.
    ffmpeg(&["-i", text(&src), "-c:a", "libmp3lame", "-q:a", "4", "-write_xing", "0", text(&mp3)]);
    let edit = good("edit", &d.path().join("m"), json!({ "file": mp3 }));
    assert!((edit["duration"].as_f64().unwrap() - real).abs() < 0.1 && edit["warning"].is_null(), "{edit}");
}

/// A recording that lost its end must say so, and the missing part must not become a frozen picture.
#[test]
fn a_cut_off_recording_says_so() {
    let d = tempfile::tempdir().unwrap();
    let whole = d.path().join("whole.mp4");
    let (sound, _) = babble(20., 12);
    numbered(&whole, "30", 600, &sound, &["-c:a", "aac", "-movflags", "+faststart"]);
    for name in ["a.mp4", "a.mkv", "a.flv", "a.avi"] {
        let full = d.path().join(name);
        ffmpeg(&["-i", text(&whole), "-c", "copy", "-movflags", "+faststart", text(&full)]);
        let half = d.path().join(format!("half-{name}"));
        let data = std::fs::read(&full).unwrap();
        std::fs::write(&half, &data[..data.len() / 2]).unwrap();
        for (file, cut) in [(&full, false), (&half, true)] {
            let out = |job: &str| d.path().join(format!("{job}-{cut}-{name}"));
            let quiet = good("silence", &out("s"), json!({ "file": file }));
            let edit = good("edit", &out("e"), json!({ "file": file }));
            let made = good("preview", &out("p"), json!({ "edit": edit["edit"], "height": 72 }));
            for r in [&quiet, &edit, &made] {
                assert_eq!(r["warning"].as_str().is_some_and(|w| w.contains("cut off")), cut, "{name}: {r}");
            }
            let (shown, real) = (numbers(&output(&made)), numbers(file));
            // AVI keeps no display times. FFmpeg, and so the preview, shows these pictures two frames late.
            let off = if name == "a.avi" { 2 } else { 1 };
            let same = shown.iter().zip(&real).filter(|(a, b)| (**a - **b).abs() <= off).count();
            println!("{name}, cut off {cut}: {} pictures in the file, {} in the preview, {same} right. {}", real.len(), shown.len(), edit["warning"]);
            // The sound of the readable part can end up to a second after its picture.
            assert!(same + 3 >= real.len() && shown.len() <= real.len() + 30, "{name}");
        }
    }
    let (full, half, piped) = (d.path().join("a.wav"), d.path().join("half.wav"), d.path().join("piped.wav"));
    ffmpeg(&["-i", text(&whole), "-vn", text(&full)]);
    let mut data = std::fs::read(&full).unwrap();
    std::fs::write(&half, &data[..data.len() / 2]).unwrap();
    // This is how FFmpeg leaves the sizes when it writes to a pipe.
    let at = data.windows(4).position(|w| w == b"data").unwrap();
    data[4..8].fill(255);
    data[at + 4..at + 8].fill(255);
    std::fs::write(&piped, &data).unwrap();
    for (i, (file, cut)) in [(full, false), (half, true), (piped, false)].into_iter().enumerate() {
        let edit = good("edit", &d.path().join(format!("w{i}")), json!({ "file": file }));
        assert_eq!(edit["warning"].is_string(), cut, "{edit}");
    }
}
