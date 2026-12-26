//! Problems an independent review reproduced. Each test fails until its problem is fixed.
use media_captions::{model::Format, read, JOBS};
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, process::Command};

fn job(preset: &str, folder: &Path, config: Value) -> Result<Value, String> {
    media_core::run(JOBS, preset, folder, &config)
}

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-threads", "2"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

fn video(dir: &Path, size: &str) -> PathBuf {
    let out = dir.join("v.mp4");
    ffmpeg(&["-f", "lavfi", "-i", &format!("color=0x303030:s={size}:r=25:d=6"), "-f", "lavfi", "-i", "sine=r=48000:d=6",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", "-movflags", "+faststart"], &out);
    out
}

/// Everything a result says to the person who ran it.
fn says(result: &Value) -> String {
    ["flags", "ignored", "losses", "note", "notes"].iter().map(|k| result[*k].to_string()).collect::<String>().to_lowercase()
}

fn burn(folder: &Path, video: &Path, more: Value) -> Result<Value, String> {
    let mut config = json!({ "video": video, "language": "en", "threads": 2 });
    config.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    job("captions-burn", folder, config)
}

fn hello() -> Value {
    json!([{ "start": 1, "end": 2, "text": "Hello there" }])
}

#[test]
fn a_caption_file_in_the_job_folder_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let video = video(dir.path(), "320x180");
    let folder = dir.path().join("job");
    std::fs::create_dir(&folder).unwrap();
    let own = folder.join("burn.ass");
    let text = "[Script Info]\nScriptType: v4.00+\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\fad(200,200)}My own work\n";
    std::fs::write(&own, text).unwrap();
    let _ = burn(&folder, &video, json!({ "file": own }));
    assert_eq!(std::fs::read_to_string(&own).unwrap(), text, "the person's caption file was replaced");
}

#[test]
fn the_first_youtube_caption_keeps_its_words() {
    // YouTube puts a line holding one space above the first line of speech. Only an empty line ends a cue.
    let text = "WEBVTT\nKind: captions\nLanguage: en\n\n00:00:00.160 --> 00:00:02.389 align:start position:0%\n \nhello<00:00:00.480><c> everyone</c>\n\n00:00:02.389 --> 00:00:02.399 align:start position:0%\nhello everyone\n \n\n";
    let (track, report) = read::parse(text, Some(Format::Vtt)).unwrap();
    assert!(report.bad.is_empty(), "{:?}", report.bad);
    assert_eq!(track.cues.len(), 2);
    assert_eq!(track.cues[0].text().trim(), "hello everyone");
}

#[test]
fn a_caption_that_is_a_list_of_times_is_still_words() {
    let text = "1\n00:00:01,000 --> 00:00:02,000\n10:15, 11:30, 12:45\n\n";
    let (track, _) = read::parse(text, Some(Format::Srt)).expect("the caption was lost");
    assert_eq!(track.cues[0].text(), "10:15, 11:30, 12:45");
}

#[test]
fn old_ssa_colors_are_plain_numbers() {
    let text = "[Script Info]\nScriptType: v4.00\n\n[V4 Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, Alignment\nStyle: Default,Arial,28,65535,2\n\n[Events]\nFormat: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: Marked=0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Yellow\n";
    let (track, _) = read::parse(text, Some(Format::Ass)).unwrap();
    assert_eq!(track.cues[0].runs[0].style.color.as_deref(), Some("#ffff00"));
}

#[test]
fn a_title_is_not_split_from_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let out = job("captions-fit", dir.path(), json!({ "language": "en", "max_chars": 24, "max_lines": 3,
        "cues": [{ "start": 0, "end": 5, "text": "I'm going to meet Dr. Smith at 7:30 tonight" }] })).unwrap();
    let text = out["track"]["cues"].to_string();
    assert!(!text.contains("Dr.\\nSmith"), "{text}");
}

#[test]
fn a_replaced_font_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let video = video(dir.path(), "320x180");
    let out = burn(&dir.path().join("a"), &video, json!({ "cues": hello(), "font": "Nonexistent Brand Sans" })).unwrap();
    assert!(says(&out).contains("font"), "{out}");
}

#[test]
fn dropped_caption_and_video_tracks_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let plain = video(dir.path(), "320x180");
    let side = dir.path().join("s.srt");
    std::fs::write(&side, "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n").unwrap();
    let many = dir.path().join("many.mp4");
    let (p, s) = (plain.to_str().unwrap(), side.to_str().unwrap());
    ffmpeg(&["-i", p, "-i", s, "-i", p, "-map", "0", "-map", "1", "-map", "2:v", "-c", "copy", "-c:s", "mov_text"], &many);
    let out = burn(&dir.path().join("a"), &many, json!({ "cues": hello() })).unwrap();
    assert!(says(&out).contains("track"), "a caption track and a second picture were dropped in silence: {out}");
}

