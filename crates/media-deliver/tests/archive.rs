mod common;
use common::*;
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, io::Write, path::Path, process::{Command, Stdio}, time::Instant};

const LUT: &str = "LUT_3D_SIZE 2\n0 0 0.1\n0.9 0 0\n0 0.9 0\n0.9 1 0\n0 0 1\n1 0 0.9\n0 1 0.9\n1 1 1\n";

/// A camera file with B-frames, open groups and a timecode, a phone file with uneven frames, music, a still,
/// a LUT, an image sequence, two different files with one name, and a second project used as a clip.
fn studio(dir: &Path) -> Value {
    fs::create_dir_all(dir.join("cards/A")).unwrap();
    fs::create_dir_all(dir.join("cards/B")).unwrap();
    fs::create_dir_all(dir.join("frames/part")).unwrap();
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30000/1001:d=60", "-f", "lavfi", "-i", "anoisesrc=d=60:c=pink:r=48000:a=0.3:seed=5",
        "-c:v", "libx264", "-preset", "fast", "-g", "60", "-bf", "3", "-x264-params", "open-gop=1:threads=2", "-c:a", "aac", "-timecode", "01:00:00;00"], &dir.join("cards/A/clip.mov"));
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=s=320x240:r=25", "-f", "lavfi", "-i", "sine=f=500:r=48000", "-t", "30",
        "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-c:a", "aac"], &dir.join("cards/B/clip.mov"));
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=360x640:r=60:d=20,select='mod(n,7)*mod(n,3)'", "-f", "lavfi", "-i", "sine=f=900:r=44100:d=20",
        "-fps_mode", "vfr", "-c:v", "libx264", "-preset", "veryfast", "-g", "30", "-c:a", "aac"], &dir.join("phone é.mp4"));
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=d=120:c=brown:r=48000:a=0.4:seed=9", "-ac", "2", "-c:a", "pcm_s24le"], &dir.join("music.wav"));
    ffmpeg(&["-f", "lavfi", "-i", "smptebars=s=500x300", "-frames:v", "1"], &dir.join("title.png"));
    fs::write(dir.join("look.cube"), LUT).unwrap();
    fs::write(dir.join("frames/0001.txt"), "one").unwrap();
    fs::write(dir.join("frames/part/0002.txt"), "two").unwrap();
    let nested = json!({"format": "logiccut.project/1", "paths": {"n1": dir.join("cards/B/clip.mov")}, "files": [{"id": "look", "role": "lut", "path": dir.join("look.cube")}],
        "movie": {"format": "logiccut.movie/1", "title": "Intro", "rate": "25", "width": 640, "height": 360, "assets": [{"id": "n1", "name": "clip.mov", "kind": "video", "duration": 30.0}],
            "tracks": [{"id": "v"}], "clips": [{"id": "c", "track": "v", "kind": "video", "asset": "n1", "at": 0, "n": 60, "src": 14.2, "fit": "fill", "lut": "look"}]}});
    fs::write(dir.join("intro.json"), nested.to_string()).unwrap();
    let asset = |id: &str, name: &str, kind: &str, d: f64| json!({"id": id, "name": name, "kind": kind, "duration": d, "path": dir.join(name), "timecode": ""});
    let clip = |id: &str, track: &str, kind: &str, asset: &str, at: u64, n: u64, src: f64| json!({"id": id, "track": track, "kind": kind, "asset": asset, "at": at, "n": n, "src": src});
    let mut fast = clip("c5", "v2", "video", "phone", 150, 40, 9.7);
    fast["speed"] = json!(2.0);
    fast["opacity"] = json!(0.6);
    let mut back = clip("c6", "v1", "video", "cam", 190, 30, 24.0);
    back["reverse"] = json!(true);
    let mut quiet = clip("c4", "a1", "audio", "song", 10, 200, 61.234);
    quiet["gain"] = json!(-8.0);
    json!({"format": "logiccut.project/1",
        "movie": {"format": "logiccut.movie/1", "title": "Trip: day 1", "rate": "30000/1001", "width": 1280, "height": 720,
            "assets": [asset("cam", "cards/A/clip.mov", "video", 60.0), asset("phone", "phone é.mp4", "video", 20.0), asset("song", "music.wav", "audio", 120.0),
                asset("still", "title.png", "image", 5.0), asset("intro", "intro.json", "video", 2.4)],
            "tracks": [{"id": "v1"}, {"id": "v2"}, {"id": "a1"}],
            "clips": [clip("c1", "v1", "video", "cam", 0, 70, 21.355), clip("c2", "v1", "video", "cam", 70, 50, 48.0), clip("c3", "v1", "video", "intro", 120, 70, 0.0),
                clip("c7", "v2", "image", "still", 5, 30, 0.0), quiet, fast, back]},
        "paths": {"cam": dir.join("cards/A/clip.mov"), "phone": dir.join("phone é.mp4"), "song": dir.join("music.wav"), "still": dir.join("title.png"), "intro": dir.join("intro.json")},
        "files": [{"id": "seq", "role": "image sequence", "path": dir.join("frames")}]})
}

