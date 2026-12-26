//! More problems the independent review reproduced, each with a clean control.
use media_captions::{fit, model::{losses, Format}, read, write, JOBS};
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, process::Command, time::Instant};

fn job(preset: &str, folder: &Path, config: Value) -> Result<Value, String> {
    media_core::run(JOBS, preset, folder, &config)
}

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

fn burn(folder: &Path, video: &Path, more: Value) -> Result<Value, String> {
    let mut config = json!({ "video": video, "language": "en", "threads": 2 });
    config.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    job("captions-burn", folder, config)
}

fn plain(dir: &Path, name: &str, picture: &str, codec: &[&str]) -> PathBuf {
    let out = dir.join(name);
    let mut args = vec!["-f", "lavfi", "-i", picture];
    args.extend(codec);
    ffmpeg(&args, &out);
    out
}
const X264: [&str; 6] = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"];

/// One frame's samples, in the pixel format asked for.
fn frame(file: &Value, n: usize, format: &str) -> Vec<u8> {
    Command::new("ffmpeg").args(["-v", "error", "-threads", "2", "-i", file.as_str().unwrap(), "-vf", &format!("select=eq(n\\,{n})"),
        "-frames:v", "1", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", format, "-"]).output().unwrap().stdout
}

fn flags(v: &Value) -> Vec<&str> {
    v["flags"].as_array().unwrap().iter().map(|f| f["problem"].as_str().unwrap()).collect()
}

fn list(file: &Path, entries: &str) -> String {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", entries, "-of", "csv=p=0"]).arg(file).output().unwrap();
    String::from_utf8(o.stdout).unwrap()
}

const ROLLING: &str = "WEBVTT\nKind: captions\nLanguage: en\n\n00:00:00.160 --> 00:00:02.389 align:start position:0%\n \nhello<00:00:00.480><c> everyone and welcome</c>\n\n00:00:02.389 --> 00:00:02.399 align:start position:0%\nhello everyone and welcome\n \n\n00:00:02.399 --> 00:00:04.500 align:start position:0%\nhello everyone and welcome\nback<00:00:02.700><c> to the channel</c>\n\n00:00:04.500 --> 00:00:04.510 align:start position:0%\nback to the channel\n \n\n00:00:04.510 --> 00:00:05.800 align:start position:0%\nback to the channel\ntoday\n\n";

#[test]
fn rolling_captions_show_each_line_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.en.vtt");
    std::fs::write(&file, ROLLING).unwrap();
    // Reading changes nothing.
    let read = job("captions-read", &dir.path().join("r"), json!({ "file": file })).unwrap();
    assert_eq!((&read["captions"], &read["report"]["bad"]), (&json!(5), &json!([])));
    let video = plain(dir.path(), "v.mp4", "color=0x303030:s=640x360:r=25:d=6", &X264);
    let out = burn(&dir.path().join("a"), &video, json!({ "file": file })).unwrap();
    assert_eq!(out["changes"]["unrolled"], 4);
    assert_eq!(flags(&out), ["rolling"]);
    let script = std::fs::read_to_string(dir.path().join("a/burn.ass")).unwrap();
    let words: Vec<&str> = script.lines().filter_map(|l| l.strip_prefix("Dialogue")).map(|l| l.rsplit(['}', ',']).next().unwrap()).collect();
    assert_eq!(words, ["hello everyone and welcome", "back to the channel", "today"]);
    // One row of text at every rollover, and no frame between the lines left empty.
    let tall = |n: usize| {
        let f = frame(&out["output"], n, "gray");
        let rows: Vec<usize> = f.chunks(640).enumerate().filter(|r| r.1.iter().any(|p| *p > 190)).map(|r| r.0).collect();
        rows.last().unwrap() - rows[0]
    };
    for n in [10, 59, 60, 61, 112, 113, 140] {
        assert!((8..26).contains(&tall(n)), "frame {n} is {} rows tall", tall(n));
    }
    // Control: a chorus and an ordinary repeat are the author's own.
    let song = json!([{ "start": 0, "end": 1, "text": "La la la" }, { "start": 1, "end": 2, "text": "La la la" }, { "start": 2, "end": 3, "text": "La la la\nhey" }]);
    let out = job("captions-fit", &dir.path().join("c"), json!({ "cues": song, "language": "en" })).unwrap();
    assert_eq!((&out["changes"]["unrolled"], &out["track"]["cues"][2]["text"]), (&json!(0), &json!("La la la\nhey")));
}

#[test]
fn captions_at_the_same_edge_stack_and_pinned_ones_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let video = plain(dir.path(), "v.mp4", "color=0x303030:s=640x360:r=25:d=2", &X264);
    let two = |place: Value| json!({ "cues": [{ "start": 0, "end": 2, "text": "First line", "place": place }, { "start": 0, "end": 2, "text": "Second one", "place": place }] });
    for (n, (anchor, x, y)) in [(1, 0., 100.), (2, 30., 100.), (3, 100., 100.), (7, 0., 0.)].into_iter().enumerate() {
        let out = burn(&dir.path().join(n.to_string()), &video, two(json!({ "anchor": anchor, "x": x, "y": y }))).unwrap();
        let f = frame(&out["output"], 20, "gray");
        let lit: Vec<usize> = f.iter().enumerate().filter(|p| *p.1 > 190).map(|p| p.0).collect();
        let (top, bottom) = (lit[0] / 640, lit.last().unwrap() / 640);
        assert!(bottom - top > 28, "{anchor}: both lines can be read, rows {top} to {bottom}");
        let (left, right) = lit.iter().fold((640, 0), |(a, b), p| (a.min(p % 640), b.max(p % 640)));
        match anchor {
            1 | 7 => assert!((30..45).contains(&left), "{left}"),
            2 => assert!(((left + right) as f64 / 2. - 192.).abs() < 6., "{left} {right}"),
            _ => assert!((595..610).contains(&right), "{right}"),
        }
        assert!(!flags(&out).contains(&"covered"));
    }
    let out = burn(&dir.path().join("pin"), &video, two(json!({ "anchor": 5, "x": 50., "y": 40. }))).unwrap();
    assert!(flags(&out).contains(&"covered"), "{}", out["flags"]);
}

