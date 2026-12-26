//! Reading, writing and converting, checked against FFmpeg's own caption readers.
use media_captions::{model::*, read, write, JOBS};
use serde_json::{json, Value};
use std::{path::Path, process::Command};

fn job(preset: &str, folder: &Path, config: Value) -> Result<Value, String> {
    media_core::run(JOBS, preset, folder, &config)
}

/// (start ms, length ms, text) for each cue, as FFmpeg reads the file.
fn ffmpeg_reads(file: &Path) -> Vec<(i64, i64, String)> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_packets", "-show_data", "-of", "json"]).arg(file).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let ms = |v: &Value| (v.as_str().unwrap().parse::<f64>().unwrap() * 1000.).round() as i64;
    v["packets"].as_array().unwrap().iter().map(|p| {
        // The data is a hex dump: offset, up to 40 columns of hex, then letters.
        let bytes: Vec<u8> = p["data"].as_str().unwrap().lines().filter(|l| l.len() > 10).flat_map(|l| {
            let hex: String = l[10..].chars().take(40).filter(|c| c.is_ascii_hexdigit()).collect();
            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect::<Vec<_>>()
        }).collect();
        (ms(&p["pts_time"]), ms(&p["duration_time"]), String::from_utf8_lossy(&bytes).replace('\r', "").trim().to_string())
    }).collect()
}

const VTT: &str = "WEBVTT - Interview\nKind: captions\nLanguage: en\n\nSTYLE\n::cue(.loud) { color: red }\n\nREGION\nid:fred\nwidth:40%\n\nNOTE checked by hand\n\nintro\n00:00:01.000 --> 00:00:02.500 line:0 align:start vendor:keep\n<v Mary Ann>Hello &amp; <b>welcome</b> &lt;all&gt;</v>\n\n00:00:03.000 --> 00:00:05.000 line:20%,start position:10%,line-left size:35%\n<c.yellow.loud>Yellow</c> and <lang fr>déjà vu</lang>\n<c.colorFF8800>orange</c>\n\nNOTE\ntwo lines\nof note\n\nkaraoke\n01:00:06.000 --> 01:00:08.000 region:fred\nOne <00:00:07.000>two <ruby>漢<rt>kan</rt></ruby>\n";

const ASS: &str = "[Script Info]\nTitle: Demo\nScriptType: v4.00+\nLanguage: de\nPlayResX: 1280\nPlayResY: 720\nWrapStyle: 0\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,40,&H00FFFFFF,&H0,&H0,&H0,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\nStyle: Sign,Verdana,30,&H0000FFFF,&H0,&H0,&H0,0,-1,0,0,100,100,0,0,1,2,0,8,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nComment: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,keep me\nDialogue: 0,0:00:01.00,0:00:02.50,Default,Jörg,0,0,0,,Hallo, {\\i1}Welt{\\i0}\\Nzwei\nDialogue: 3,0:00:03.00,0:00:04.00,Sign,,20,0,0,Banner;5,{\\pos(640,180)\\fad(200,200)\\bord4}AUS{\\r}GANG \\{x\\}\nDialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,{\\p1}m 0 0 l 9 9{\\p0}\n";

const SRT: &str = "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hi</i> <font color=\"#ff8800\" face=\"Arial\">there</font>\r\n2 < 3 and I <3 you <music>\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000  X1:10 X2:20 Y1:30 Y2:40\r\n{\\an8}Top <b><u>both</u></b> {\\fad(100,100)}fade\r\n\r\n3\r\n00:00:05,000 --> 00:00:06,000\r\n1984\r\n\r\n";

#[test]
fn same_format_round_trips_lose_nothing() {
    for (name, text, cues) in [("vtt", VTT, 3), ("ass", ASS, 3), ("srt", SRT, 3)] {
        let format = Format::from_name(name).unwrap();
        let (track, report) = read::parse(text, Some(format)).unwrap();
        assert_eq!(track.cues.len(), cues, "{name}");
        assert!(report.bad.is_empty(), "{name}: {:?}", report.bad);
        let again = write::text(&track, format);
        let (back, _) = read::parse(&again, Some(format)).unwrap();
        assert_eq!(track, back, "{name}\n{again}");
        // Through the app's JSON as well, which is how edits come back.
        assert_eq!(track, Track::from_json(&track.json()).unwrap(), "{name}");
        assert_eq!(write::text(&back, format), again, "{name} is stable");
    }
}

