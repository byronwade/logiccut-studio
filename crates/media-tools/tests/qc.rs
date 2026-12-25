mod common;
use common::*;
use serde_json::{json, Value};
use std::{fs, path::Path};

const FF: [&str; 8] = ["-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-c:a", "pcm_s16le"];
fn make(file: &Path, video: &str, audio: &str) {
    let mut a = vec!["-f", "lavfi", "-i", video, "-f", "lavfi", "-i", audio];
    a.extend(FF);
    ffmpeg(&a, file);
}
fn near(f: &Value, kind: &str, a: f64, b: f64) -> bool {
    f["type"] == kind && (f["start"].as_f64().unwrap() - a).abs() < 0.12 && (f["end"].as_f64().unwrap() - b).abs() < 0.12
}

#[test]
fn finds_each_injected_fault_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n);
    // A tone at 0.95 is loud and clean. Doubling it for half a second clips it.
    make(&p("bad.mkv"),
        "testsrc2=s=320x180:r=30:d=20,drawbox=c=black:t=fill:enable='between(t,4,4.45)',loop=loop=75:size=1:start=300,trim=0:20",
        "aevalsrc='if(between(t,12,14),0,0.95*sin(2*PI*330*t)*if(between(t,17,17.5),2,1))':d=20:s=48000");
    make(&p("clean.mkv"), "testsrc2=s=320x180:r=30:d=20", "aevalsrc='0.95*sin(2*PI*330*t)':d=20:s=48000");
    make(&p("dark.mkv"), "testsrc2=s=320x180:r=30:d=10,eq=brightness=-0.3:contrast=0.4", "anoisesrc=d=10:a=0.01:c=pink:r=48000");
    make(&p("music.mkv"), "mandelbrot=s=320x180:r=30,trim=0:10", "anoisesrc=d=10:a=0.9:c=brown:r=48000,alimiter=limit=0.97:level=false");
    // A locked-off camera with ordinary sensor noise is not a frozen picture.
    make(&p("tripod.mkv"), "smptebars=s=320x180:r=30:d=10,noise=alls=12:allf=t", "sine=d=10");
    let r = job("qc", &p("a"), json!({"files": [p("bad.mkv"), p("clean.mkv"), p("dark.mkv"), p("music.mkv"), p("gone.mkv"), p("tripod.mkv")]}));
    println!("{r:#}");
    let flags = |i: usize| r["files"][i]["flags"].as_array().unwrap();
    let bad = flags(0);
    for (kind, a, b) in [("black", 4., 4.47), ("frozen", 10., 12.5), ("silence", 12., 14.), ("clipping", 17., 17.5)] {
        assert_eq!(bad.iter().filter(|f| near(f, kind, a, b)).count(), 1, "{kind}: {bad:?}");
    }
    assert_eq!(bad.len(), 4, "{bad:?}");
    for i in [1, 2, 3, 5] { assert!(flags(i).is_empty(), "false alarm in file {i}: {:?}", flags(i)) }
    assert_eq!(flags(4)[0]["type"], "missing_media");
    assert_eq!(r["passed"], false);
}

#[test]
fn reports_damage_missing_sound_and_short_sound() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n);
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=8", "-c:v", "libx264", "-preset", "ultrafast"], &p("mute.mkv"));
    let mut bytes = std::fs::read(p("mute.mkv")).unwrap();
    let at = bytes.len() / 2;
    for b in &mut bytes[at..at + 40_000] { *b = 0x55 }
    std::fs::write(p("damaged.mkv"), &bytes).unwrap();
    std::fs::write(p("text.mp4"), b"not a video").unwrap();
    make(&p("short.mkv"), "testsrc2=s=320x180:r=30:d=8", "sine=d=5");
    let r = job("qc", &p("a"), json!({"files": [p("mute.mkv"), p("damaged.mkv"), p("text.mp4"), p("short.mkv")], "expect_audio": true}));
    println!("{r:#}");
    let has = |i: usize, k: &str| r["files"][i]["flags"].as_array().unwrap().iter().any(|f| f["type"] == k);
    assert!(has(0, "missing_audio") && !has(0, "damaged_media"));
    assert!(has(1, "damaged_media"));
    assert!(has(2, "unreadable_media"));
    assert!(has(3, "length_mismatch"));
}

fn kinds(r: &Value) -> Vec<String> {
    r["files"][0]["flags"].as_array().unwrap_or_else(|| panic!("{r}")).iter().map(|f| f["type"].as_str().unwrap().into()).collect()
}

/// Limited to 0.97 and never clipped, like most finished music.
fn limited(rate: u32) -> Value {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("music.wav");
    ffmpeg(&["-f", "lavfi", "-i", &format!("anoisesrc=d=12:a=0.9:c=brown:r={rate}:seed=5"), "-af", "volume=6,alimiter=limit=0.97:level=false:attack=0.1:release=1", "-c:a", "pcm_s24le"], &src);
    job("qc", &d.path().join("out"), json!({"file": src}))
}
#[test]
fn control_limited_sound_at_48000_is_clean() {
    assert_eq!(kinds(&limited(48000)), [""; 0]);
}
#[test]
fn limited_sound_at_44100_is_not_clipping() {
    assert_eq!(kinds(&limited(44100)), [""; 0]);
}