/// Decoded frames and samples, hashed by FFmpeg rather than by the renderer.
fn decoded(file: &Path) -> (String, String) {
    let text = |args: &[&str]| String::from_utf8(raw(file, args)).unwrap();
    (text(&["-map", "0:v", "-f", "framemd5"]), text(&["-map", "0:a", "-f", "md5"]))
}
fn texts(root: &Path) -> String {
    snapshot(root).into_iter().filter(|(n, _)| n.ends_with(".json") || n.ends_with(".sha256")).map(|(_, f)| String::from_utf8(f.0).unwrap()).collect()
}

#[test]
fn an_archive_works_with_the_originals_gone() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let project = studio(&home);
    let before = snapshot(&home);
    let r = job("project-render", &d.path().join("r0"), json!({"project": project, "height": 360, "threads": 2}));
    assert!(r["error"].is_null(), "{r}");
    let truth = decoded(r["output"].as_str().unwrap().as_ref());
    assert_eq!(truth.0.lines().filter(|l| !l.starts_with('#')).count(), 220);
    for trim in [false, true] {
        // An unrelated folder already has the name the second time.
        if trim {
            fs::create_dir(d.path().join("safe/Trip day 1")).unwrap();
        }
        let clock = Instant::now();
        let a = job("archive-make", &d.path().join(format!("a{trim}")), json!({"project": project, "destination": d.path().join("safe"), "trim": trim, "handles": 0.5, "threads": 2}));
        assert_eq!(a["complete"], true, "{a}");
        let made = Path::new(a["archive"].as_str().unwrap()).to_owned();
        println!("trim {trim}: {} files, {} of {} bytes, whole {}, {:?}", a["files"], a["bytes"], a["original_bytes"], a["kept_whole"], clock.elapsed());
        assert_eq!(made.file_name().unwrap(), if trim { "Trip day 1 2" } else { "Trip day 1" });
        assert_eq!(a["projects"], 2);
        assert_eq!(snapshot(&home), before, "originals must not change");
        // A different, otherwise empty folder, with the originals out of reach.
        let clean = d.path().join(format!("other pc {trim}"));
        fs::create_dir(&clean).unwrap();
        fs::rename(&made, clean.join("moved")).unwrap();
        fs::rename(&home, d.path().join("gone")).unwrap();
        let moved = clean.join("moved");
        let all = texts(&moved);
        let hidden = d.path().file_name().unwrap().to_str().unwrap();
        assert!(!all.contains(hidden) && !all.contains(":\\"), "no paths from the first PC");
        let manifest: Value = serde_json::from_slice(&fs::read(moved.join("manifest.json")).unwrap()).unwrap();
        for f in manifest["files"].as_array().unwrap() {
            assert_eq!(certutil(&moved.join(f["file"].as_str().unwrap())), f["sha256"].as_str().unwrap(), "{f}");
        }
        let v = job("archive-verify", &d.path().join(format!("v{trim}")), json!({"archive": moved, "threads": 2}));
        assert_eq!((&v["complete"], &v["render"]["status"]), (&json!(true), &json!("same")), "{v}");
        let r = job("project-render", &d.path().join(format!("r{trim}")), json!({"project": moved.join("project.json"), "height": 360, "threads": 2}));
        assert!(r["error"].is_null(), "{r}");
        assert!(decoded(r["output"].as_str().unwrap().as_ref()) == truth, "the render from the archive differs");
        if trim {
            assert!(a["bytes"].as_u64().unwrap() * 2 < a["original_bytes"].as_u64().unwrap(), "{a}");
            // One source with two distant parts becomes two files. The nested project's source is cut as well.
            assert!(a["trimmed_files"].as_u64().unwrap() >= 4, "{a}");
            let cut = manifest["files"].as_array().unwrap().iter().find(|f| f["original"]["name"] == "clip.mov" && f["holds"]["from"] == 20.855).unwrap();
            let info = show(&moved.join(cut["file"].as_str().unwrap()));
            // 600600 / 30000 s = frame 600 of 29.97, so the drop-frame clock reads 20;00.
            assert_eq!(info["format"]["tags"]["timecode"].as_str().or(stream(&info, "video")["tags"]["timecode"].as_str()), Some("01:00:20;00"), "{info}");
            assert!(cut["holds"]["starts_at"].as_f64().unwrap() <= 21.355 - 0.5 && cut["holds"]["to"].as_f64().unwrap() >= 21.355 + 70. * 1.001 / 30. + 0.49, "handles {cut}");
        }
        fs::rename(d.path().join("gone"), &home).unwrap();
    }
    // The comparison has to notice one frame.
    let mut off = project.clone();
    off["movie"]["clips"][0]["src"] = json!(21.355 + 1.001 / 30.);
    let r = job("project-render", &d.path().join("off"), json!({"project": off, "height": 360, "threads": 2}));
    let wrong = decoded(r["output"].as_str().unwrap().as_ref());
    assert!(wrong.0 != truth.0 && wrong.1 != truth.1);
}