#[test]
fn the_model_holds_what_the_files_say() {
    let (t, _) = read::parse(VTT, None).unwrap();
    assert_eq!(t.language.as_deref(), Some("en"));
    assert_eq!(t.cues[0].text(), "Hello & welcome <all>");
    assert_eq!(t.cues[0].runs[0].style.speaker.as_deref(), Some("Mary Ann"));
    assert!(t.cues[0].runs[1].style.bold);
    assert_eq!(t.cues[0].place.anchor, 7);
    assert_eq!((t.cues[1].place.x, t.cues[1].place.y), (Some(10.), Some(20.)));
    assert_eq!(t.cues[1].runs[0].style.color.as_deref(), Some("#ffff00"));
    assert_eq!(t.cues[1].runs[0].style.classes, ["loud"]);
    assert_eq!(t.cues[2].start, 3_606_000);
    assert_eq!(t.blocks.len(), 4);

    let (t, _) = read::parse(ASS, None).unwrap();
    assert_eq!(t.cues[0].text(), "Hallo, Welt\nzwei");
    assert_eq!(t.cues[0].runs[0].style.speaker.as_deref(), Some("Jörg"));
    assert_eq!(t.cues[1].text(), "AUSGANG {x}");
    assert_eq!((t.cues[1].place.anchor, t.cues[1].place.x, t.cues[1].place.y), (8, Some(50.), Some(25.)));
    assert!(t.cues[1].runs.iter().any(|r| r.style.italic));
    assert_eq!(t.cues[2].text(), "", "a drawing is not words");

    let (t, _) = read::parse(SRT, None).unwrap();
    assert_eq!(t.cues[0].text(), "Hi there\n2 < 3 and I <3 you <music>");
    assert_eq!(t.cues[1].text(), "Top both fade");
    assert_eq!(t.cues[2].text(), "1984");
}

#[test]
fn conversions_keep_words_and_times_and_name_every_loss() {
    let has = |l: &[Loss], w: &str| l.iter().any(|l| l.what.contains(w));
    for (name, text) in [("vtt", VTT), ("srt", SRT), ("ass", ASS)] {
        let (track, _) = read::parse(text, Format::from_name(name)).unwrap();
        for to in [Format::Srt, Format::Vtt, Format::Ass] {
            let mut track = track.clone();
            track.cues.retain(|c| !c.text().is_empty());
            let (back, report) = read::parse(&write::text(&track, to), Some(to)).unwrap();
            assert!(report.bad.is_empty());
            let (lost, shift) = losses(&track, &back);
            for (a, b) in track.cues.iter().zip(&back.cues) {
                assert_eq!(a.text(), b.text(), "{name} to {to:?}");
            }
            assert_eq!(shift, 0);
            assert_eq!(lost.is_empty(), track.format == to, "{name} to {to:?}: {lost:?}");
            if name == "vtt" && to == Format::Srt {
                for w in ["Speaker", "Language of a phrase", "Position", "Style classes", "markup", "names", "Notes", "header", "Settings"] {
                    assert!(has(&lost, w), "{w}: {lost:?}");
                }
                assert!(!has(&lost, "color") && !has(&lost, "Bold"));
            }
            if name == "ass" && to == Format::Vtt {
                assert!(!has(&lost, "Speaker") && !has(&lost, "Position") && !has(&lost, "Bold"), "{lost:?}");
            }
        }
    }
}

#[test]
fn literal_markup_never_turns_into_styling() {
    let nasty = "a <i>b</i> {\\an8} C:\\New \\N {x} & &amp; <v Bob> 1 < 2\n\n00:00:01,000 --> 00:00:02,000\n00:00:01.500 00:00:02.500\n12:30:45 - 13:00:00\n12";
    let mut track = Track { format: Format::Vtt, ..Default::default() };
    let mut cue = Cue { start: 1000, end: 2000, ..Default::default() };
    cue.push(nasty, &Style::default());
    track.cues = vec![cue.clone(), Cue { start: 3000, end: 4000, ..cue }];
    for to in [Format::Vtt, Format::Ass, Format::Srt] {
        let (back, report) = read::parse(&write::text(&track, to), Some(to)).unwrap();
        assert_eq!(back.cues.len(), 2, "{to:?}");
        assert!(report.bad.is_empty());
        let kept = back.cues[0].text();
        // SRT has no way to hold a time line inside a caption; only its arrow changes.
        let want = if to == Format::Srt { nasty.replace("-->", "→") } else { nasty.into() };
        assert_eq!(kept, want, "{to:?}");
        assert!(back.cues[0].runs.iter().all(|r| r.style == Style::default()));
        let lost = losses(&track, &back).0;
        assert_eq!(lost.iter().any(|l| l.what.starts_with("Text")), to == Format::Srt, "{lost:?}");
    }
}

