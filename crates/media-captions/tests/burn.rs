//! Burned pixels, found by decoding every frame of the finished video.
use media_captions::JOBS;
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, process::Command};

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

/// A dark moving picture with sound, so an unchanged frame is never mistaken for a caption.
fn source(dir: &Path, name: &str, w: usize, h: usize, fps: &str, frames: usize) -> PathBuf {
    let out = dir.join(name);
    let picture = format!("testsrc2=s={w}x{h}:r={fps},eq=brightness=-0.35:contrast=0.4,trim=end_frame={frames}");
    let sound = format!("sine=r=48000:d={}", frames as f64 / fps.split_once('/').map_or_else(|| fps.parse().unwrap(), |(n, d)| n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap()));
    ffmpeg(&["-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", &sound, "-c:v", "libx264", "-preset", "veryfast", "-c:a", "aac", "-pix_fmt", "yuv420p"], &out);
    out
}

struct Seen {
    size: (usize, usize),
    /// Bounding box of bright pixels in each frame: left, top, right, bottom.
    boxes: Vec<Option<[usize; 4]>>,
}

fn look(file: &Path) -> Seen {
    let p = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"]).arg(file).output().unwrap();
    let text = String::from_utf8(p.stdout).unwrap();
    let mut n = text.trim().split(',').map(|v| v.parse::<usize>().unwrap());
    let size = (n.next().unwrap(), n.next().unwrap());
    let raw = Command::new("ffmpeg").args(["-v", "error", "-threads", "2", "-i"]).arg(file)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "gray", "-"]).output().unwrap().stdout;
    let boxes = raw.chunks_exact(size.0 * size.1).map(|f| {
        let mut b: Option<[usize; 4]> = None;
        for (i, _) in f.iter().enumerate().filter(|p| *p.1 > 190) {
            let (x, y) = (i % size.0, i / size.0);
            let c = b.get_or_insert([x, y, x, y]);
            *c = [c[0].min(x), c[1].min(y), c[2].max(x), c[3].max(y)];
        }
        b
    }).collect();
    Seen { size, boxes }
}

/// The first and last frame of each run of frames with text on them.
fn runs(s: &Seen) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (n, _) in s.boxes.iter().enumerate().filter(|b| b.1.is_some()) {
        match out.last_mut().filter(|r| r.1 + 1 == n) {
            Some(r) => r.1 = n,
            None => out.push((n, n)),
        }
    }
    out
}

fn inside(s: &Seen, percent: [f64; 4]) -> bool {
    let (w, h) = (s.size.0 as f64, s.size.1 as f64);
    s.boxes.iter().flatten().all(|b| {
        b[0] as f64 >= percent[0] / 100. * w && (b[2] + 1) as f64 <= w * (1. - percent[1] / 100.) + 1.
            && b[1] as f64 >= percent[2] / 100. * h && (b[3] + 1) as f64 <= h * (1. - percent[3] / 100.) + 1.
    })
}

fn burn(folder: &Path, mut config: Value) -> Value {
    config["threads"] = 2.into();
    media_core::run(JOBS, "captions-burn", folder, &config).unwrap()
}

/// A cue meant for frames `a` to `b`, given a time a third of a frame off.
fn cue(a: usize, b: usize, fps: f64, text: &str) -> Value {
    let off = |f: usize, by: f64| ((f as f64 + by) / fps).max(0.);
    json!({ "start": off(a, 0.3), "end": off(b + 1, -0.3), "text": text })
}

const WIDE: [f64; 4] = [5., 5., 5., 5.];
const TALL: [f64; 4] = [8., 12., 12., 20.];