#[test]
fn pieces_describe_themselves_and_matroska_stays_whole() {
    let d = tempfile::tempdir().unwrap();
    // Matroska keeps time in whole milliseconds, so frames and sound packets sit slightly off their true places.
    let file = d.path().join("obs.mkv");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30000/1001:d=60", "-f", "lavfi", "-i", "anoisesrc=d=60:c=pink:r=48000:a=0.3:seed=8", "-ac", "2",
        "-c:v", "libx264", "-preset", "veryfast", "-g", "60", "-bf", "2", "-c:a", "aac"], &file);
    let time = file.metadata().unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos().to_string();
    let clip = |id: &str, kind: &str, at: u64, src: f64| json!({"id": id, "track": kind, "kind": kind, "asset": "a", "at": at, "n": 60, "src": src});
    let project = json!({"format": "logiccut.project/1", "paths": {"a": file}, "movie": {"format": "logiccut.movie/1", "title": "OBS", "rate": "30000/1001", "width": 320, "height": 180,
        "assets": [{"id": "a", "name": "obs.mkv", "kind": "video", "duration": 60.0, "size": file.metadata().unwrap().len(), "modified": time, "audio": [{"codec": "aac", "rate": 48000, "start": 0.0, "duration": 60.0}]}],
        "tracks": [{"id": "video"}, {"id": "audio"}], "clips": [clip("1", "video", 0, 20.25), clip("2", "video", 60, 40.0), clip("3", "audio", 30, 21.111)]}});
    let make = |name: &str, project: &Value| {
        let original = job("project-render", &d.path().join(format!("{name}1")), json!({"project": project, "threads": 2}));
        let a = job("archive-make", &d.path().join(format!("{name}a")), json!({"project": project, "destination": d.path().join(name), "trim": true, "threads": 2}));
        let root = Path::new(a["archive"].as_str().unwrap()).to_owned();
        let copy = job("project-render", &d.path().join(format!("{name}2")), json!({"project": root.join("project.json"), "threads": 2}));
        assert!(decoded(original["output"].as_str().unwrap().as_ref()) == decoded(copy["output"].as_str().unwrap().as_ref()));
        (a, root)
    };
    let (a, _) = make("mkv", &project);
    assert_eq!((&a["complete"], a["trimmed_files"].as_u64()), (&json!(true), Some(0)), "{a}");
    assert!(a["kept_whole"][0]["reason"].as_str().unwrap().contains("Matroska"));
    // The same recording as a MOV file is cut in two.
    let mov = d.path().join("obs.mov");
    ffmpeg(&["-i", file.to_str().unwrap(), "-c:v", "copy", "-c:a", "pcm_s16le"], &mov);
    let mut project = project;
    project["paths"]["a"] = json!(mov);
    let (a, root) = make("mov", &project);
    println!("{a}");
    assert_eq!((&a["complete"], a["trimmed_files"].as_u64()), (&json!(true), Some(2)), "{a}");
    // What Studio remembers about each file has to describe the piece, or it reports a changed original.
    let list: Value = serde_json::from_slice(&fs::read(root.join("project.json")).unwrap()).unwrap();
    for asset in list["movie"]["assets"].as_array().unwrap() {
        let piece = root.join(list["paths"][asset["id"].as_str().unwrap()].as_str().unwrap());
        let (meta, info) = (piece.metadata().unwrap(), show(&piece));
        assert_eq!(asset["size"], meta.len());
        assert_eq!(asset["modified"], meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos().to_string());
        let n = |v: &Value| v.as_str().unwrap().parse::<f64>().unwrap();
        assert!((asset["audio"][0]["start"].as_f64().unwrap() - (n(&stream(&info, "audio")["start_time"]) - n(&info["format"]["start_time"]))).abs() < 1e-6, "{asset}");
    }
}

