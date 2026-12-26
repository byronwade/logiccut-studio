//! Caption tracks inside video files. Picture and sound are copied, never re-encoded.
use crate::{ff, fit::{self, Flag, Rules}, format, load, media_file, model::{losses, string, Format}, read, unused, video, write, Result, Work};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Copy one caption track out of a video, as the closest sidecar format.
pub fn extract(source: &Path, index: usize, output: &Path, name: &str) -> Result<(PathBuf, Option<String>, &'static str)> {
    let v = video::streams(source)?;
    let list: Vec<&Value> = v["streams"].as_array().into_iter().flatten().filter(|s| s["codec_type"] == "subtitle").collect();
    let stream = list.get(index).ok_or(if list.is_empty() { "This file has no caption track" } else { "This file has no such caption track" })?;
    let (kind, codec, note) = match stream["codec_name"].as_str().unwrap_or("") {
        "subrip" => ("srt", "copy", "Copied exactly"),
        "webvtt" => ("vtt", "copy", "Copied exactly"),
        "ass" | "ssa" => ("ass", "copy", "Copied exactly"),
        "mov_text" => ("srt", "srt", "Converted from an MP4 text track, which keeps words, timing and simple styling"),
        _ => return Err("This caption track is made of pictures, not text, so it cannot be read".into()),
    };
    let path = (1..).map(|n| output.join(if n == 1 { format!("{name}.{kind}") } else { format!("{name}-{n}.{kind}") })).find(|p| !p.exists()).unwrap();
    ff::ffmpeg(|c| {
        ff::input(c, source);
        c.args(["-map", &format!("0:s:{index}"), "-c:s", codec]).arg(&path);
    })?;
    let language = stream["tags"]["language"].as_str().filter(|l| *l != "und").map(str::to_string);
    Ok((path, language, note))
}

/// Containers use three-letter codes for common languages.
fn three(language: &str) -> &str {
    const CODES: &[(&str, &str)] = &[
        ("en", "eng"), ("es", "spa"), ("fr", "fra"), ("de", "deu"), ("it", "ita"), ("pt", "por"), ("nl", "nld"),
        ("sv", "swe"), ("no", "nor"), ("da", "dan"), ("fi", "fin"), ("pl", "pol"), ("cs", "ces"), ("tr", "tur"),
        ("ru", "rus"), ("uk", "ukr"), ("el", "ell"), ("he", "heb"), ("ar", "ara"), ("fa", "fas"), ("hi", "hin"),
        ("th", "tha"), ("vi", "vie"), ("id", "ind"), ("ja", "jpn"), ("zh", "zho"), ("ko", "kor"),
    ];
    let main = language.split('-').next().unwrap_or("");
    CODES.iter().find(|c| c.0 == main).map_or(if main.len() == 3 { main } else { "und" }, |c| c.1)
}

/// ISO codes read back from a container, in the short form the rest of the app uses.
pub fn two(language: &str) -> String {
    const SHORT: &[(&str, &str)] = &[("fre", "fr"), ("ger", "de"), ("dut", "nl"), ("cze", "cs"), ("gre", "el"), ("per", "fa"), ("chi", "zh")];
    let known = ["en", "es", "fr", "de", "it", "pt", "nl", "sv", "no", "da", "fi", "pl", "cs", "tr", "ru", "uk", "el", "he", "ar", "fa", "hi", "th", "vi", "id", "ja", "zh", "ko"];
    SHORT.iter().find(|s| s.0 == language).map(|s| s.1).or_else(|| known.into_iter().find(|k| three(k) == language)).unwrap_or(language).into()
}

/// How a caption track already in the video is stored in the new file, or None when it cannot be.
fn keep(codec: &str, mp4: bool) -> Option<&'static str> {
    match (codec, mp4) {
        ("mov_text", true) => Some("copy"),
        ("subrip" | "ass" | "ssa" | "webvtt" | "text", true) => Some("mov_text"),
        ("mov_text" | "text", false) => Some("srt"),
        ("subrip" | "ass" | "ssa" | "webvtt" | "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle", false) => Some("copy"),
        _ => None,
    }
}

