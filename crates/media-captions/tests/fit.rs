//! Wrapping, pace, gaps, frame snapping and captions from words.
use media_captions::{video::Grid, JOBS};
use serde_json::{json, Value};

fn fit(config: Value) -> Value {
    let dir = tempfile::tempdir().unwrap();
    media_core::run(JOBS, "captions-fit", &dir.path().join("j"), &config).unwrap()
}
fn texts(v: &Value) -> Vec<String> {
    v["track"]["cues"].as_array().unwrap().iter().map(|c| match c["text"].as_str() {
        Some(t) => t.to_string(),
        None => c["runs"].as_array().unwrap().iter().map(|r| r["text"].as_str().unwrap()).collect(),
    }).collect()
}
fn problems(v: &Value) -> Vec<(u64, String)> {
    v["flags"].as_array().unwrap().iter().map(|f| (f["cue"].as_u64().unwrap(), f["problem"].as_str().unwrap().to_string())).collect()
}
fn one(text: &str, more: Value) -> Value {
    let mut c = json!({ "cues": [{ "start": 1, "end": 6, "text": text }], "language": "en" });
    c.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    fit(c)
}

/// Exact integer arithmetic, written apart from the crate: a player shows the caption on
/// the first frame whose time has reached it.
fn first_shown(ms: i128, num: i128, den: i128) -> i128 {
    let n = ms * num;
    let d = 1000 * den;
    (n + d - 1).div_euclid(d)
}

#[test]
fn every_frame_of_three_hours_maps_to_itself() {
    for (name, num, den) in [("23.976", 24000, 1001), ("25", 25, 1), ("29.97", 30000, 1001), ("59.94", 60000, 1001), ("24", 24, 1), ("30", 30, 1), ("60", 60, 1)] {
        let grid = Grid::parse(&json!(name.parse::<f64>().unwrap())).unwrap();
        let frames = 3 * 3600 * num / den;
        for f in 0..frames {
            let ms = grid.ms(f);
            assert_eq!(first_shown(ms as i128, num as i128, den as i128), f as i128, "{name} frame {f}");
            assert_eq!(grid.nearest(ms), f, "{name} frame {f}");
            // Burned time, in hundredths, must fall after the frame before and not after this one.
            let c = grid.between(f) as i128 * 10;
            assert_eq!(first_shown(c, num as i128, den as i128), f as i128, "{name} burn frame {f}");
        }
        println!("{name}: {frames} frames exact");
    }
    // Hundredths are too coarse at 120 frames a second, so time is stretched ten times.
    let grid = Grid::parse(&json!("120000/1001")).unwrap();
    assert_eq!(grid.stretch(), 10);
    for f in 0..1_000_000 {
        assert_eq!(first_shown(grid.between(f) as i128 * 10, 12000, 1001), f as i128);
    }
}

#[test]
fn snapping_keeps_frames_and_gaps_whole() {
    for (fps, num, den) in [("23.976", 24000, 1001), ("25", 25, 1), ("29.97", 30000, 1001), ("59.94", 60000, 1001)] {
        let cues: Vec<Value> = (0..500).map(|n| json!({ "start": n as f64 * 2.0137, "end": n as f64 * 2.0137 + 2.0137, "text": "Some words here" })).collect();
        let out = fit(json!({ "cues": cues, "fps": fps, "language": "en", "format": "srt" }));
        let list = out["track"]["cues"].as_array().unwrap();
        let ms = |v: &Value| (v.as_f64().unwrap() * 1000.).round() as i128;
        for w in list.windows(2) {
            let gap = first_shown(ms(&w[1]["start"]), num, den) - first_shown(ms(&w[0]["end"]), num, den);
            assert_eq!(gap, 2, "{fps}");
        }
        let max = out["changes"]["snap_max_ms"].as_f64().unwrap();
        assert!(max <= 500. * den as f64 / num as f64 + 1.5, "{fps} moved {max} ms");
        assert!(problems(&out).is_empty(), "{:?}", problems(&out));
        println!("{fps}: moved at most {max} ms");
        // Fitting what is already fitted changes nothing.
        let again = fit(json!({ "track": out["track"], "fps": fps }));
        assert_eq!(again["track"]["cues"], out["track"]["cues"]);
    }
}

