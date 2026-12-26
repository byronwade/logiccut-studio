//! Previews of recordings and settings that are out of the ordinary.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

/// Stream captures change size in the middle. The player shows every picture, so the preview must too.
#[test]
fn a_size_change_keeps_every_picture() {
    let d = tempfile::tempdir().unwrap();
    let mut worst = Vec::new();
    for (name, size) in [("same.ts", "128:72"), ("changed.ts", "256:144")] {
        let (file, ..) = two_halves(d.path(), name, size, "1");
        assert_eq!(numbers(&file), (0..600).collect::<Vec<_>>());
        let edit = good("edit", &d.path().join(format!("e-{name}")), json!({ "file": file }));
        let made = good("preview", &d.path().join(format!("p-{name}")), json!({ "edit": edit["edit"], "height": 72 }));
        worst.push(numbers(&output(&made)).iter().enumerate().map(|(i, n)| (i as i64 - n).abs()).max().unwrap());
    }
    assert!(worst[0] <= 1, "control {worst:?}");
    assert!(worst[1] <= 1, "largest picture error in frames, without and with a size change: {worst:?}");
}

/// A capture that goes from mono to stereo must keep playing the right sound.
#[test]
fn a_channel_change_keeps_the_sound() {
    let d = tempfile::tempdir().unwrap();
    let mut matches = Vec::new();
    for (name, channels) in [("same.ts", "1"), ("changed.ts", "2")] {
        let (file, truth, _) = two_halves(d.path(), name, "128:72", channels);
        let edit = good("edit", &d.path().join(format!("e-{name}")), json!({ "file": file }));
        let made = good("preview", &d.path().join(format!("p-{name}")), json!({ "edit": edit["edit"], "height": 72, "sound": "pcm" }));
        let heard = samples(&output(&made), SR, 1);
        // Four seconds of the second half, found within 0.1 s of where it belongs.
        matches.push(lag(&heard[13 * SR - 4800..17 * SR + 4800], &truth[13 * SR..17 * SR], 4800).1);
    }
    assert!(matches[0] > 0.9, "control {matches:?}");
    assert!(matches[1] > 0.9, "match with the real sound, without and with a channel change: {matches:?}");
}

/// A piece can be left empty by a power cut. It must be made again, not played as missing pictures.
#[test]
fn a_damaged_saved_piece_is_made_again() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp4");
    let (sound, _) = babble(12., 1);
    numbered(&src, "30", 360, &sound, &[]);
    let edit = good("edit", &d.path().join("e"), json!({ "file": src, "ops": [{ "op": "trim", "times": [[4, 5], [8, 9]] }] }));
    let config = json!({ "edit": edit["edit"], "height": 72, "cache": d.path().join("cache") });
    let first = good("preview", &d.path().join("p1"), config.clone());
    let clean = numbers(&output(&first));
    let folder = first["cache"].as_str().unwrap();
    let piece = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap().path();
    let whole = std::fs::read(&piece).unwrap();
    let mut flipped = whole.clone();
    flipped[whole.len() / 2] ^= 1;
    for (i, damage) in [vec![], whole[..whole.len() / 2].to_vec(), vec![0; whole.len()], flipped].iter().enumerate() {
        std::fs::write(&piece, damage).unwrap();
        let again = good("preview", &d.path().join(format!("a{i}")), config.clone());
        assert_eq!(numbers(&output(&again)).len() as i64, again["frames"].as_i64().unwrap());
        assert_eq!(numbers(&output(&again)), clean);
        assert_eq!(again["pieces_encoded"], 1);
    }
    let last = good("preview", &d.path().join("last"), config);
    assert_eq!(last["pieces_encoded"], 0);
}

fn sizes(file: &Path) -> Vec<String> {
    let out = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "frame=width,height", "-of", "csv=p=0"]).arg(file).output().unwrap();
    let mut list: Vec<_> = String::from_utf8(out.stdout).unwrap().lines().map(|l| l.trim_end_matches(',').to_string()).collect();
    list.dedup();
    list
}

/// One preview has one picture size. A part with another shape gets bars and is not stretched.
#[test]
fn a_new_picture_shape_gets_bars() {
    let d = tempfile::tempdir().unwrap();
    let (file, ..) = two_halves(d.path(), "shape.ts", "144:144", "1");
    // A cut on both sides of the change makes pieces that start in each half.
    let edit = good("edit", &d.path().join("e"), json!({ "file": file, "ops": [{ "op": "trim", "times": [[4, 5], [14, 15]] }] }));
    for (height, wanted) in [(0, "128,72"), (108, "192,108")] {
        let made = good("preview", &d.path().join(format!("p{height}")), json!({ "edit": edit["edit"], "height": height }));
        let file = output(&made);
        assert_eq!(sizes(&file), [wanted]);
        assert_eq!(numbers(&file).len() as i64, made["frames"].as_i64().unwrap());
        // Picture 499 has white blocks in its first rows, so white shows how wide the picture is.
        let last = ffmpeg(&["-ss", "14", "-i", text(&file), "-frames:v", "1", "-vf", "scale=128:72", "-pix_fmt", "gray", "-f", "rawvideo", "-"]);
        let lit = |x: usize| (0..72).any(|y| last[y * 128 + x] > 128);
        assert!((0..24).chain(104..128).all(|x| !lit(x)) && (32..96).any(lit), "height {height}");
    }
}