pub fn run(output: &Path, config: &Value) -> Result<Value> {
    let source = media_file(&config["video"])?;
    let info = video::probe(&source)?;
    let held = &info.streams;
    let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mp4 = match string(config, "container")?.as_deref() {
        None => matches!(extension.as_str(), "mp4" | "m4v" | "mov"),
        Some("mp4") => true,
        Some("mkv") => false,
        Some(_) => return Err("container must be mp4 or mkv".into()),
    };
    let format = format(config, Format::Srt)?;
    if mp4 && format != Format::Srt {
        return Err("An MP4 can only hold plain text captions. Set format to srt, or container to mkv.".into());
    }
    let result = output.join(if mp4 { "captioned.mp4" } else { "captioned.mkv" });
    unused(&result)?;
    let rules = Rules::parse(config, 42., 2.)?;
    let mut flags = Vec::new();
    let (track, report) = load(config, &rules, output, &mut flags)?;
    let languages = fit::languages(&track, &mut flags);
    let written = write::save(&track, format, output)?;

    let own: Vec<_> = video::of(held, "subtitle").map(|s| keep(video::codec(s), mp4)).collect();
    let n = own.iter().flatten().count();
    let work = Work::new(output)?;
    let (name, part) = ("video", work.0.join("video"));
    ff::ffmpeg(|c| {
        ff::input(c, &source);
        ff::input(c, &written.path);
        c.args(["-map", "0:v?", "-map", "0:a?"]);
        own.iter().enumerate().filter(|k| k.1.is_some()).for_each(|(i, _)| { c.args(["-map", &format!("0:s:{i}")]); });
        c.args(["-map", "1:0"]);
        if !mp4 {
            c.args(["-map", "0:t?"]); // fonts that styled captions rely on
        }
        c.args(["-c", "copy"]);
        own.iter().flatten().enumerate().for_each(|(i, codec)| { c.args([&format!("-c:s:{i}"), *codec]); });
        if mp4 {
            c.args([&format!("-c:s:{n}"), "mov_text", "-movflags", "+faststart"]);
        }
        let language = track.language.as_deref().map_or("und", three);
        c.args([&format!("-metadata:s:s:{n}"), &format!("language={language}")]);
        c.args(["-f", if mp4 { "mp4" } else { "matroska" }]).arg(&part);
    }).map_err(|e| if mp4 { format!("This video could not be stored as an MP4. Try again with container set to mkv. {e}") } else { e })?;
    // Read the finished file, not the sidecar that went in.
    let (path, language, _) = extract(&part, n, &work.0, "check")?;
    let (mut back, _) = read::file(&path, None)?;
    back.language = language.as_deref().map(two);
    let same = back.cues.len() == track.cues.len();
    let (losses, shift) = losses(&track, &back);
    let words = track.cues.iter().zip(&back.cues).filter(|(a, b)| a.text().trim() != b.text().trim()).count();
    let mut losses = json!(losses);
    let mut lost = |what: &str, key: &str, count: usize| {
        if count > 0 {
            losses.as_array_mut().unwrap().push(json!({ "what": what, key: count }));
        }
    };
    let on_time = shift <= if format == Format::Ass { 9 } else { 1 };
    if !on_time {
        let late = track.cues.iter().zip(&back.cues).filter(|(a, b)| (a.start - b.start).abs().max((a.end - b.end).abs()) > 1).count();
        lost("Timing changed. MP4 cannot show two captions at once, so overlapping ones are cut short.", "cues", late);
    }
    lost("Caption tracks already in the video that the new file cannot hold were left out", "tracks", own.iter().filter(|k| k.is_none()).count());
    lost("Caption tracks already in the video were converted, which can change fonts, colors and overlapping times", "tracks", own.iter().flatten().filter(|k| **k != "copy").count());
    lost("Fonts and other files stored in the video were left out, because an MP4 cannot hold them", "files", if mp4 { video::of(held, "attachment").count() } else { 0 });
    lost("Timecode and other data tracks were left out", "tracks", video::data(held));
    let short = info.cut(video::count(&part)?);
    if let Some(detail) = &short {
        flags.push(Flag { cue: 0, start: 0., problem: "incomplete", detail: detail.clone() });
    }
    work.finish(name, &result)?;
    Ok(json!({
        "preset": "captions-attach", "source": source, "output": result, "sidecar": written.path, "track": n,
        "language": language.as_deref().map(two), "scripts": languages["scripts"], "captions": back.cues.len(),
        "verified": same && words == 0 && on_time && short.is_none(), "changed_text": words, "max_shift_ms": shift, "losses": losses, "flags": flags, "report": report,
    }))
}