#[test]
fn captions_cover_exactly_their_frames() {
    let dir = tempfile::tempdir().unwrap();
    for (fps, rate) in [("24000/1001", 24000. / 1001.), ("25", 25.), ("30000/1001", 30000. / 1001.), ("60000/1001", 60000. / 1001.), ("120", 120.)] {
        for (w, h, safe) in [(640, 360, WIDE), (360, 640, TALL)] {
            let name = format!("{}x{h}-{}", w, fps.replace('/', "_"));
            let video = source(dir.path(), &format!("{name}.mp4"), w, h, fps, 150);
            assert!(runs(&look(&video)).is_empty(), "the picture alone has no bright pixels");
            // First frame, single frame, back to back (no gap), and the very last frame.
            let want = [(0, 9), (12, 12), (20, 40), (60, 99), (130, 149)];
            let mut cues: Vec<Value> = want.iter().map(|(a, b)| cue(*a, *b, rate, "Caption text")).collect();
            cues.splice(3..4, [cue(60, 79, rate, "one"), cue(80, 99, rate, "a good deal wider")]);
            let out = burn(&dir.path().join(&name), json!({ "video": video, "cues": cues, "language": "en" }));
            let seen = look(Path::new(out["output"].as_str().unwrap()));
            assert_eq!(seen.boxes.len(), 150, "{name}: no frame added or lost");
            assert_eq!(runs(&seen), want, "{name}");
            let width = |n: usize| seen.boxes[n].map(|b| b[2] - b[0]).unwrap();
            assert!(width(80) > width(79) * 2 && width(79).abs_diff(width(61)) < 4, "{name}: the text changes on frame 80");
            assert!(inside(&seen, safe), "{name}");
            assert_eq!(out["frames"][1], json!({ "cue": 2, "first": 12, "last": 12 }));
            assert_eq!(out["safe_area"]["outside"], 0);
            assert!(out["flags"].as_array().unwrap().iter().all(|f| f["problem"] == "fast"), "{}", out["flags"]);
            // Control: the same check must notice captions that are one frame late.
            if fps == "30000/1001" && w > h {
                let late: Vec<Value> = want.iter().map(|(a, b)| cue(*a + 1, (*b + 1).min(149), rate, "Caption text")).collect();
                let out = burn(&dir.path().join(name + "late"), json!({ "video": video, "cues": late, "language": "en" }));
                assert_ne!(runs(&look(Path::new(out["output"].as_str().unwrap()))), want);
            }
        }
    }
}

#[test]
fn turned_late_and_uneven_videos_stay_exact() {
    let dir = tempfile::tempdir().unwrap();
    // A phone clip: stored lying down, marked to be turned upright.
    let flat = source(dir.path(), "flat.mp4", 640, 360, "30", 60);
    let phone = dir.path().join("phone.mp4");
    ffmpeg(&["-display_rotation", "90", "-i", flat.to_str().unwrap(), "-c", "copy"], &phone);
    let out = burn(&dir.path().join("phone"), json!({ "video": phone, "language": "en", "cues": [cue(10, 29, 30., "Upright words on a phone clip")] }));
    let seen = look(Path::new(out["output"].as_str().unwrap()));
    assert_eq!(seen.size, (360, 640));
    assert_eq!(runs(&seen), [(10, 29)]);
    assert!(inside(&seen, TALL));

    // Picture that starts half a second after the sound: times follow the sound.
    let late = dir.path().join("late.mkv");
    ffmpeg(&["-i", flat.to_str().unwrap(), "-itsoffset", "0.5", "-i", flat.to_str().unwrap(), "-map", "0:a", "-map", "1:v", "-c", "copy"], &late);
    let out = burn(&dir.path().join("late"), json!({ "video": late, "language": "en", "cues": [{ "start": 1.0, "end": 1.5, "text": "Late" }] }));
    assert_eq!(runs(&look(Path::new(out["output"].as_str().unwrap()))), [(15, 29)]);

    // Uneven frame times, as screen recorders make.
    let uneven = dir.path().join("uneven.mkv");
    ffmpeg(&["-i", flat.to_str().unwrap(), "-an", "-vf", "select='not(eq(mod(n,5),2))'", "-fps_mode", "passthrough", "-c:v", "libx264"], &uneven);
    let times = |f: &Path| -> Vec<f64> {
        let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time", "-of", "csv=p=0"]).arg(f).output().unwrap();
        String::from_utf8(o.stdout).unwrap().lines().map(|l| l.trim_end_matches(',').parse().unwrap()).collect()
    };
    let before = times(&uneven);
    let out = burn(&dir.path().join("uneven"), json!({ "video": uneven, "language": "en", "cues": [{ "start": before[10] + 0.004, "end": before[31] - 0.004, "text": "Uneven" }] }));
    assert_eq!(out["video"]["variable_rate"], true);
    let result = PathBuf::from(out["output"].as_str().unwrap());
    assert_eq!(runs(&look(&result)), [(10, 30)]);
    let after = times(&result);
    assert_eq!(before.len(), after.len());
    let drift = before.iter().zip(&after).map(|(a, b)| (a - before[0] - b + after[0]).abs()).fold(0., f64::max);
    println!("uneven video: frame times moved at most {drift:.4} s");
    assert!(drift < 0.002);
}