#[test]
fn lines_break_where_a_reader_would() {
    let cases = [
        ("I never thought that we would find the answer in the garden", 42),
        ("When the storm finally passed, we walked back to the harbour", 42),
        ("We met Maria Lopez at the station and then drove home", 34),
    ];
    for (text, max) in cases {
        let out = one(text, json!({ "max_chars": max }));
        let got = texts(&out);
        assert_eq!(got[0].replace('\n', " "), text);
        println!("{}\n", got[0]);
        let first = got[0].lines().next().unwrap().rsplit(' ').next().unwrap().to_string();
        assert!(!["the", "a", "to", "and", "that", "in", "Maria", "would"].contains(&first.as_str()), "{}", got[0]);
        assert!(got[0].lines().all(|l| l.chars().count() <= max));
    }
    // The comma is the natural place.
    assert!(texts(&one(cases[1].0, json!({})))[0].starts_with("When the storm finally passed,\n"));
    // Lines an author chose are left alone, and so are two speakers.
    assert_eq!(texts(&one("Short\nand sweet", json!({})))[0], "Short\nand sweet");
    let two = "- Are you coming with us tomorrow?\n- No.";
    assert_eq!(texts(&one(two, json!({ "rewrap": true })))[0], two);
}

#[test]
fn long_captions_are_divided_without_losing_words() {
    let text = "The first thing you need to know is that the camera was never switched off. It kept recording for nearly nine hours, and nobody noticed until the following morning when the battery finally died.";
    let out = one(text, json!({ "fps": 25 }));
    let got = texts(&out);
    println!("{got:#?}");
    assert_eq!(got.join(" ").replace('\n', " "), text);
    assert!(got.len() >= 3 && got.iter().all(|t| t.lines().count() <= 2 && t.lines().all(|l| l.len() <= 42)));
    assert!(got[0].ends_with("off."), "a sentence end is the best place to divide");
    assert!(problems(&out).iter().any(|p| p.1 == "estimated"));
    // Styling survives the move.
    let out = fit(json!({ "cues": [{ "start": 1, "end": 9, "runs": [{ "text": "The first thing you need to know is " }, { "text": "that the camera was never switched off and", "italic": true }, { "text": " kept recording for nearly nine hours in the dark" }] }], "language": "en" }));
    let italic: String = out["track"]["cues"].as_array().unwrap().iter().flat_map(|c| c["runs"].as_array().cloned().unwrap_or_default()).filter(|r| r["italic"] == true).map(|r| r["text"].as_str().unwrap().to_string() + " ").collect();
    assert_eq!(italic.split_whitespace().collect::<Vec<_>>().join(" "), "that the camera was never switched off and");
}

#[test]
fn wide_scripts_and_emoji_wrap_whole() {
    let ja = "昨日、友達と一緒に新しい映画を見に行きましたが、とても面白かったです。「また行きたい」と言いました。";
    let out = one(ja, json!({ "language": "ja", "max_chars": 26, "max_lines": 6, "split": false }));
    let got = &texts(&out)[0];
    println!("{got}");
    assert_eq!(got.replace('\n', ""), ja);
    for l in got.lines() {
        assert!(l.chars().count() <= 13);
        assert!(!l.starts_with(['、', '。', '」', 'っ']) && !l.ends_with('「'), "{l}");
    }
    let ko = "오늘은 우리가 작은 나무 배를 만들 거예요 정말 재미있을 거예요";
    let out = one(ko, json!({ "language": "ko", "max_chars": 34 }));
    assert_eq!(texts(&out)[0].replace('\n', " "), ko, "Korean words stay whole");
    let family = "👨‍👩‍👧";
    let text = [family; 12].join("");
    let out = one(&text, json!({ "max_chars": 8, "max_lines": 6, "split": false }));
    for l in texts(&out)[0].lines() {
        assert_eq!(l.replace(family, ""), "", "an emoji was cut: {l}");
    }
    let out = one("مرحبا بكم في هذا البرنامج الجديد الذي يتحدث عن تاريخ السينما", json!({ "language": "ar", "max_chars": 34 }));
    assert_eq!(texts(&out)[0].lines().count(), 2);
}

#[test]
fn problems_are_flagged_and_clean_tracks_are_not() {
    let out = fit(json!({ "language": "en", "fps": 25, "duration": 20, "cues": [
        { "start": 1, "end": 3, "text": "Fine" },
        { "start": 2, "end": 4, "text": "Overlaps the first" },
        { "start": 5, "end": 5.3, "text": "Far too many words to read in the time there is" }, { "start": 5.6, "end": 7, "text": "Next" },
        { "start": 8, "end": 8.01, "text": "Blink" },
        { "start": 10, "end": 18.5, "text": "Up for too long" },
        { "start": 19, "end": 22, "text": "Runs over" }, { "start": 21, "end": 23, "text": "Too late" }] }));
    let p = problems(&out);
    println!("{p:?}");
    for want in [(2, "overlap"), (3, "fast"), (5, "short"), (6, "long"), (7, "past_end"), (8, "past_end")] {
        assert!(p.contains(&(want.0, want.1.to_string())), "{want:?} in {p:?}");
    }
    assert_eq!(p.len(), 6, "{p:?}");
    let c = &out["track"]["cues"];
    assert_eq!(c[6]["end"], 20.0);
    assert_eq!(c[4]["end"], 8.8, "a blink is held long enough to see");
    let wrong = fit(json!({ "language": "en", "cues": [{ "start": 1, "end": 3, "text": "שלום עולם" }] }));
    assert_eq!(problems(&wrong), [(1, "language".to_string())]);
    let none = fit(json!({ "cues": [{ "start": 1, "end": 3, "text": "Hello" }] }));
    assert_eq!(problems(&none), [(0, "language".to_string())]);
}