#[test]
fn hdr_captions_are_as_bright_as_normal_white() {
    let dir = tempfile::tempdir().unwrap();
    let ten = |transfer: &str| -> Vec<String> {
        format!("-vf format=yuv420p10le,setparams=color_primaries=bt2020:color_trc={transfer}:colorspace=bt2020nc:range=tv -c:v libx264 -preset ultrafast -color_primaries bt2020 -color_trc {transfer} -colorspace bt2020nc").split(' ').map(str::to_string).collect()
    };
    let peak = |out: &Value| frame(&out["output"], 20, "yuv420p10le")[..640 * 360 * 2].chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
    // White at 203 nits is 58% of the PQ scale and 75% of the HLG scale.
    for (transfer, share) in [("smpte2084", 0.58), ("arib-std-b67", 0.75)] {
        let args = ten(transfer);
        let video = plain(dir.path(), &format!("{transfer}.mp4"), "color=0x202020:s=640x360:r=25:d=2", &args.iter().map(String::as_str).collect::<Vec<_>>());
        let out = burn(&dir.path().join(transfer), &video, json!({ "cues": [{ "start": 0, "end": 2, "text": "IIIII WHITE" }], "size_percent": 15, "quality": 5 })).unwrap();
        let mut lit = peak(&out);
        lit.sort_unstable();
        let white = lit[lit.len() - 600] as f64; // inside the letters, past any ringing
        let want = 64. + 876. * share;
        println!("{transfer}: caption white is stored as {white}, wanted {want:.0}, brightest {}", lit.last().unwrap());
        assert!((white - want).abs() < 12.);
        assert!(out["note"].as_str().unwrap().contains("HDR"));
        assert!(list(Path::new(out["output"].as_str().unwrap()), "stream=color_transfer").contains(transfer));
    }
    // Control: ordinary video still gets full white.
    let video = plain(dir.path(), "sdr.mp4", "color=0x202020:s=640x360:r=25:d=2", &X264);
    let out = burn(&dir.path().join("sdr"), &video, json!({ "cues": [{ "start": 0, "end": 2, "text": "IIIII WHITE" }], "size_percent": 15 })).unwrap();
    assert!(frame(&out["output"], 20, "yuv420p")[..640 * 360].iter().filter(|p| **p >= 232).count() > 600);
    assert!(out["note"].is_null());
}

fn ass(styles: &str, lines: &str) -> String {
    format!("[Script Info]\nScriptType: v4.00+\nLanguage: en\nPlayResX: 640\nPlayResY: 360\nWrapStyle: 2\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n{styles}\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{lines}")
}