#[test]
fn ffmpeg_reads_the_same_captions() {
    let dir = tempfile::tempdir().unwrap();
    let cues: Vec<Value> = (0..40).map(|n| {
        let at = n as f64 * 91.237;
        json!({ "start": at, "end": at + 2.083, "text": format!("Line {n} é 日本 שלום\nsecond 😀") })
    }).collect();
    for format in ["srt", "vtt", "ass"] {
        let out = job("captions-write", &dir.path().join(format), json!({ "cues": cues, "format": format, "language": "en" })).unwrap();
        let file = Path::new(out["output"].as_str().unwrap());
        let seen = ffmpeg_reads(file);
        assert_eq!(seen.len(), 40, "{format}");
        let mut worst = 0;
        for (n, (start, length, text)) in seen.iter().enumerate() {
            let at = (n as f64 * 91.237 * 1000.).round() as i64;
            worst = worst.max((start - at).abs()).max((start + length - at - 2083).abs());
            let text = text.replace("\\N", "\n");
            assert!(text.ends_with(&format!("Line {n} é 日本 שלום\nsecond 😀")), "{format}: {text}");
        }
        println!("{format}: worst time difference seen by FFmpeg {worst} ms, reported {}", out["max_shift_ms"]);
        assert!(worst <= if format == "ass" { 9 } else { 0 }, "{format} {worst}");
        assert_eq!(out["max_shift_ms"], worst, "{format}");
    }
}

fn bad_texts(r: &read::Report) -> String {
    r.bad.iter().map(|b| format!("{}|{}|{}\n", b.line, b.problem, b.text)).collect()
}

#[test]
fn messy_files_are_read_and_every_bad_cue_is_reported() {
    let text = "\u{feff}\r\nstray words\r\n\r\n1\r\n00:00:01,000 --> 00:00:02,000\r\nOne\r\n2\r\n0:00:03.5 -> 00:00:04, 250\r\nTwo, no blank line above\r\n\r\n\r\nstill two\r\n\r\n3\r\n00:00:75,000 --> 00:01:16,000\r\nseventy five seconds\r\n\r\n4\r\n00:00:09,000 --> 00:00:08,000\r\nbackwards\r\n\r\n5\r\nI have no time\r\nat all\r\n\r\n6\r\n00:00:10,000 --> 00:00:12,000\r\n1984\r\n\r\n7\r\n00:00:11,000 --> 00:00:13,000\r\noverlaps\r\n\r\n8\r\n00:00:14,000 --> 00:00:15,000\r\n\r\n9\r\n00:0x:14,000 --> 00:00:15,000\r\nletters in time\r\n\r\n10\r\n01:02,000 --> 01:03,000\r\nno hours --> really\r\n";
    for ending in ["\r\n", "\n", "\r", "\r\r\n"] {
        let (track, report) = read::parse(&text.replace("\r\n", ending), Some(Format::Srt)).unwrap();
        let texts: Vec<String> = track.cues.iter().map(Cue::text).collect();
        assert_eq!(texts, ["One", "Two, no blank line above\n\nstill two", "1984", "overlaps", "no hours --> really"]);
        assert_eq!((track.cues[1].start, track.cues[1].end), (3500, 4250));
        assert_eq!(track.cues[4].start, 62_000);
        let bad = bad_texts(&report);
        assert_eq!(report.bad.len(), 6, "{bad}");
        for words in ["stray words", "seventy five", "backwards", "I have no time\nat all", "14,000", "letters in time"] {
            assert!(report.bad.iter().any(|b| b.text.contains(words)), "{words}: {bad}");
        }
        assert!(report.notes.iter().any(|n| n.note.starts_with("No blank line")));
    }
    // A clean file must raise nothing.
    let (_, clean) = read::parse(SRT, Some(Format::Srt)).unwrap();
    assert!(clean.bad.is_empty() && clean.notes.is_empty(), "{clean:?}");
    let (_, clean) = read::parse(VTT, None).unwrap();
    assert!(clean.bad.is_empty() && clean.notes.is_empty(), "{clean:?}");
}

#[test]
fn line_numbers_point_at_the_problem() {
    let text = "1\n00:00:01,000 --> 00:00:02,000\nfine\n\n2\n00:99:00,000 --> 00:00:03,000\nbroken\n\n3\nno time\nhere\n\n4\n00:00:05,000 --> 00:00:06,000\nfine\n";
    let (track, report) = read::parse(text, None).unwrap();
    assert_eq!(track.cues.len(), 2);
    let lines: Vec<usize> = report.bad.iter().map(|b| b.line).collect();
    assert_eq!(lines, [6, 9], "{}", bad_texts(&report));
}