#[test]
fn a_half_copied_video_is_not_called_finished() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(video(dir.path(), "320x180")).unwrap();
    let cut = dir.path().join("cut.mp4");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let cues = json!([{ "start": 0.5, "end": 1, "text": "Start" }, { "start": 5, "end": 5.8, "text": "The end" }]);
    if let Ok(out) = burn(&dir.path().join("a"), &cut, json!({ "cues": cues })) {
        let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-count_packets", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])
            .arg(out["output"].as_str().unwrap()).output().unwrap();
        let real: i64 = String::from_utf8(o.stdout).unwrap().trim().trim_end_matches(',').parse().unwrap();
        assert!(out["video"]["frames"] == real || !out["flags"].as_array().unwrap().is_empty(), "says {} frames, holds {real}, no warning", out["video"]["frames"]);
    }
}

#[test]
fn attaching_keeps_or_reports_embedded_fonts() {
    let dir = tempfile::tempdir().unwrap();
    let plain = video(dir.path(), "320x180");
    let font = dir.path().join("brand.ttf");
    std::fs::write(&font, [0u8; 64]).unwrap();
    let mkv = dir.path().join("fonts.mkv");
    ffmpeg(&["-i", plain.to_str().unwrap(), "-c", "copy", "-attach", font.to_str().unwrap(), "-metadata:s:t", "mimetype=application/x-truetype-font"], &mkv);
    let out = job("captions-attach", &dir.path().join("a"), json!({ "video": mkv, "cues": hello(), "language": "en" })).unwrap();
    let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"]).arg(out["output"].as_str().unwrap()).output().unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("attachment") || says(&out).contains("font"), "{out}");
}

#[test]
fn captions_can_be_added_when_the_container_changes() {
    let dir = tempfile::tempdir().unwrap();
    let plain = video(dir.path(), "320x180");
    let side = dir.path().join("s.srt");
    std::fs::write(&side, "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n").unwrap();
    let (p, s) = (plain.to_str().unwrap(), side.to_str().unwrap());
    for (from, codec, to) in [("a.mp4", "mov_text", "mkv"), ("a.mkv", "srt", "mp4")] {
        let source = dir.path().join(from);
        ffmpeg(&["-i", p, "-i", s, "-map", "0", "-map", "1", "-c", "copy", "-c:s", codec], &source);
        let out = job("captions-attach", &dir.path().join(to), json!({ "video": source, "cues": hello(), "container": to }));
        assert!(!matches!(&out, Err(e) if e.starts_with("FFmpeg failed")), "{from} to {to}: {out:?}");
    }
}

#[test]
fn extreme_safe_areas_are_answered_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let video = video(dir.path(), "360x840");
    let config = json!({ "safe_area": { "left": 40, "right": 40 }, "size_percent": 20, "panel": true,
        "cues": [{ "start": 1, "end": 2, "text": "Hi", "place": { "anchor": 5, "x": 50, "y": 50 } }] });
    let folder = dir.path().join("a");
    assert!(std::panic::catch_unwind(|| burn(&folder, &video, config)).is_ok(), "the job crashed");
}

#[test]
fn a_title_keeps_its_size_over_wide_captions() {
    let dir = tempfile::tempdir().unwrap();
    let video = video(dir.path(), "640x360");
    let mut cues = vec![json!({ "start": 0, "end": 5.9, "text": "MY SHOW", "place": { "anchor": 8 } })];
    cues.extend((0..11).map(|i| json!({ "start": 0.1 + i as f64 * 0.5, "end": 0.5 + i as f64 * 0.5, "text": "W".repeat(42) })));
    let folder = dir.path().join("a");
    burn(&folder, &video, json!({ "cues": cues })).unwrap();
    let text = std::fs::read_to_string(folder.join("burn.ass")).unwrap();
    let line = text.lines().find(|l| l.ends_with("MY SHOW")).unwrap();
    let size = line.split("\\fs").nth(1).map_or(19., |s| s.split(['}', '\\']).next().unwrap().parse::<f64>().unwrap());
    assert!(size > 9., "the title shrank from 19 to {size} pixels, though it fits: {line}");
}

#[test]
fn settings_of_the_wrong_type_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let video = video(dir.path(), "320x180");
    let mut quiet = Vec::new();
    for (n, (preset, key, value)) in [("captions-attach", "container", json!(5)), ("captions-attach", "format", json!(5)), ("captions-burn", "safe_area", json!(10))].into_iter().enumerate() {
        let mut config = json!({ "video": video, "cues": hello(), "language": "en" });
        config[key] = value;
        if job(preset, &dir.path().join(n.to_string()), config).is_ok() {
            quiet.push(key);
        }
    }
    assert!(quiet.is_empty(), "ignored without a word: {quiet:?}");
}
