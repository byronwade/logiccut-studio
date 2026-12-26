mod common;
use common::*;
use serde_json::{json, Value};

/// Labelled lines. `[...]` marks a filler that a careful editor would cut. A slash is a pause
/// that the speech engine did not mark with punctuation.
const LINES: &[&str] = &[
    "[Um,] welcome back to the channel.", "Today we are, [uh,] building a lantern.", "And the [um] the second post goes here.",
    "It was [ummm] really heavy.", "[Er,] let me check the notes.", "[Erm] / that one is broken.", "I think it's [uh] twelve euros.",
    "It was, [like,] huge.", "And, [like,] nobody told me.", "[You know,] I never liked that saw.", "It's, [you know,] complicated.",
    "[I mean,] it works fine.", "The paint is, [I mean,] almost dry.", "It's / [like] / really far.", "[So,] today we start with the frame.",
    "[I] I wanted to show you this.", "Put it on [the] the table.", "[We] we should go.", "It is [th-] the best part.", "It was, [basically,] a mess.",
    "That is, [sort of,] the point.", "It was, [literally,] on fire.",
    // Every one of these must stay whole.
    "I like this saw.", "Would you like some tea?", "It looks like rain.", "Things like that happen.", "Do what you like.", "It feels like home.",
    "It's a game like chess.", "He was like a brother to me.", "I would like that.", "They like, share and subscribe.", "People like you and me.",
    "Do you know the answer?", "You know what I want.", "As you know, we moved.", "I'll let you know.", "You know how this ends.", "Did you know that?",
    "That is what I mean.", "I mean it.", "Do you know what I mean?", "I mean every word.",
    "So that it dries evenly.", "It was so good.", "I was tired, so I left.", "So we built a new one.", "I think so.", "So much for that.",
    "Uh-huh.", "Mm-hmm.", "Uh-oh, it fell.", "Hmm.", "The word um is not a word.", "She said \u{201c}um\u{201d} twice.", "They took him to the ER last night.",
    "He had had enough.", "I know that that is true.", "It was very very cold.", "No, no, leave it.", "Bye bye.",
    "What kind of wood is it?", "It's a sort of glue.", "I actually measured it.", "That is basically water.", "Turn right at the corner.", "Okay.",
    "It works well.", "To err is human.", "The umbrella is under the erased umber board.",
];

/// Words, and which of them are marked as fillers.
fn read(line: &str) -> (Vec<Value>, Vec<bool>) {
    let (mut words, mut marked, mut at, mut inside) = (Vec::new(), Vec::new(), 0.5, false);
    for part in line.split_whitespace() {
        if part == "/" {
            at += 0.35;
            continue;
        }
        inside |= part.starts_with('[');
        words.push(json!({ "text": part.replace(['[', ']'], ""), "start": at, "end": at + 0.25 }));
        marked.push(inside);
        inside &= !part.ends_with(']');
        at += 0.29;
    }
    (words, marked)
}

#[test]
fn fillers_are_found_and_meaning_is_kept() {
    let d = tempfile::tempdir().unwrap();
    let (mut right, mut wrong, mut missed, mut sure_wrong) = (0, Vec::new(), Vec::new(), 0);
    for (n, line) in LINES.iter().enumerate() {
        let (words, marked) = read(line);
        let r = good("fillers", &d.path().join(n.to_string()), json!({ "words": words }));
        let mut found = vec![false; words.len()];
        for s in r["suggestions"].as_array().unwrap() {
            assert!(s["reason"].as_str().unwrap().len() > 10 && ["high", "check"].contains(&s["confidence"].as_str().unwrap()));
            let range = s["range"][0].as_u64().unwrap() as usize..s["range"][1].as_u64().unwrap() as usize;
            if range.clone().any(|i| !marked[i]) && s["confidence"] == "high" {
                sure_wrong += 1;
            }
            found[range].fill(true);
        }
        for i in 0..words.len() {
            match (marked[i], found[i]) {
                (true, true) => right += 1,
                (false, true) => wrong.push(format!("{} in: {line}", words[i]["text"])),
                (true, false) => missed.push(format!("{} in: {line}", words[i]["text"])),
                _ => {}
            }
        }
    }
    println!("{right} filler words found, {} wrong, {} missed\nwrong {wrong:#?}\nmissed {missed:#?}", wrong.len(), missed.len());
    assert_eq!(sure_wrong, 0);
    assert!(wrong.is_empty() && missed.is_empty());
}