#[test]
fn signs_keep_readable_edges_and_invisible_text_stays_invisible() {
    let dir = tempfile::tempdir().unwrap();
    let video = plain(dir.path(), "v.mp4", "color=0x606060:s=640x360:r=25:d=6", &X264);
    let rest = "0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1";
    let text = ass(
        &format!("Style: Default,Arial,30,&H00FFFFFF,&H0,&H00000000,&H0,{rest}\nStyle: Black,Arial,30,&H00000000,&H0,&H00FFFFFF,&H0,{rest}\nStyle: Ghost,Arial,30,&HFF00FFFF,&H0,&HFF000000,&HFF000000,{rest}\nStyle: Hollow,Arial,30,&HFF00FFFF,&H0,&H00FFFFFF,&H0,{rest}\n"),
        "Dialogue: 0,0:00:00.00,0:00:01.00,Black,,0,0,0,,BLACK SIGN\nDialogue: 0,0:00:01.00,0:00:02.00,Ghost,,0,0,0,,INVISIBLE STYLE\nDialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,{\\alpha&HFF&}INVISIBLE TAG\nDialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\alpha&HFF&\\t(0,300,\\alpha&H00&)}FADES IN\nDialogue: 0,0:00:04.00,0:00:05.00,Default,,0,0,0,,{\\alpha&HFF&}GONE {\\alpha&H00&}SEEN\nDialogue: 0,0:00:05.00,0:00:06.00,Hollow,,0,0,0,,HOLLOW\n",
    );
    let file = dir.path().join("many.ass");
    std::fs::write(&file, &text).unwrap();
    for (n, panel) in [false, true].into_iter().enumerate() {
        let out = burn(&dir.path().join(n.to_string()), &video, json!({ "file": file, "panel": panel })).unwrap();
        let count = |n: usize, light: bool| frame(&out["output"], n, "gray").iter().filter(|p| if light { **p > 200 } else { **p < 40 }).count();
        assert!(count(12, true) > 100 && count(12, false) > 100, "panel {panel}: a black sign needs both dark and light, {} {}", count(12, false), count(12, true));
        for quiet in [37, 62] {
            assert_eq!((count(quiet, true), count(quiet, false)), (0, 0), "panel {panel}, frame {quiet}");
        }
        for seen in [87, 112, 137] {
            assert!(count(seen, true) > 100, "panel {panel}, frame {seen}");
        }
        assert!(count(112, true) < count(87, true), "only the second word shows");
        assert!(out["flags"].to_string().contains("2 captions are fully see-through"), "{}", out["flags"]);
        assert!(out["ignored"].to_string().contains("Outline colors"));
    }
    // Nothing of this is lost when the file is written again, and other formats admit what they cannot hold.
    let (track, _) = read::parse(&text, None).unwrap();
    let again = write::text(&track, Format::Ass);
    let (back, _) = read::parse(&again, None).unwrap();
    assert_eq!(track, back, "{again}");
    assert!(again.contains("\\alpha&HFF&\\t(0,300"), "{again}");
    let (srt, _) = read::parse(&write::text(&track, Format::Srt), Some(Format::Srt)).unwrap();
    assert!(losses(&track, &srt).0.iter().any(|l| l.what.starts_with("Invisible text") && l.cues == 3));
    let tagged = "1\n00:00:01,000 --> 00:00:02,000\n{\\alpha&HFF&}a{\\alpha&H00&}b {\\alpha&H80&}c\n\n";
    let (srt, _) = read::parse(tagged, Some(Format::Srt)).unwrap();
    let (back, _) = read::parse(&write::text(&srt, Format::Srt), Some(Format::Srt)).unwrap();
    assert_eq!(srt, back);
}

#[test]
fn odd_sizes_burn_and_say_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    let cues = json!([{ "start": 0.4, "end": 1.6, "text": "Window recording" }]);
    for (size, want) in [("641x361", "640,360"), ("640x361", "640,360"), ("641x360", "640,360"), ("640x360", "640,360")] {
        let video = plain(dir.path(), &format!("{size}.webm"), &format!("color=0x4060a0:s={size}:r=25:d=2"), &["-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8"]);
        let out = burn(&dir.path().join(size), &video, json!({ "cues": cues })).unwrap();
        assert!(list(Path::new(out["output"].as_str().unwrap()), "stream=width,height").trim().starts_with(want), "{size}");
        assert_eq!(out["note"].is_null(), size == "640x360", "{size}");
        // The edge is still picture, not a black line.
        let (w, f) = (out["video"]["width"].as_u64().unwrap() as usize, frame(&out["output"], 2, "gray"));
        assert!(f.iter().rev().take(w).chain(f.iter().skip(w - 1).step_by(w)).all(|p| p.abs_diff(f[0]) < 6), "{size}");
    }
}