#[test]
fn renderer_shows_the_right_frame_and_sample() {
    // Frame n is a flat grey of level n, checked by plain arithmetic.
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("count.mov");
    ffmpeg(&["-f", "lavfi", "-i", "color=black:s=64x64:r=30000/1001:d=8,format=gray,geq=lum=N", "-f", "lavfi", "-i", "aevalsrc=mod(n\\,20000)/40000:s=48000:d=8",
        "-c:v", "png", "-c:a", "pcm_s16le"], &file);
    let clip = |id: &str, kind: &str, at: u64, n: u64, src: f64| json!({"id": id, "track": kind, "kind": kind, "asset": "a", "at": at, "n": n, "src": src, "mute": kind == "video"});
    let project = json!({"format": "logiccut.project/1", "paths": {"a": file}, "movie": {"format": "logiccut.movie/1", "rate": "30000/1001", "width": 64, "height": 64,
        "assets": [{"id": "a"}], "tracks": [{"id": "video"}, {"id": "audio"}],
        "clips": [clip("1", "video", 0, 10, 100. * 1.001 / 30.), clip("2", "video", 10, 5, 7. * 1.001 / 30. + 0.01), clip("3", "audio", 5, 10, 1.5)]}});
    let r = job("project-render", &d.path().join("r"), json!({"project": project, "threads": 2}));
    let out = Path::new(r["output"].as_str().unwrap());
    let seen: Vec<u8> = raw(out, &["-map", "0:v", "-pix_fmt", "gray", "-f", "rawvideo"]).chunks(64 * 64).map(|f| f[2000]).collect();
    assert_eq!(seen, (100..110).chain(7..12).collect::<Vec<u8>>());
    let sound: Vec<i16> = raw(out, &["-map", "0:a", "-f", "s16le"]).chunks(4).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(sound.len(), 24024);
    // 5 frames is 8008 samples, and 1.5 s into the ramp is sample 72000, so its value is (72000 % 20000) / 40000.
    assert!(sound[..8008].iter().all(|s| *s == 0));
    let level = |n: f64| n / 40000. * 32767.;
    for i in [0usize, 1, 5000, 15000] {
        let want = level(((72000 + i) % 20000) as f64);
        assert!((sound[8008 + i] as f64 - want).abs() <= 1.5, "{i}: {} {want}", sound[8008 + i]);
    }
}