#[test]
fn every_script_is_drawn_inside_the_safe_area_from_awkward_folders() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("it's 100% [new], a=b; é 日本 #1");
    std::fs::create_dir(&odd).unwrap();
    let texts = [
        ("en", "Straße café naïve Žluťoučký Ærø {braces} C:\\New \\N"), ("he", "שלום עולם! מחר נפתח את האולפן החדש."), ("ar", "مرحبا بالعالم! هذا برنامج جديد."),
        ("ja", "昨日、友達と一緒に新しい映画を見に行きましたが、とても面白かったです。"), ("zh", "今天我们要做一艘小木船,大约需要一个小时。"), ("ko", "오늘은 작은 나무 배를 만들 거예요."),
        ("en", "Emoji 😀 🎬 👨‍👩‍👧 done"),
    ];
    for (w, h, safe) in [(1280, 720, WIDE), (720, 1280, TALL)] {
        let video = source(&odd, &format!("clip {w}, it's.mp4"), w, h, "25", 20);
        for (n, (language, text)) in texts.iter().enumerate() {
            let out = burn(&odd.join(format!("out's {w} {n}")), json!({ "video": video, "language": language, "cues": [{ "start": 0.2, "end": 0.6, "text": text }] }));
            let seen = look(Path::new(out["output"].as_str().unwrap()));
            assert_eq!(runs(&seen), [(5, 14)], "{language}");
            assert!(inside(&seen, safe), "{language} {w}: {:?}", seen.boxes[6]);
            let flags = out["flags"].to_string();
            assert!(!flags.contains("\"font\"") && !flags.contains("\"outside\"") && !flags.contains("\"blank\""), "{flags}");
            if let Ok(keep) = std::env::var("CAPTION_PICTURES") {
                ffmpeg(&["-i", out["output"].as_str().unwrap(), "-vf", "select=eq(n\\,8)", "-frames:v", "1", "-update", "1"], &Path::new(&keep).join(format!("{w}-{n}-{language}.png")));
            }
        }
    }
    // Control: a letter no font has must be reported, not drawn as a quiet box.
    let video = odd.join("clip 1280, it's.mp4");
    let out = burn(&odd.join("missing"), json!({ "video": video, "language": "en", "cues": [{ "start": 0.2, "end": 0.6, "text": "A \u{10fffd} \u{e0b0}" }] }));
    assert!(out["flags"].to_string().contains("no installed font"), "{}", out["flags"]);
}