#[test]
fn no_word_of_a_damaged_file_disappears() {
    // Damage a known file in many ways. Every word must end up in a caption or a report.
    let clean: String = (1..60).map(|n| format!("{n}\n00:00:{n:02},000 --> 00:00:{n:02},900\nword{n}a word{n}b\nword{n}c\n\n")).collect();
    let mut seed = 7u64;
    let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
    for round in 0..400 {
        let mut lines: Vec<String> = clean.lines().map(str::to_string).collect();
        for _ in 0..12 {
            let at = next(lines.len());
            match next(5) {
                0 if lines[at].is_empty() => { lines.remove(at); }
                1 if lines[at].contains("-->") => lines[at] = lines[at].replace("-->", ["->", "--", "–>", ">"][next(4)]),
                2 if lines[at].contains("-->") => lines[at] = lines[at].replacen(':', ["", ";", "::", "x"][next(4)], 1),
                3 => lines.insert(at, String::new()),
                4 if lines[at].parse::<u32>().is_ok() => { lines.remove(at); }
                _ => {}
            }
        }
        for format in [Format::Srt, Format::Vtt] {
            let mut text = lines.join("\n");
            if format == Format::Vtt { text = format!("WEBVTT\n\n{}", text.replace(',', ".")); }
            let (track, report) = read::parse(&text, Some(format)).unwrap();
            let all = track.cues.iter().map(|c| c.text() + "\n").collect::<String>() + &bad_texts(&report)
                + &track.cues.iter().filter_map(|c| c.id.clone()).collect::<Vec<_>>().join("\n");
            for c in &track.cues {
                assert!(!c.text().contains("00:"), "round {round} {format:?}: a broken time line became words: {}", c.text());
            }
            for n in 1..60 {
                for l in ["a", "b", "c"] {
                    assert!(all.contains(&format!("word{n}{l}")), "round {round} {format:?}: word{n}{l} vanished from\n{text}");
                }
            }
        }
    }
}

#[test]
fn encodings_are_recognised_or_admitted() {
    let dir = tempfile::tempdir().unwrap();
    let body = "1\n00:00:01,000 --> 00:00:02,000\nCafé – “naïve” €5\n";
    let utf16 = |le: bool, mark: bool| -> Vec<u8> {
        let mark = if mark { "\u{feff}" } else { "" };
        format!("{mark}{body}").encode_utf16().flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() }).collect()
    };
    let old = encoding_rs::WINDOWS_1252.encode(body).0.into_owned();
    let mut mixed = old.clone();
    mixed.extend("\n2\n00:00:03,000 --> 00:00:04,000\nžluť 日本\n".as_bytes());
    let cases = [
        ("utf8", body.as_bytes().to_vec(), "UTF-8", 1), ("bom", [b"\xef\xbb\xbf", body.as_bytes()].concat(), "UTF-8", 1),
        ("le", utf16(true, true), "UTF-16LE", 1), ("be", utf16(false, true), "UTF-16BE", 1), ("le2", utf16(true, false), "UTF-16LE", 1),
        ("cp1252", old, "windows-1252", 1), ("mixed", mixed, "UTF-8 and windows-1252 mixed", 2),
    ];
    for (name, bytes, encoding, count) in cases {
        let file = dir.path().join(format!("{name}.srt"));
        std::fs::write(&file, bytes).unwrap();
        let out = job("captions-read", &dir.path().join(name), json!({ "file": file })).unwrap();
        assert_eq!(out["report"]["encoding"], encoding, "{name}");
        assert_eq!(out["track"]["cues"][0]["text"], "Café – “naïve” €5", "{name}");
        assert_eq!(out["captions"], count);
        let admitted = out["report"]["notes"].to_string().contains("Windows-1252");
        assert_eq!(admitted, encoding.contains("1252"), "{name}: {}", out["report"]);
    }
    let file = dir.path().join("movie.he.srt");
    std::fs::write(&file, encoding_rs::WINDOWS_1255.encode("1\n00:00:01,000 --> 00:00:02,000\nשלום עולם\n").0).unwrap();
    let out = job("captions-read", &dir.path().join("he"), json!({ "file": file, "encoding": "windows-1255" })).unwrap();
    assert_eq!(out["track"]["cues"][0]["text"], "שלום עולם");
    assert_eq!(out["track"]["language"], "he");
}