#[test]
fn damage_is_found() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let a = job("archive-make", &d.path().join("a"), json!({"project": studio(&home), "destination": d.path().join("safe"), "proof": false, "name": "CON"}));
    let root = Path::new(a["archive"].as_str().unwrap()).to_owned();
    assert_eq!(root.file_name().unwrap(), "_CON");
    let media: Vec<_> = fs::read_dir(root.join("media")).unwrap().map(|e| e.unwrap().path()).collect();
    let mut bytes = fs::read(&media[0]).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(&media[0], bytes).unwrap();
    fs::remove_file(&media[1]).unwrap();
    fs::write(root.join("media/extra.txt"), "x").unwrap();
    let v = job("archive-verify", &d.path().join("v"), json!({"archive": root}));
    let found: BTreeSet<_> = v["problems"].as_array().unwrap().iter().map(|p| p["problem"].as_str().unwrap().to_owned()).collect();
    assert_eq!(v["complete"], false);
    assert!(found.contains("changed") && found.contains("missing"), "{v}");
    assert_eq!(v["unexpected_files"], json!(["media/extra.txt"]));
}

#[test]
fn missing_files_loops_and_escapes_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let mut project = studio(&home);
    let safe = d.path().join("safe");
    fs::remove_file(home.join("look.cube")).unwrap();
    let r = job("archive-make", &d.path().join("a"), json!({"project": project, "destination": safe}));
    assert!(error(&r).contains("lut"), "{r}");
    assert!(!safe.exists());
    let r = job("archive-make", &d.path().join("b"), json!({"project": project, "destination": safe, "allow_missing": true}));
    assert_eq!((&r["complete"], r["missing"].as_array().unwrap().len()), (&json!(false), 1), "{r}");
    // A project that uses itself.
    let mut nested: Value = serde_json::from_slice(&fs::read(home.join("intro.json")).unwrap()).unwrap();
    nested["paths"]["n1"] = json!(home.join("intro.json"));
    fs::write(home.join("intro.json"), nested.to_string()).unwrap();
    let r = job("archive-make", &d.path().join("c"), json!({"project": project, "destination": safe}));
    assert!(error(&r).contains("uses itself"), "{r}");
    // A project file from someone else cannot reach outside its own folder with a relative path.
    nested["paths"]["n1"] = json!("../../secret.mov");
    fs::write(home.join("intro.json"), nested.to_string()).unwrap();
    assert!(job("archive-make", &d.path().join("d"), json!({"project": project, "destination": safe}))["error"].is_string());
    project["paths"]["cam"] = json!("relative.mov");
    assert!(job("archive-make", &d.path().join("e"), json!({"project": project, "destination": safe}))["error"].is_string());
}

#[test]
fn trimming_keeps_recorded_times_right() {
    // Studio finds the recorded moment of a frame as src + recordOffset (movie-model.js).
    let d = tempfile::tempdir().unwrap();
    let clip = d.path().join("clip.mov");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=40", "-f", "lavfi", "-i", "sine=r=48000:d=40", "-c:v", "libx264", "-g", "25", "-c:a", "pcm_s16le"], &clip);
    let mut p = listing("Trip", &[&clip]);
    p["movie"]["clips"][0]["src"] = json!(30.0);
    p["movie"]["clips"][0]["recordOffset"] = json!(-20.0);
    let a = job("archive-make", &d.path().join("a"), json!({"project": p, "destination": d.path().join("safe"), "trim": true, "threads": 2}));
    assert_eq!(a["trimmed_files"], 1, "{a}");
    let made: Value = serde_json::from_slice(&fs::read(Path::new(a["archive"].as_str().unwrap()).join("project.json")).unwrap()).unwrap();
    let c = &made["movie"]["clips"][0];
    let when = c["src"].as_f64().unwrap() + c["recordOffset"].as_f64().unwrap();
    assert!((when - 10.).abs() < 0.001, "recorded at 10 s, now {when} s");
}