#[test]
fn a_gap_in_a_recording_gives_true_frame_numbers() {
    let dir = tempfile::tempdir().unwrap();
    // One second is missing at 14 s, far from the start, middle and end.
    let cut = ["-vf", "select='not(between(n,420,449))'", "-fps_mode", "passthrough", "-c:v", "libx264", "-preset", "ultrafast"];
    let video = plain(dir.path(), "gap.mkv", "color=0x202020:s=320x180:r=30:d=40", &cut);
    let out = burn(&dir.path().join("a"), &video, json!({ "cues": [{ "start": 30, "end": 32, "text": "After the gap" }] })).unwrap();
    assert_eq!((&out["video"]["frames"], &out["video"]["variable_rate"]), (&json!(1170), &json!(true)));
    let (first, last) = (out["frames"][0]["first"].as_u64().unwrap() as usize, out["frames"][0]["last"].as_u64().unwrap() as usize);
    assert_eq!((first, last), (870, 929));
    let bright = |n: usize| frame(&out["output"], n, "gray").iter().any(|p| *p > 190);
    assert!(!bright(first - 1) && bright(first) && bright(last) && !bright(last + 1));
    assert!(flags(&out).is_empty(), "{}", out["flags"]);
}

#[test]
fn short_copies_are_told_from_whole_ones() {
    let dir = tempfile::tempdir().unwrap();
    let cues = json!([{ "start": 0.5, "end": 1, "text": "Start" }, { "start": 5, "end": 5.8, "text": "The end" }]);
    let codec = ["-c:v", "libx264", "-preset", "ultrafast", "-bf", "2", "-g", "50", "-movflags", "+faststart"];
    for name in ["v.mp4", "v.mkv"] {
        let whole = plain(dir.path(), name, "testsrc2=s=320x180:r=25:d=6,eq=brightness=-0.35:contrast=0.4", &codec);
        let bytes = std::fs::read(&whole).unwrap();
        let half = dir.path().join(format!("half-{name}"));
        std::fs::write(&half, &bytes[..bytes.len() / 2]).unwrap();
        // Trimmed without encoding again. The MP4's header counts pictures that are never
        // shown; the MKV simply starts at the key frame before, so it is whole again.
        let trimmed = dir.path().join(format!("trimmed-{name}"));
        ffmpeg(&["-ss", "1.3", "-i", whole.to_str().unwrap(), "-c", "copy"], &trimmed);
        // A still desktop: the last picture stays up for five seconds.
        let held = dir.path().join(format!("held-{name}"));
        ffmpeg(&["-f", "lavfi", "-i", "color=0x303030:s=320x180:r=25:d=6", "-c:v", "libx264", "-bf", "0", "-bsf:v", "setts=duration=if(eq(N\\,149)\\,5/TB\\,DURATION)"], &held);
        for (kind, video, complete) in [("whole", &whole, true), ("held", &held, true), ("trimmed", &trimmed, true), ("half", &half, false)] {
            for preset in ["captions-burn", "captions-attach"] {
                let folder = dir.path().join(format!("{kind}-{name}-{preset}"));
                let out = job(preset, &folder, json!({ "video": video, "cues": cues, "language": "en" })).unwrap();
                assert_eq!(!flags(&out).contains(&"incomplete"), complete, "{kind} {name} {preset}: {}", out["flags"]);
                if preset == "captions-burn" {
                    let held = list(Path::new(out["output"].as_str().unwrap()), "packet=pts").lines().count();
                    assert_eq!(out["video"]["frames"], held, "{kind} {name}");
                    assert_eq!(out["frames"].as_array().unwrap().len() == 2, complete && (kind != "trimmed" || name == "v.mkv"), "{kind} {name} {}", out["frames"]);
                } else {
                    assert_eq!(out["verified"], complete);
                }
            }
        }
    }
}