#[test]
fn wrong_files_and_settings_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.srt");
    let mut n = 0;
    let mut fails = |config: Value, words: &str| {
        n += 1;
        let e = job("captions-write", &dir.path().join(format!("j{n}")), config).unwrap_err();
        assert!(e.contains(words), "{e}");
    };
    std::fs::write(&file, "").unwrap();
    fails(json!({ "file": file }), "No captions were found");
    std::fs::write(&file, "just a letter to a friend").unwrap();
    fails(json!({ "file": file }), "No captions were found");
    std::fs::write(&file, "1\n00:00:03,000 --> 00:00:02,000\nx\n").unwrap();
    fails(json!({ "file": file }), "Every caption");
    fails(json!({}), "Give one of");
    fails(json!({ "file": file, "cues": [] }), "Give one of");
    fails(json!({ "cues": [{ "start": 1, "end": 1, "text": "x" }] }), "end after it starts");
    fails(json!({ "cues": [{ "start": 1, "end": 2, "text": "x" }], "format": "docx" }), "format must be");
    fails(json!({ "cues": [{ "start": 1, "end": 2, "text": "x" }], "language": "English!" }), "language must be");
}

#[test]
fn tracks_inside_videos_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mkv");
    assert!(Command::new("ffmpeg").args(["-v", "error", "-threads", "2", "-f", "lavfi", "-i", "color=gray:s=160x90:r=25:d=8", "-f", "lavfi", "-i", "sine=d=8", "-shortest"]).arg(&video).status().unwrap().success());
    let cues = json!([{ "start": 0.96, "end": 2.04, "text": "Première ligne\ndeux" }, { "start": 3.0, "end": 4.52, "runs": [{ "text": "שלום ", "italic": true }, { "text": "日本 😀" }] }]);
    for (container, format) in [("mkv", "srt"), ("mkv", "ass"), ("mkv", "vtt"), ("mp4", "srt")] {
        let name = format!("{container}-{format}");
        let out = job("captions-attach", &dir.path().join(&name), json!({ "video": video, "cues": cues, "container": container, "format": format, "language": "fr" })).unwrap();
        println!("{name}: verified {} shift {} ms losses {}", out["verified"], out["max_shift_ms"], out["losses"]);
        assert_eq!(out["verified"], true, "{name} {out}");
        assert!(out["max_shift_ms"].as_i64().unwrap() <= 1);
        let read = job("captions-read", &dir.path().join(name.clone() + "r"), json!({ "file": out["output"], "video": out["output"] })).unwrap();
        assert_eq!(read["track"]["language"], "fr");
        assert_eq!(read["captions"], 2);
        assert_eq!(read["track"]["cues"][1]["runs"][0]["italic"], true, "{name}: {}", read["track"]);
    }
}

#[test]
fn attach_reports_what_the_finished_file_really_holds() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mp4");
    assert!(Command::new("ffmpeg").args(["-v", "error", "-threads", "2", "-f", "lavfi", "-i", "color=gray:s=160x90:r=25:d=8"]).arg(&video).status().unwrap().success());
    let cues = json!([{ "start": 1, "end": 4, "text": "First" }, { "start": 2, "end": 5, "text": "Second" },
        { "start": 6, "end": 7, "runs": [{ "text": "Orange", "color": "#ff8800", "font": "Verdana" }, { "text": " plain" }] }]);
    for container in ["mp4", "mkv"] {
        let out = job("captions-attach", &dir.path().join(container), json!({ "video": video, "cues": cues, "container": container, "language": "en" })).unwrap();
        println!("{container}: verified {} shift {} losses {}", out["verified"], out["max_shift_ms"], out["losses"]);
        // Read the finished track with FFmpeg alone and compare with what was asked for.
        let copy = dir.path().join(format!("{container}.srt"));
        assert!(Command::new("ffmpeg").args(["-v", "error", "-i", out["output"].as_str().unwrap()]).arg(&copy).status().unwrap().success());
        let seen = ffmpeg_reads(&copy);
        let exact = seen.len() == 3 && seen.iter().zip([(1000, 3000), (2000, 3000), (6000, 1000)]).all(|(s, w)| (s.0, s.1) == w);
        assert_eq!(out["verified"], exact, "{seen:?}");
        let styled = std::fs::read_to_string(&copy).unwrap();
        let lost = out["losses"].to_string();
        assert_eq!(!styled.to_lowercase().contains("ff8800"), lost.contains("color"), "{styled} {lost}");
        assert_eq!(!styled.contains("Verdana"), lost.contains("Font"), "{styled} {lost}");
    }
}