#[test]
fn long_reversed_clips_are_turned_round_in_parts() {
    // Frame n is a flat grey of level n. At this height a part is 28 frames, so these clips need several.
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("count.mov");
    ffmpeg(&["-f", "lavfi", "-i", "color=black:s=64x64:r=25:d=8,format=gray,geq=lum=N", "-c:v", "libx264", "-qp", "0", "-g", "40", "-bf", "2"], &file);
    let clip = |at: u64, n: u64, src: f64, speed: f64| json!({"id": format!("c{at}"), "track": "v", "kind": "video", "asset": "a", "at": at, "n": n, "src": src, "speed": speed, "reverse": true});
    let project = json!({"format": "logiccut.project/1", "paths": {"a": file}, "movie": {"format": "logiccut.movie/1", "rate": "25", "width": 64, "height": 64,
        "assets": [{"id": "a"}], "tracks": [{"id": "v"}], "clips": [clip(0, 100, 0.4, 1.), clip(100, 60, 1., 2.), clip(160, 70, 7., 1.), clip(230, 30, 2., 0.)]}});
    let r = job("project-render", &d.path().join("r"), json!({"project": project, "height": 1080, "threads": 2}));
    assert!(r["error"].is_null(), "{r}");
    let seen: Vec<i32> = raw(r["output"].as_str().unwrap().as_ref(), &["-vf", "crop=8:8:500:500", "-pix_fmt", "gray", "-f", "rawvideo"]).chunks(64).map(|f| f[30] as i32).collect();
    let mut want: Vec<i32> = (10..110).rev().collect();
    want.extend((0..60).rev().map(|i| 25 + i * 2));
    // The third runs past the end of its file, so backwards it starts by holding the last frame. The fourth is a freeze.
    want.extend((0..70).rev().map(|i| (175 + i).min(199)));
    want.extend([50; 30]);
    // x264 stores video levels, so a step may round.
    let worst = seen.iter().zip(&want).map(|(a, b)| (a - b).abs()).max().unwrap();
    assert!(seen.len() == want.len() && worst <= 1, "off by {worst}: {seen:?}");
}

#[test]
fn a_nested_project_is_rendered_once() {
    let d = tempfile::tempdir().unwrap();
    let mut below = d.path().join("clip.mp4");
    movie(&below, 2);
    for i in 0..6 {
        let next = d.path().join(format!("p{i}.json"));
        fs::write(&next, listing(&i.to_string(), &[&below, &below, &below]).to_string()).unwrap();
        below = next;
    }
    let out = d.path().join("r");
    let r = job("project-render", &out, json!({"project": below, "height": 64, "threads": 2}));
    assert_eq!(r["frames"], 75, "{r}");
    println!("6 levels, 3 uses each: {} s. Rendering every use would take 364 renders.", r["seconds"]);
    let left: BTreeSet<_> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(left, ["progress.json", "receipt.json", "render.nut"].map(String::from).into(), "no working files are left");
}

/// Pictures are turned round in parts, but reversed sound is still held in memory whole.
#[test]
#[ignore = "a known limit: about 0.4 MB for each second of a reversed clip"]
fn long_reversed_sound_uses_little_memory() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("long.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=r=48000:d=1800", "-ac", "2"], &file);
    let project = json!({"format": "logiccut.project/1", "paths": {"a": file}, "movie": {"format": "logiccut.movie/1", "rate": "25", "width": 64, "height": 64, "assets": [{"id": "a"}],
        "tracks": [{"id": "t"}], "clips": [{"id": "c", "track": "t", "kind": "audio", "asset": "a", "at": 0, "n": 45000, "src": 0.0, "reverse": true}]}});
    let mut job = Command::new(env!("CARGO_BIN_EXE_media-deliver")).arg("project-render").arg(d.path().join("r")).arg("--json-result")
        .stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    job.stdin.take().unwrap().write_all(json!({"project": project, "height": 64, "threads": 2}).to_string().as_bytes()).unwrap();
    let ask = format!("(Get-CimInstance Win32_Process -Filter 'ParentProcessId={}' | Measure-Object PeakWorkingSetSize -Maximum).Maximum", job.id());
    let mut most = 0u64;
    while job.try_wait().unwrap().is_none() {
        let out = Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().unwrap().stdout;
        most = most.max(String::from_utf8_lossy(&out).trim().parse().unwrap_or(0) / 1024);
    }
    assert!(most < 300, "FFmpeg used {most} MB for 1800 s");
}