#[test]
fn positions_overlaps_and_giant_words_stay_safe() {
    let dir = tempfile::tempdir().unwrap();
    let video = source(dir.path(), "v.mp4", 640, 360, "25", 100);
    let at = |a: f64, anchor: u8, x: Option<f64>, text: &str| {
        let mut c = json!({ "start": a, "end": a + 0.4, "text": text, "place": { "anchor": anchor } });
        if let Some(x) = x { c["place"]["x"] = x.into(); c["place"]["y"] = 1.0.into(); }
        c
    };
    let cues = json!([at(0., 7, None, "Top left"), at(0.4, 9, None, "Top right"), at(0.8, 5, None, "Middle"),
        at(1.2, 8, Some(2.), "Pushed off the edge"), at(1.6, 2, None, &"W".repeat(60)),
        at(2.0, 2, None, "First speaker talking\nover two lines"), at(2.0, 2, None, "Second speaker as well"), at(2.8, 8, None, "Coloured")]);
    let out = burn(&dir.path().join("a"), json!({ "video": video, "language": "en", "cues": cues, "panel": false }));
    let seen = look(Path::new(out["output"].as_str().unwrap()));
    println!("{}", out["flags"]);
    assert!(inside(&seen, WIDE), "{:?}", seen.boxes.iter().step_by(10).collect::<Vec<_>>());
    let b = |n: usize| seen.boxes[n].unwrap();
    assert!(b(5)[0] < 60 && b(5)[3] < 90, "top left {:?}", b(5));
    assert!(b(15)[2] > 580 && b(15)[3] < 90, "top right {:?}", b(15));
    assert!(b(25)[1] > 140 && b(25)[3] < 220, "middle {:?}", b(25));
    assert!(b(55)[3] - b(55)[1] > 50, "overlapping captions stack instead of covering each other: {:?}", b(55));
    let adjusted: Vec<u64> = out["flags"].as_array().unwrap().iter().filter(|f| f["problem"] == "adjusted").map(|f| f["cue"].as_u64().unwrap()).collect();
    assert_eq!(adjusted, [4, 5]);
    // The source is untouched and a finished folder is never written to twice.
    let again = media_core::run(JOBS, "captions-burn", &dir.path().join("a"), &json!({ "video": video, "cues": cues }));
    assert!(again.unwrap_err().contains("already holds"));
}

#[test]
fn sound_is_copied_and_bad_requests_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let video = source(dir.path(), "v.mp4", 320, 180, "25", 50);
    let hash = |f: &Path| Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(f).args(["-map", "0:a", "-c", "copy", "-f", "md5", "-"]).output().unwrap().stdout;
    let bytes = std::fs::read(&video).unwrap();
    let out = burn(&dir.path().join("a"), json!({ "video": video, "language": "en", "cues": [{ "start": 0.5, "end": 1, "text": "Hi" }], "panel": true }));
    assert_eq!(hash(&video), hash(Path::new(out["output"].as_str().unwrap())));
    assert_eq!(bytes, std::fs::read(&video).unwrap());
    let sound = dir.path().join("s.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=d=1"], &sound);
    for (n, (config, words)) in [
        (json!({ "video": sound, "cues": [{ "start": 0, "end": 1, "text": "x" }] }), "no video"),
        (json!({ "video": video, "cues": [{ "start": 60, "end": 61, "text": "x" }] }), "None of these captions"),
        (json!({ "video": video, "cues": [{ "start": 0, "end": 1, "text": "x" }], "text_color": "reddish" }), "must be a color"),
        (json!({ "video": video, "cues": [{ "start": 0, "end": 1, "text": "x" }], "font": "A,B" }), "installed font"),
    ].into_iter().enumerate() {
        let e = media_core::run(JOBS, "captions-burn", &dir.path().join(format!("e{n}")), &config).unwrap_err();
        assert!(e.contains(words), "{e}");
    }
}

#[test]
fn a_few_dropped_frames_do_not_cost_the_last_caption() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("dropped.mp4");
    // Two of 3000 frames missing: far too few to notice in the average rate.
    ffmpeg(&["-f", "lavfi", "-i", "color=c=0x202020:s=320x180:r=30:d=100", "-vf", "select='not(between(n,1500,1501))'", "-fps_mode", "passthrough", "-c:v", "libx264", "-preset", "ultrafast"], &video);
    let out = burn(&dir.path().join("a"), json!({ "video": video, "language": "en", "cues": [
        { "start": 50, "end": 60, "text": "Middle" }, { "start": 98, "end": 100, "text": "To the very end" }] }));
    let seen = look(Path::new(out["output"].as_str().unwrap()));
    assert_eq!(seen.boxes.len(), 2998);
    // Frames 1500 and 1501 are gone, so the nearest frame to 50 s is 1499, at 49.967 s (the next is at 50.067 s).
    let bright = |n: usize| seen.boxes[n].is_some();
    println!("{} {:?}", out["video"], out["flags"]);
    assert!(!bright(1498) && bright(1499) && bright(1797) && !bright(1798) && !bright(2937) && bright(2938));
    assert!(bright(2997), "the last frame lost its caption");
}