/// Written after the rules were finished and scored without changing them.
const FRESH: &[&str] = &[
    "Well, [um,] the second coat took longer.", "We ordered, [uh,] forty meters of cable.", "[Uh,] hang on a second.", "The deadline is [er] Friday.",
    "She was, [like,] completely lost.", "[Like,] what even is that?", "The boss, [you know,] never answers.", "It just, [you know,] broke.",
    "And then, [I mean,] everything stopped.", "[So,] who wants to go first?", "[So] / the plan changed.", "[It's] it's raining again.",
    "[But] but nobody saw it.", "I [w-] wanted a refund.", "The render, [basically,] failed.", "It is [kind of] weird.", "We [sort of] gave up.",
    "He [like] fell off the stage.", "It was [you know] fine.", "[Okay,] [so,] let's begin.", "[Hmm,] that looks off.", "[Right,] let's move on.",
    "Nobody would like that ending.", "Birds like these are rare.", "It tastes like, I don't know, soap.", "What was it like?", "I feel like dancing.",
    "If you know, you know.", "You know my brother.", "Everyone you know is here.", "Let me know if you know a plumber.", "I mean what I say.",
    "They mean well.", "Well water is cold.", "So do I.", "So far, so good.", "Is it so, though?", "He said so, and left.", "Actually building it is harder.",
    "Are you okay?", "That's right.", "The kind of person who waits.", "It is what it is.", "That that remains is lost.", "Um is spelled with a u.",
];

#[test]
fn fresh_lines_are_scored() {
    let d = tempfile::tempdir().unwrap();
    let (mut right, mut wrong_words, mut wrong, mut missed, mut high_wrong) = (0, 0, Vec::<&&str>::new(), Vec::<&&str>::new(), 0);
    for (n, line) in FRESH.iter().enumerate() {
        let (words, marked) = read(line);
        let r = good("fillers", &d.path().join(n.to_string()), json!({ "words": words }));
        let mut found = vec![false; words.len()];
        for s in r["suggestions"].as_array().unwrap() {
            let range = s["range"][0].as_u64().unwrap() as usize..s["range"][1].as_u64().unwrap() as usize;
            high_wrong += usize::from(s["confidence"] == "high" && range.clone().any(|i| !marked[i]));
            found[range].fill(true);
        }
        right += marked.iter().zip(&found).filter(|(a, b)| **a && **b).count();
        wrong_words += marked.iter().zip(&found).filter(|(a, b)| !**a && **b).count();
        wrong.extend(marked.iter().zip(&found).any(|(a, b)| !a && *b).then_some(line));
        missed.extend(marked.iter().zip(&found).any(|(a, b)| *a && !b).then_some(line));
    }
    println!("fresh lines: {right} filler words found; wrong in {wrong:#?}; missed in {missed:#?}; wrong with high confidence {high_wrong}");
    // What was measured, so that worse rules are noticed: precision 84%, recall 72%.
    let marks: usize = FRESH.iter().map(|l| read(l).1.iter().filter(|m| **m).count()).sum();
    println!("precision {:.0}%, recall {:.0}%", 100. * right as f64 / (right + wrong_words) as f64, 100. * right as f64 / marks as f64);
    assert!(right as f64 / (right + wrong_words) as f64 >= 0.84 && right as f64 / marks as f64 >= 0.72);
    assert_eq!(high_wrong, 0);
}