/// Phone video is stored on its side, and some pictures have wide pixels.
#[test]
fn turned_and_wide_pictures_keep_their_shape() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp4");
    let (sound, _) = babble(2., 1);
    numbered(&src, "30", 60, &sound, &[]);
    let (turned, wide) = (d.path().join("turned.mp4"), d.path().join("wide.mp4"));
    ffmpeg(&["-display_rotation", "90", "-i", text(&src), "-c", "copy", text(&turned)]);
    ffmpeg(&["-i", text(&src), "-vf", "setsar=2", text(&wide)]);
    for (file, own, small) in [(&turned, "72,128", "36,64"), (&wide, "256,72", "228,64")] {
        let name = file.file_stem().unwrap().to_str().unwrap();
        let edit = good("edit", &d.path().join(format!("e-{name}")), json!({ "file": file }));
        for (height, wanted) in [(0, own), (64, small)] {
            let made = good("preview", &d.path().join(format!("p-{name}{height}")), json!({ "edit": edit["edit"], "height": height }));
            assert_eq!(sizes(&output(&made)), [wanted], "{name}");
        }
    }
}

/// Broken samples must not spread into the preview, in any sound format.
#[test]
fn broken_samples_do_not_spread() {
    let d = tempfile::tempdir().unwrap();
    let (mut sound, _) = babble(4., 2);
    let truth = sound.clone();
    let check = |name: &str, sound: &[f32]| {
        let src = d.path().join(format!("{name}.wav"));
        write_sound(&src, sound, "1", "pcm_f32le");
        // The cut puts a broken sample inside a crossfade.
        let edit = good("edit", &d.path().join(name), json!({ "file": src, "ops": [{ "op": "trim", "times": [[1, 1.5]] }] }));
        ["pcm", "flac", "aac"].map(|codec| {
            let made = good("preview", &d.path().join(format!("{name}-{codec}")), json!({ "edit": edit["edit"], "sound": codec }));
            let heard = samples(&output(&made), SR, 1);
            assert!(heard.iter().all(|x| x.is_finite() && x.abs() < 1.), "{name} {codec}");
            lag(&heard[2 * SR - 2400..3 * SR + 2400], &truth[5 * SR / 2..7 * SR / 2], 2400).1
        })
    };
    let clean = check("clean", &sound);
    (sound[SR], sound[2 * SR]) = (f32::NAN, f32::INFINITY);
    let broken = check("broken", &sound);
    println!("match with the real sound in pcm, flac and aac: clean {clean:.3?}, with broken samples {broken:.3?}");
    assert!(clean[0] > 0.99 && clean.iter().zip(&broken).all(|(a, b)| (a - b).abs() < 0.01));
}

#[test]
fn settings_are_checked() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp4");
    let (sound, _) = babble(3., 1);
    numbered(&src, "30", 90, &sound, &[]);
    let edit = good("edit", &d.path().join("e"), json!({ "file": src }));
    let mut n = 0;
    let mut run = |edit: &Value, more: Value| {
        n += 1;
        let mut config = json!({ "edit": edit["edit"], "height": 72 });
        config.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        job("preview", &d.path().join(format!("p{n}")), config)
    };
    for (more, part) in [
        (json!({ "sound": 5 }), "sound must be"), (json!({ "sound": "mp3" }), "sound must be"), (json!({ "height": 1 }), "height must be"),
        (json!({ "seconds": 0 }), "at least one frame"), (json!({ "start": 99 }), "start must be"),
    ] {
        let r = run(&edit, more);
        assert!(r["error"].as_str().is_some_and(|e| e.contains(part)), "wanted {part}: {r}");
    }
    let r = run(&edit, json!({ "start": 1, "seconds": 1e300, "sound": null }));
    assert_eq!(r["frames"], 60, "{r}");

    // FLAC and AAC hold at most 8 channels.
    let many = d.path().join("ten.wav");
    write_sound(&many, &sound[..2 * SR], "10", "pcm_s16le");
    let edit = good("edit", &d.path().join("ten"), json!({ "file": many }));
    for codec in ["flac", "aac"] {
        let error = run(&edit, json!({ "sound": codec }))["error"].as_str().unwrap().to_string();
        assert!(error.contains("10 sound channels") && !error.contains('\n'), "{error}");
    }
    let made = run(&edit, json!({}));
    assert_eq!(samples(&output(&made), SR, 10), samples(&many, SR, 10));
}

#[test]
fn a_wrong_part_gets_a_short_answer() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.wav");
    write_sound(&file, &babble(3.337, 2).0, "1", "pcm_s16le");
    let edit = good("edit", &d.path().join("e"), json!({ "file": file }))["edit"].clone();
    for (i, (key, value)) in [("seconds", json!(-1)), ("seconds", json!("2")), ("seconds", json!(0)), ("start", json!(-1)), ("start", json!(99))].into_iter().enumerate() {
        let r = job("preview", &d.path().join(format!("p{i}")), json!({ "edit": edit, key: value }));
        let error = r["error"].as_str().unwrap_or_else(|| panic!("{r}"));
        println!("{key} {value}: {error}");
        assert!(error.len() < 80, "{error}");
    }
    // More than there is means up to the end.
    let r = good("preview", &d.path().join("all"), json!({ "edit": edit, "seconds": 1e12 }));
    assert_eq!(samples(&output(&r), SR, 1).len(), 334 * SR / 100);
}