#[test]
fn spoken_words_become_captions() {
    let speech = "So today we are going to build a small wooden boat. It takes about an hour, and you only need three tools. Ready? Let us begin with the hull because everything else depends on it.";
    let mut t = 0.4;
    let words: Vec<Value> = speech.split(' ').map(|w| {
        let start = t;
        t += 0.06 * w.len() as f64 + 0.05;
        let end = t;
        t += if w.ends_with('?') { 1.2 } else { 0.04 };
        json!({ "text": w, "start": start, "end": end })
    }).collect();
    let out = fit(json!({ "words": words, "language": "en", "fps": "30000/1001" }));
    let got = texts(&out);
    println!("{got:#?} {:?}", problems(&out));
    assert_eq!(got.join(" ").replace('\n', " "), speech);
    assert!(got[0].ends_with("boat."));
    assert!(problems(&out).is_empty(), "{:?}", problems(&out));
    // Each caption opens within half a frame of its own first word.
    let mut n = 0;
    for (c, text) in out["track"]["cues"].as_array().unwrap().iter().zip(&got) {
        let spoken = words[n]["start"].as_f64().unwrap();
        assert!((c["start"].as_f64().unwrap() - spoken).abs() < 0.018, "{text}");
        n += text.split_whitespace().count();
    }
    // Leading-space tokens join without inventing spaces, and Japanese has none at all.
    let w = |list: &[&str]| json!(list.iter().enumerate().map(|(i, t)| json!({ "text": t, "start": i, "end": i as f64 + 0.9 })).collect::<Vec<_>>());
    assert_eq!(texts(&fit(json!({ "words": w(&[" un", "believ", "able", " don", "'t"]), "language": "en" }))), ["unbelievable don't"]);
    assert_eq!(texts(&fit(json!({ "words": w(&["今日", "は", "晴れ"]), "language": "ja" }))), ["今日は晴れ"]);
    // Broken times are repaired out loud; no word is lost.
    let out = fit(json!({ "language": "en", "words": [{ "text": "One", "start": 1, "end": 1.4 }, { "text": "two" }, { "text": "three", "start": 0.2, "end": 0.5 }, { "text": "four", "start": 2.5, "end": 2.4 }, { "start": 3, "end": 4 }] }));
    assert_eq!(texts(&out).join(" "), "One two three four");
    assert_eq!(problems(&out).iter().filter(|p| p.1 == "word").count(), 3, "{}", out["flags"]);
    // Speakers never share a caption.
    let out = fit(json!({ "language": "en", "words": [{ "text": "Hi", "start": 1, "end": 1.4, "speaker": "Ana" }, { "text": "Hello", "start": 1.5, "end": 2, "speaker": "Ben" }] }));
    assert_eq!(out["track"]["cues"][1]["runs"][0]["speaker"], "Ben");
}

#[test]
fn dividing_a_caption_that_overlaps_another_keeps_time_order() {
    let long = "The first thing you need to know is that the camera was never switched off. It kept recording for nearly nine hours, and nobody noticed until the following morning.";
    let out = fit(json!({ "language": "en", "fps": 25, "format": "srt", "cues": [{ "start": 1, "end": 9, "text": long }, { "start": 2, "end": 4, "text": "Meanwhile" }, { "start": 10, "end": 12, "text": "After" }] }));
    let starts: Vec<f64> = out["track"]["cues"].as_array().unwrap().iter().map(|c| c["start"].as_f64().unwrap()).collect();
    assert!(starts.len() > 4 && starts.windows(2).all(|w| w[0] <= w[1]), "{starts:?}");
    assert_eq!(out["losses"], json!([]));
    assert!(problems(&out).iter().any(|p| p.1 == "overlap"));
    let all = texts(&out).join(" ").replace('\n', " ");
    assert!(all.contains("Meanwhile") && long.split(' ').all(|w| all.contains(w)));
}