#[test]
fn an_interrupted_job_can_be_run_again_in_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let video = plain(dir.path(), "v.mp4", "color=0x303030:s=320x180:r=25:d=2", &X264);
    let folder = dir.path().join("job");
    // What a stopped job leaves behind, perhaps still being written.
    std::fs::create_dir_all(folder.join("unfinished-1")).unwrap();
    std::fs::write(folder.join("unfinished-1/video"), "half a video").unwrap();
    std::fs::write(folder.join("captions.en.srt"), "1\r\n00:00:00,500 --> 00:00:01,000\r\nHi\r\n\r\n").unwrap();
    let cues = json!([{ "start": 0.5, "end": 1, "text": "Hi" }]);
    burn(&folder, &video, json!({ "cues": cues })).unwrap();
    assert_eq!(std::fs::read(folder.join("unfinished-1/video")).unwrap(), b"half a video");
    std::fs::remove_file(folder.join("receipt.json")).unwrap();
    let names = || {
        let mut n: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n
    };
    assert_eq!(names(), ["burn.ass", "burned.mp4", "captions.en.srt", "unfinished-1"]);
    job("captions-attach", &folder, json!({ "video": video, "cues": cues, "language": "en" })).unwrap();
    std::fs::remove_file(folder.join("receipt.json")).unwrap();
    // A finished video is never replaced, and other words never go over an existing sidecar.
    for (preset, text) in [("captions-burn", "Hi"), ("captions-attach", "Hi"), ("captions-write", "Bye")] {
        let before = std::fs::read(folder.join("burned.mp4")).unwrap();
        let e = job(preset, &folder, json!({ "video": video, "language": "en", "format": "srt", "cues": [{ "start": 0.5, "end": 1, "text": text }] })).unwrap_err();
        assert!(e.contains("already holds"), "{e}");
        assert_eq!(before, std::fs::read(folder.join("burned.mp4")).unwrap());
    }
}

#[test]
fn fonts_are_only_called_replaced_when_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let video = plain(dir.path(), "v.mp4", "color=0x303030:s=320x180:r=25:d=1", &X264);
    let cues = json!([{ "start": 0, "end": 1, "runs": [{ "text": "Bold only 日本", "bold": true }] }]);
    for (n, (font, there)) in [("Arial", true), ("arial", true), ("ArialMT", true), ("Verdana", true), ("Yu Gothic UI", true), ("Arial Nope", false), ("Nonexistent Brand Sans", false)].into_iter().enumerate() {
        let out = burn(&dir.path().join(n.to_string()), &video, json!({ "cues": cues, "font": font })).unwrap();
        assert_eq!(!flags(&out).contains(&"font"), there, "{font}: {}", out["flags"]);
        assert_eq!(out["font"] == font, there, "{font}: {}", out["font"]);
    }
}

#[test]
fn file_names_give_the_right_language() {
    let dir = tempfile::tempdir().unwrap();
    for (name, language) in [
        ("Film.en.hi.srt", Some("en")), ("Film.en.cc.srt", Some("en")), ("Film.en.SDH.srt", Some("en")), ("Film.pt-BR.forced.srt", Some("pt-BR")),
        ("Film.hi.srt", Some("hi")), ("Film.hi.sdh.srt", Some("hi")), ("This.Is.It.hi.srt", Some("hi")), ("Film.cc.srt", None), ("Film.srt", None), ("hi.srt", None), ("Film.fr.srt", Some("fr")),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, "1\n00:00:01,000 --> 00:00:02,000\nHello there\n").unwrap();
        let (track, _) = read::file(&file, None).unwrap();
        assert_eq!(track.language.as_deref(), language, "{name}");
    }
    // A wrong guess still shows, because the words are in another script.
    let out = job("captions-write", &dir.path().join("w"), json!({ "file": dir.path().join("Film.hi.srt") })).unwrap();
    assert!(flags(&out).contains(&"language"));
}