/// None of these are fillers, so none may be offered with high confidence.
#[test]
fn ordinary_sentences_are_not_sure_cuts() {
    let d = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for (i, line) in [
        "I told you you were right.", "We moved on on Friday.", "He came in in June.", "The state he was in in March was bad.",
        "If you do it it works.", "Whoever did it it was not me.", "Mm hmm. That works.",
        "Um is spelled with a u.", "Uh means nothing.", "Um and uh are fillers.", "How do you spell um?", "He said um too often.", "Um / is a filler.",
        "Replace um with a pause.", "I told him not to um.", "Er was the first sound.",
        "She went to to buy one.", "Tell me what what means.", "A 35 mm lens is enough.", "It is five mm thick.", "Pick size M today.", "This is, mmm, delicious.",
    ].iter().enumerate() {
        let r = good("fillers", &d.path().join(i.to_string()), json!({ "words": read(line).0 }));
        for s in r["suggestions"].as_array().unwrap().iter().filter(|s| s["confidence"] == "high") {
            wrong.push(format!("{} in: {line}", s["text"]));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A comma or a pause after the word does not make it a filler when the sentence is about it.
#[test]
fn talking_about_a_filler_word_is_for_review() {
    let d = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for (i, (line, sure)) in [
        ("Um, is spelled with a u.", 0), ("Um / comes up a lot in speech.", 0), ("Uh / can mean many things.", 0), ("Um, uh, and er are filler words.", 0),
        ("Er, often means nothing.", 0), ("Um, or uh, it does not matter.", 0), ("My favorite word is, um, lantern.", 0), ("People say, um, too often.", 0),
        // These are fillers, and stay sure cuts.
        ("Um, is this on?", 1), ("Uh, can you hear me?", 1), ("Um, is the door open?", 1), ("Um, uh, and then it fell.", 2), ("Um, and, uh, we left.", 2),
        ("He said, um, yes.", 1), ("It was, um, a long day.", 1), ("That, uh, means we are late.", 1),
    ].iter().enumerate() {
        let r = good("fillers", &d.path().join(i.to_string()), json!({ "words": read(line).0 }));
        let list = r["suggestions"].as_array().unwrap();
        let high = list.iter().filter(|s| s["confidence"] == "high").count();
        if high != *sure || list.is_empty() {
            wrong.push(format!("{high} sure in: {line}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Real repeats and sounds stay sure cuts, and doubtful ones are offered for review.
#[test]
fn doubtful_repeats_are_offered_for_review() {
    let d = tempfile::tempdir().unwrap();
    for (i, (line, wanted)) in [
        ("Put it on the the table.", "high"), ("And and then it fell.", "high"), ("It was mmm heavy.", "check"), ("I told you you were right.", "check"), ("Mm hmm. That works.", ""),
        ("A 35 mm lens is enough.", ""), ("Um is spelled with a u.", "check"), ("The deadline is er Friday.", "check"),
        ("Um, is this on?", "high"), ("We ordered, uh, forty meters.", "high"), ("It is / um / heavy.", "high"),
    ].iter().enumerate() {
        let r = good("fillers", &d.path().join(i.to_string()), json!({ "words": read(line).0 }));
        let found: Vec<_> = r["suggestions"].as_array().unwrap().iter().map(|s| s["confidence"].as_str().unwrap()).collect();
        assert_eq!(found.join(" "), *wanted, "{line}");
    }
}

/// Words on a person's own list never overlap each other or the built-in findings.
#[test]
fn own_words_replace_what_they_overlap() {
    let d = tempfile::tempdir().unwrap();
    let r = good("fillers", &d.path().join("a"), json!({ "words": spaced("so um like like yes um no"), "extra": ["um like", "like yes", "like"] }));
    let found: Vec<_> = r["suggestions"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect();
    assert_eq!(found, ["um like", "like yes", "um"]);
}

#[test]
fn own_words_ignored_words_and_other_languages() {
    let d = tempfile::tempdir().unwrap();
    let (words, _) = read("Alter das ist um acht ähm fertig");
    let found = |name: &str, extra: Value| {
        let mut c = json!({ "words": words, "language": "de" });
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let r = good("fillers", &d.path().join(name), c);
        r["suggestions"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    // "Um" is a normal word in German.
    assert_eq!(found("a", json!({})), ["ähm"]);
    assert_eq!(found("b", json!({ "extra": ["Alter"], "ignore": ["ähm"] })), ["Alter"]);
    let r = good("fillers", &d.path().join("c"), json!({ "words": words, "language": "ja" }));
    assert!(r["suggestions"].as_array().unwrap().is_empty() && r["note"].is_string());
}

/// Spoken phrases with an "um" between them, breaths at known places, and word times that are
/// off by up to 40 ms as real speech engines are. Cuts must miss the breaths and the kept words.
#[test]
fn approved_cuts_leave_breaths_and_neighbours_whole() {
    let (clipped, left, split) = cut_ums(None);
    assert!(clipped < 0.025 && left < 0.025 && split < 0.03);
}

/// The same talk with a picture. Cuts sit on frames there, which are 33 to 42 ms apart.
#[test]
fn approved_cuts_on_video_frames() {
    for fps in ["24", "30000/1001"] {
        let (clipped, left, split) = cut_ums(Some(fps));
        assert!(clipped < 0.025 && left < 0.045 && split < 0.045, "{fps}");
    }
}

/// Returns the most of a kept word lost, of an "um" left, and of a breath split, in seconds.
fn cut_ums(fps: Option<&str>) -> (f64, f64, f64) {
    let d = tempfile::tempdir().unwrap();
    let mut r = Random(77);
    let room = |r: &mut Random| (r.next() as f32 - 0.5) * 0.002;
    let (mut sound, mut words, mut truth, mut breaths, mut ums) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let voice = |name: &str| {
        let f = d.path().join("v.wav");
        ffmpeg(&["-f", "lavfi", "-i", &format!("flite=text='{name}':voice=slt"), "-ar", "48000", text(&f)]);
        let s = samples(&f, SR, 1);
        let a = s.iter().position(|x| x.abs() > 0.01).unwrap();
        s[a..s.iter().rposition(|x| x.abs() > 0.01).unwrap()].to_vec()
    };
    let (um, lines) = (voice("um"), ["lantern", "measure", "pencil", "window", "candle"].map(voice));
    for round in 0..40 {
        // word, gap, (breath, gap), um, gap, (breath, gap)
        let put = |clip: &[f32], sound: &mut Vec<f32>, r: &mut Random| {
            let a = sound.len();
            sound.extend(clip.iter().map(|x| x + room(r)));
            (a, sound.len())
        };
        let gap = |sound: &mut Vec<f32>, seconds: f64, r: &mut Random| (0..(seconds * SR as f64) as usize).for_each(|_| sound.push(room(r)));
        let breath: Vec<f32> = {
            let n = (r.between(0.18, 0.35) * SR as f64) as usize;
            let mut low = 0.;
            (0..n).map(|i| { low += (r.next() as f32 - 0.5 - low) * 0.5; low * 0.06 * (std::f32::consts::PI * i as f32 / n as f32).sin().sqrt() }).collect()
        };
        gap(&mut sound, r.between(0.15, 0.4), &mut r);
        let (a, b) = put(&lines[round % 5], &mut sound, &mut r);
        words.push((lines_name(round), a, b));
        truth.push((a, b));
        gap(&mut sound, r.between(0.08, 0.3), &mut r);
        if round % 3 == 0 {
            breaths.push(put(&breath, &mut sound, &mut r));
            gap(&mut sound, r.between(0.06, 0.2), &mut r);
        }
        let (a, b) = put(&um, &mut sound, &mut r);
        ums.push((words.len(), a, b));
        words.push(("um", a, b));
        if round % 3 == 1 {
            gap(&mut sound, r.between(0.06, 0.2), &mut r);
            breaths.push(put(&breath, &mut sound, &mut r));
        }
    }
    let file = d.path().join(if fps.is_some() { "talk.mov" } else { "talk.wav" });
    match fps {
        None => write_sound(&file, &sound, "1", "pcm_f32le"),
        Some(rate) => {
            let (n, d) = rate.split_once('/').unwrap_or((rate, "1"));
            let frames = sound.len() as f64 / SR as f64 * n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap();
            numbered(&file, rate, frames as usize, &sound, &["-c:a", "pcm_f32le"]);
        }
    }
    let mut off = |s: usize| ((s as f64 / SR as f64 + r.between(-0.04, 0.04)) * 1000.).round() / 1000.;
    let words: Vec<Value> = words.iter().map(|(t, a, b)| json!({ "text": t, "start": off(*a), "end": off(*b) })).collect();
    let found = good("fillers", &d.path().join("f"), json!({ "words": words }));
    let list = found["suggestions"].as_array().unwrap();
    assert_eq!(list.len(), 40);

    // Looking for fillers changes nothing. Only the approved ones are cut.
    let none = good("edit", &d.path().join("none"), json!({ "file": file, "words": words }));
    assert_eq!(none["changed"], false);
    let approved: Vec<_> = list.iter().map(|s| json!({ "range": s["range"], "text": s["text"] })).collect();
    let some = good("edit", &d.path().join("some"), json!({ "previous": none["edit"], "ops": [{ "op": "fillers", "approved": approved[..3] }] }));
    assert_eq!((some["words_kept"].as_u64(), some["cuts"].as_u64()), (Some(77), Some(3)));
    let all = good("edit", &d.path().join("all"), json!({ "previous": none["edit"], "ops": [{ "op": "fillers", "approved": approved }] }));
    let segments = load(&all["edit"])["timeline"]["segments"].as_array().unwrap().clone();
    let kept = |a: usize, b: usize| -> f64 {
        segments.iter().map(|s| {
            let (x, n) = (s["source_sample"].as_u64().unwrap() as usize, s["samples"].as_u64().unwrap() as usize);
            (x + n).min(b).saturating_sub(x.max(a))
        }).sum::<usize>() as f64 / SR as f64
    };
    let ms = |x: f64| (x * 1000.).round();
    let length = |a: usize, b: usize| (b - a) as f64 / SR as f64;
    let clipped = truth.iter().map(|(a, b)| length(*a, *b) - kept(*a, *b)).fold(0., f64::max);
    let left = ums.iter().map(|(_, a, b)| kept(*a, *b)).fold(0., f64::max);
    // A breath may go with the filler or stay with the next word, but not in part.
    let split: Vec<f64> = breaths.iter().map(|(a, b)| kept(*a, *b).min(length(*a, *b) - kept(*a, *b))).collect();
    let worst = split.iter().copied().fold(0., f64::max);
    println!("40 cuts at {}: most of a kept word lost {} ms, most of an um left {} ms, worst split breath {} ms of {} breaths, rough cuts {}",
        fps.unwrap_or("10 ms steps"), ms(clipped), ms(left), ms(worst), split.len(), all["rough_cuts"]);
    let made = good("preview", &d.path().join("p"), json!({ "edit": all["edit"], "sound": "pcm", "height": 72 }));
    // The last "um" ends the recording, so nothing is joined there.
    assert_eq!(made["cuts"], 39);
    (clipped, left, worst)
}

fn lines_name(round: usize) -> &'static str {
    ["lantern", "measure", "pencil", "window", "candle"][round % 5]
}