#[test]
fn limited_sound_at_96000_is_not_clipping() {
    assert_eq!(kinds(&limited(96000)), [""; 0]);
}

/// The top of a clean low tone is nearly flat, and more so at high rates.
#[test]
fn low_tones_are_clean_until_they_clip() {
    let d = tempfile::tempdir().unwrap();
    let (mut files, mut clip) = (Vec::new(), Vec::new());
    for rate in [44100, 96000] {
        for hz in [20, 30, 60] {
            for (level, codec) in [(0.9999, "pcm_s16le"), (1., "pcm_s24le"), (1.12, "pcm_s16le"), (1.12, "pcm_s24le")] {
                let f = d.path().join(format!("{rate}-{hz}-{level}-{codec}.wav"));
                ffmpeg(&["-f", "lavfi", "-i", &format!("aevalsrc='clip({level}*sin(2*PI*{hz}*t),-1,1)':d=2:s={rate}"), "-c:a", codec], &f);
                files.push(f);
                clip.push(level > 1.);
            }
        }
    }
    let r = job("qc", &d.path().join("out"), json!({"files": files}));
    let wrong: Vec<_> = (0..files.len()).filter(|i| r["files"][i]["flags"].as_array().unwrap().is_empty() == clip[*i]).map(|i| &r["files"][i]).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn silence_names_its_track() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("two.mkv");
    ffmpeg(&["-f", "lavfi", "-i", "sine=d=8", "-f", "lavfi", "-i", "sine=d=8,volume=0:enable='between(t,3,6)'", "-map", "0", "-map", "1", "-c:a", "pcm_s16le"], &src);
    let r = job("qc", &d.path().join("out"), json!({"file": src}));
    let flags = r["files"][0]["flags"].as_array().unwrap();
    assert!(flags.len() == 1 && near(&flags[0], "silence", 3., 6.) && flags[0]["audio_track"] == 1, "{r}");
}

#[test]
fn a_guessed_length_is_not_called_cut_short() {
    let d = tempfile::tempdir().unwrap();
    let (mp3, aac) = (d.path().join("plain.mp3"), d.path().join("vbr.aac"));
    let quiet_then_loud = "aevalsrc='if(lt(t,20),0.01,0.4)*sin(2*PI*330*t)+if(lt(t,20),0,0.1)*random(0)':d=40:s=48000";
    ffmpeg(&["-f", "lavfi", "-i", quiet_then_loud, "-q:a", "2", "-write_xing", "0"], &mp3);
    ffmpeg(&["-f", "lavfi", "-i", quiet_then_loud, "-q:a", "1.5"], &aac);
    let r = job("qc", &d.path().join("out"), json!({"files": [mp3, aac]}));
    assert_eq!(r["passed"], true, "{r}");
}

#[test]
fn clipped_dialogue_in_the_center_channel_is_found() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("five.wav");
    ffmpeg(&["-f", "lavfi", "-i", "aevalsrc='0.2*sin(2*PI*330*t)|0.2*sin(2*PI*330*t)|clip(3*sin(2*PI*200*t),-1,1)|0|0|0':c=5.1:d=5:s=48000"], &src);
    let r = job("qc", &d.path().join("out"), json!({"file": src}));
    assert!(kinds(&r).contains(&"clipping".into()), "{r}");
}

#[test]
fn a_name_or_title_does_not_make_a_file_damaged() {
    let d = tempfile::tempdir().unwrap();
    let (named, titled) = (d.path().join("take [error] 2.mkv"), d.path().join("titled.mkv"));
    movie(&named, &["-c:v", "libx264"]);
    movie(&titled, &["-c:v", "libx264", "-metadata", "title=Speedrun [error] any%"]);
    let found: Vec<_> = [named, titled].iter().enumerate().map(|(i, f)| kinds(&job("qc", &d.path().join(i.to_string()), json!({"file": f})))).collect();
    assert!(found.iter().all(Vec::is_empty), "{found:?}");
}

#[test]
fn half_an_mp3_does_not_pass() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp3");
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=d=12:a=0.2:c=pink"], &src);
    let bytes = fs::read(&src).unwrap();
    fs::write(&src, &bytes[..bytes.len() / 2]).unwrap();
    let r = job("qc", &d.path().join("out"), json!({"file": src}));
    assert_eq!(r["passed"], false, "{r}");
}

#[test]
fn a_wrong_expect_audio_setting_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("mute.mkv");
    ffmpeg(&["-f", "lavfi", "-i", PICTURE, "-c:v", "libx264"], &src);
    let r = job("qc", &d.path().join("out"), json!({"file": src, "expect_audio": "true"}));
    assert!(r["error"].is_string() || r["passed"] == false, "{r}");
}

#[cfg(windows)]
#[test]
fn a_file_with_a_part_locked_is_in_use_not_damaged() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("clip.mkv");
    movie(&src, &["-pix_fmt", "yuv420p", "-preset", "ultrafast"]);
    let size = std::fs::metadata(&src).unwrap().len();
    for (i, at) in [0, size * 3 / 10, size - 9].into_iter().enumerate() {
        let _held = lock(&src, at);
        let r = job("qc", &d.path().join(i.to_string()), json!({"file": src}));
        assert_eq!(r["files"][0]["flags"], json!([{"type": "unreadable_media", "detail": "Another program is using clip.mkv. Close it there, then try again."}]), "byte {at}: {r}");
    }
}