#[test]
fn existing_tracks_survive_a_new_container_or_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let plain = plain(dir.path(), "v.mp4", "color=0x303030:s=320x180:r=25:d=3", &X264);
    let side = dir.path().join("s.srt");
    std::fs::write(&side, "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n").unwrap();
    let (p, s) = (plain.to_str().unwrap(), side.to_str().unwrap());
    for (from, codec, to, kind) in [("a.mp4", "mov_text", "mkv", "subrip"), ("a.mkv", "ass", "mp4", "mov_text")] {
        let source = dir.path().join(from);
        ffmpeg(&["-i", p, "-i", s, "-map", "0", "-map", "1", "-c", "copy", "-c:s", codec, "-metadata:s:s:0", "language=fra"], &source);
        let out = job("captions-attach", &dir.path().join(format!("{from}-{to}")), json!({ "video": source, "container": to, "language": "en", "cues": [{ "start": 1, "end": 2, "text": "Hello" }] })).unwrap();
        assert_eq!((&out["verified"], &out["track"]), (&json!(true), &json!(1)), "{out}");
        let held = list(Path::new(out["output"].as_str().unwrap()), "stream=codec_type,codec_name:stream_tags=language");
        assert_eq!(held.lines().filter(|l| l.contains("subtitle")).count(), 2, "{held}");
        assert!(held.contains(kind) && held.contains("fra"), "{held}");
        assert!(out["losses"].to_string().contains("were converted"));
        let read = job("captions-read", &dir.path().join(format!("{from}-r")), json!({ "file": out["output"], "track_index": 0 })).unwrap();
        assert_eq!(read["track"]["cues"][0]["text"], "Bonjour");
    }
    // A disc's picture-based track: one empty screen, cleared a second later.
    let mut disc = Vec::new();
    for (at, n) in [(90_000u32, 0u8), (180_000, 1)] {
        for (kind, body) in [(0x16u8, vec![1, 64, 0, 180, 0x10, 0, n, 0x80, 0, 0, 0]), (0x80, vec![])] {
            disc.extend(b"PG");
            disc.extend(at.to_be_bytes());
            disc.extend([0; 4]);
            disc.push(kind);
            disc.extend((body.len() as u16).to_be_bytes());
            disc.extend(body);
        }
    }
    let sup = dir.path().join("p.sup");
    std::fs::write(&sup, disc).unwrap();
    let source = dir.path().join("disc.mkv");
    ffmpeg(&["-i", p, "-i", sup.to_str().unwrap(), "-map", "0", "-map", "1", "-c", "copy"], &source);
    for (to, kept) in [("mkv", 1), ("mp4", 0)] {
        let out = job("captions-attach", &dir.path().join(format!("disc-{to}")), json!({ "video": source, "container": to, "language": "en", "cues": [{ "start": 1, "end": 2, "text": "Hello" }] })).unwrap();
        assert_eq!((&out["verified"], &out["track"]), (&json!(true), &json!(kept)), "{out}");
        assert_eq!(out["losses"].to_string().contains("were left out"), kept == 0, "{}", out["losses"]);
    }
    let e = job("captions-attach", &dir.path().join("e"), json!({ "video": plain, "format": "ass", "cues": [{ "start": 1, "end": 2, "text": "Hello" }] })).unwrap_err();
    assert!(e.contains("plain text"), "{e}");
}

#[test]
fn untimed_words_take_time_in_step_with_their_number() {
    let rules = fit::Rules::parse(&json!({}), 42., 2.).unwrap();
    let lap = |count: usize| {
        let words = json!((0..count).map(|n| json!({ "text": format!("word{n}") })).collect::<Vec<_>>());
        (0..3).map(|_| {
            let t = Instant::now();
            let cues = fit::from_words(&words, &rules, Some("en"), &mut Vec::new()).unwrap();
            assert!(!cues.is_empty());
            t.elapsed().as_secs_f64()
        }).fold(f64::MAX, f64::min)
    };
    let (small, large) = (lap(5_000), lap(40_000));
    println!("words with no times: 5,000 in {:.1} ms, 40,000 in {:.1} ms", small * 1000., large * 1000.);
    assert!(large < small * 8. * 4.);
}

#[test]
fn a_line_that_goes_away_and_comes_back_is_not_rolling() {
    let dir = tempfile::tempdir().unwrap();
    // One frame of the same words after a two-frame gap, at 60 frames a second.
    let cues = json!([{ "start": 0, "end": 0.167, "text": "Flash" }, { "start": 0.2, "end": 0.217, "text": "Flash" }]);
    let out = job("captions-fit", &dir.path().join("a"), json!({ "cues": cues, "language": "en", "retime": false })).unwrap();
    assert_eq!((&out["changes"]["unrolled"], &out["changes"]["captions_out"]), (&json!(0), &json!(2)));
}

#[test]
#[ignore = "known limit: letters and outline made invisible by two separate tags are still drawn"]
fn text_hidden_by_separate_tags_is_not_drawn() {
    let (track, _) = read::parse(&ass("", "Dialogue: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,{\\1a&HFF&\\3a&HFF&\\4a&HFF&}INVISIBLE\n"), None).unwrap();
    assert!(!track.cues[0].visible());
}
