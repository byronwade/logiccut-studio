//! Real synthetic speech (FFmpeg's built-in flite voice) laid out at known times.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

const STEP: usize = SR / 100;

fn db(sound: &[f32]) -> f32 {
    10. * (sound.iter().map(|x| x * x).sum::<f32>() / sound.len() as f32 + 1e-12).log10()
}

fn speak(dir: &Path, words: &str) -> Vec<f32> {
    let file = dir.join("say.wav");
    ffmpeg(&["-f", "lavfi", "-i", &format!("flite=text='{words}':voice=slt"), "-ar", "48000", text(&file)]);
    let mut sound = samples(&file, SR, 1);
    let peak = sound.iter().fold(0f32, |m, x| m.max(x.abs()));
    sound.iter_mut().for_each(|x| *x *= 0.7 / peak);
    let loud = |s: &&[f32]| db(s) > -50.;
    let from = sound.chunks(STEP).position(|c| loud(&c)).unwrap() * STEP;
    let to = sound.len() - sound.rchunks(STEP).position(|c| loud(&c)).unwrap() * STEP;
    sound[from..to].to_vec()
}

fn noise(length: usize, level: f32, seed: u64) -> Vec<f32> {
    let mut r = Random(seed);
    let mut low = 0.;
    // Hiss with the top rolled off, like a fan.
    let raw: Vec<f32> = (0..length).map(|_| { low += (r.next() as f32 - 0.5 - low) * 0.3; low }).collect();
    let gain = 10f32.powf((level - db(&raw)) / 20.);
    raw.iter().map(|x| x * gain).collect()
}

struct Scene {
    speech: Vec<f32>,
    /// Name, start, end in samples.
    parts: Vec<(&'static str, usize, usize)>,
}

const LINES: [&str; 6] = [
    "Welcome back to the workshop. Today we build a small wooden lantern",
    "First measure the four posts and mark each one with a pencil",
    "I almost never tell anyone this part",
    "She whispered softly so nobody else would hear",
    "Cut slowly and keep your fingers away from the blade",
    "Thank you for watching and have a lovely evening",
];

/// Loud and quiet lines with pauses of these lengths after each.
fn scene(dir: &Path, quiet_db: f32) -> Scene {
    let mut s = Scene { speech: vec![0.; SR * 2], parts: vec![] };
    let plan = [("loud", 0, 2.5), ("loud", 1, 0.5), ("quiet", 2, 1.6), ("quiet", 3, 3.0), ("loud", 4, 1.2), ("loud", 5, 2.0)];
    for (kind, line, pause) in plan {
        let mut voice = speak(dir, LINES[line]);
        if kind == "quiet" {
            voice.iter_mut().for_each(|x| *x *= 10f32.powf(quiet_db / 20.));
        }
        s.parts.push((kind, s.speech.len(), s.speech.len() + voice.len()));
        s.speech.extend(voice);
        s.speech.resize(s.speech.len() + (pause * SR as f64) as usize, 0.);
    }
    s
}

fn cuts(r: &Value) -> Vec<(usize, usize)> {
    r["op"]["times"].as_array().unwrap().iter().map(|t| {
        let at = |i: usize| (t[i].as_f64().unwrap() * SR as f64) as usize;
        (at(0), at(1))
    }).collect()
}

/// Cuts that a person is not asked to hear first. Also checks that every cut is either safe or
/// in the list, with its level.
fn unheard(r: &Value) -> Vec<(usize, usize)> {
    let empty = vec![];
    let list = r["needs_confirmation"]["listen"].as_array().unwrap_or(&empty);
    let silences = r["silences"].as_array().unwrap();
    assert_eq!(silences.iter().map(|s| &s["cut"]).collect::<Vec<_>>(), r["op"]["times"].as_array().unwrap().iter().collect::<Vec<_>>());
    assert_eq!(silences.iter().filter(|s| s["safe"] != true).map(|s| &s["cut"]).collect::<Vec<_>>(), list.iter().collect::<Vec<_>>());
    assert_eq!(has(r, "listen_first"), !list.is_empty());
    assert!(silences.iter().all(|s| s["loudest_db"].is_number() && s["above_quietest_db"].is_number()), "{r}");
    cuts(r).into_iter().zip(silences).filter(|(_, s)| s["safe"] == true).map(|(c, _)| c).collect()
}

/// Seconds between two times that are cut without asking.
fn slipped(r: &Value, from: f64, to: f64) -> f64 {
    let at = |t: f64| (t * SR as f64) as usize;
    unheard(r).iter().map(|c| c.1.min(at(to)).saturating_sub(c.0.max(at(from)))).sum::<usize>() as f64 / SR as f64
}

/// Time in ms, for each spoken part, that is cut although the clean voice there is as loud as the room.
fn lost(s: &Scene, room: f32, cuts: &[(usize, usize)]) -> Vec<(&'static str, usize)> {
    s.parts.iter().map(|(kind, a, b)| {
        let gone = (*a..b - STEP).step_by(STEP).filter(|i| {
            db(&s.speech[*i..i + STEP]) > room.max(-65.) && cuts.iter().any(|c| *i + STEP > c.0 && *i < c.1)
        }).count();
        (*kind, gone * 10)
    }).collect()
}

#[test]
fn quiet_speech_survives_and_long_silences_shrink() {
    let d = tempfile::tempdir().unwrap();
    for (name, room, quiet) in [
        ("studio", -75., -26.), ("home office", -60., -24.), ("noisy fan", -48., -14.), ("dead silence", -200., -30.),
    ] {
        let s = scene(d.path(), quiet);
        let room_sound = noise(s.speech.len(), room, 7);
        let mixed: Vec<f32> = s.speech.iter().zip(&room_sound).map(|(a, b)| a + b).collect();
        let file = d.path().join(format!("{name}.wav"));
        write_sound(&file, &mixed, "1", "pcm_s24le");
        let r = good("silence", &d.path().join(format!("{name}-s")), json!({ "file": file }));
        let c = cuts(&r);
        let l = lost(&s, room, &c);
        let shown: Vec<_> = r["silences"].as_array().unwrap().iter().map(|x| format!("{}-{}", x["start"], x["end"])).collect();
        println!("{name}: quiet speech {:.0} dB against room {room} dB, audible speech cut {l:?} ms, saved {} s, silences {shown:?}",
            db(&s.speech[s.parts[2].1..s.parts[2].2]), r["seconds_saved"]);
        assert!(l.iter().all(|p| p.1 == 0), "{name}: {l:?}");
        // A plain -35 dB gate as a control: the check must be able to notice lost speech.
        let mut gate = Vec::new();
        let mut from = 0;
        for run in mixed.chunks(STEP).map(|c| db(c) < -35.).collect::<Vec<_>>().chunk_by(|a, b| a == b) {
            if run[0] && run.len() > 75 {
                gate.push((from * STEP, (from + run.len()) * STEP));
            }
            from += run.len();
        }
        let control = lost(&s, room, &gate).iter().map(|p| p.1).sum::<usize>();
        println!("   a plain gate would cut {control} ms of speech");
        assert!(room > -50. || control > 1000, "{name}");
        // Five long silences, start and end included. The half-second pause is left alone.
        let pauses = [(0, s.parts[0].1), (s.parts[0].2, s.parts[1].1), (s.parts[2].2, s.parts[3].1), (s.parts[3].2, s.parts[4].1), (s.parts[4].2, s.parts[5].1), (s.parts[5].2, s.speech.len())];
        for (i, (a, b)) in pauses.iter().enumerate() {
            let cut: usize = c.iter().map(|c| c.1.min(*b).saturating_sub(c.0.max(*a))).sum();
            let left = (b - a - cut) as f64 / SR as f64;
            println!("   pause {i}: {:.2} s becomes {left:.2} s", (b - a) as f64 / SR as f64);
            assert!((0.1..=0.65).contains(&left), "{name} pause {i} left {left}");
        }
        assert!(!c.iter().any(|c| c.0 < s.parts[2].1 && c.1 > s.parts[1].2), "{name}: the short pause was cut");

        // Below -63 dB a steady room can go without asking.
        let safe = unheard(&r).len();
        println!("   {safe} of {} cuts are safe", c.len());
        assert_eq!(safe, if room < -63. { c.len() } else { 0 }, "{name}: {}", r["silences"]);

        // Make the cuts and listen for every line again in the result.
        let edit = good("edit", &d.path().join(format!("{name}-e")), json!({ "file": file, "ops": [r["op"]], "levels": r["levels"] }));
        assert_eq!(edit["rough_cuts"], json!([]), "{name}");
        let made = good("preview", &d.path().join(format!("{name}-p")), json!({ "edit": edit["edit"], "sound": "pcm" }));
        let heard = samples(Path::new(made["output"].as_str().unwrap()), SR, 1);
        let mut from = 0;
        for (kind, a, b) in &s.parts {
            // The start and the end of each line, so nothing between went missing either.
            let find = |piece: &[f32], from: usize| {
                let coarse = (from..heard.len() - piece.len()).step_by(8).map(|i| {
                    let v: f32 = piece.iter().step_by(16).zip(heard[i..].iter().step_by(16)).map(|(a, b)| (a - b).powi(2)).sum();
                    (v, i)
                }).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap().1;
                (coarse.saturating_sub(8)..coarse + 8).find(|i| heard[*i..].iter().zip(piece).all(|(a, b)| (a - b).abs() < 1e-5))
            };
            let first = find(&mixed[*a..a + 4000], from).unwrap_or_else(|| panic!("{name}: the start of a {kind} line is missing"));
            let last = find(&mixed[b - 4000..*b], first).unwrap_or_else(|| panic!("{name}: the end of a {kind} line is missing"));
            assert_eq!(last - first, b - 4000 - a, "{name}: a {kind} line was shortened");
            from = last;
        }
    }
}

#[test]
fn noise_that_changes_music_and_opposite_channels() {
    let d = tempfile::tempdir().unwrap();
    let s = scene(d.path(), -10.);
    let half = s.parts[3].1 - SR;
    // An air conditioner starts in the middle.
    let mut room = noise(s.speech.len(), -65., 3);
    room[half..].iter_mut().zip(noise(s.speech.len() - half, -45., 4)).for_each(|(a, b)| *a += b);
    let mixed: Vec<f32> = s.speech.iter().zip(&room).map(|(a, b)| a + b).collect();
    let file = d.path().join("change.wav");
    write_sound(&file, &mixed, "1", "pcm_s24le");
    let r = good("silence", &d.path().join("change"), json!({ "file": file }));
    println!("changing noise: saved {} s, lost {:?}", r["seconds_saved"], lost(&s, -45., &cuts(&r)));
    assert!(lost(&s, -45., &cuts(&r)).iter().all(|p| p.1 == 0));
    assert!(r["seconds_saved"].as_f64().unwrap() > 5.);

    // The same voice in opposite phase vanishes in a mono mix. It must still count as sound.
    let stereo: Vec<f32> = s.speech.iter().zip(noise(s.speech.len(), -65., 5)).flat_map(|(a, n)| [a + n, n - a]).collect();
    let file = d.path().join("opposite.wav");
    write_sound(&file, &stereo, "2", "pcm_s24le");
    let r = good("silence", &d.path().join("opposite"), json!({ "file": file }));
    println!("opposite channels: saved {} s, lost {:?}", r["seconds_saved"], lost(&s, -60., &cuts(&r)));
    assert!(lost(&s, -60., &cuts(&r)).iter().all(|p| p.1 == 0));

    // Nothing here is a silence.
    let long = s.speech.len() as f64 / SR as f64;
    for (name, graph) in [
        ("music under speech", "aevalsrc='0.12*(sin(2*PI*220*t)+sin(2*PI*277*t)+sin(2*PI*330*t))*(0.6+0.4*sin(2*PI*2*t))'"),
        ("steady music alone", "aevalsrc='0.1*(sin(2*PI*220*t)+sin(2*PI*277*t))'"),
        ("loud hiss alone", "anoisesrc=a=0.1:seed=2"),
    ] {
        let bed = d.path().join("bed.wav");
        ffmpeg(&["-f", "lavfi", "-i", &format!("{graph}:d={long}"), "-ar", "48000", "-ac", "1", text(&bed)]);
        let bed = samples(&bed, SR, 1);
        let with = if name.contains("under") { 1. } else { 0. };
        let mixed: Vec<f32> = s.speech.iter().zip(bed.iter().chain(std::iter::repeat(&0.))).map(|(a, b)| a * with + b).collect();
        let file = d.path().join("m.wav");
        write_sound(&file, &mixed[..bed.len().min(mixed.len())], "1", "pcm_s24le");
        let r = good("silence", &d.path().join(name), json!({ "file": file }));
        println!("{name}: {} cuts, note {}", r["silences"].as_array().unwrap().len(), r["note"]);
        assert_eq!(r["silences"], json!([]), "{name}");
        assert!(r["note"].is_string());
    }
}

/// A chosen pause length is what remains, and protected pauses are not touched.
#[test]
fn pauses_follow_the_settings() {
    let d = tempfile::tempdir().unwrap();
    let (mut sound, mut at) = (noise(SR * 20, -65., 9), Vec::new());
    let voice = speak(d.path(), LINES[4]);
    for start in [1., 7.5, 14.] {
        let a = (start * SR as f64) as usize;
        sound[a..a + voice.len()].iter_mut().zip(&voice).for_each(|(x, v)| *x += v);
        at.push((a, a + voice.len()));
    }
    let file = d.path().join("a.wav");
    write_sound(&file, &sound, "1", "pcm_s24le");
    let secs = |i: usize| i as f64 / SR as f64;
    let words: Vec<_> = at.iter().zip(["one", "two.", "three"]).map(|((a, b), t)| json!({ "text": t, "start": secs(*a), "end": secs(*b) })).collect();
    let r = good("silence", &d.path().join("r"), json!({ "file": file, "words": words, "keep_pause": 0.3, "sentence_pause": 0.9 }));
    let kept: Vec<f64> = r["silences"].as_array().unwrap().iter().map(|s| s["pause_kept"].as_f64().unwrap()).collect();
    println!("kept pauses {kept:?}");
    assert!((kept[1] - 0.3).abs() < 0.011 && (kept[2] - 0.9).abs() < 0.011, "{r}");
    let (a, b) = (secs(at[0].1), secs(at[1].0));
    let r = good("silence", &d.path().join("p"), json!({ "file": file, "protect": [[a, b]] }));
    assert!(r["op"]["times"].as_array().unwrap().iter().all(|t| t[1].as_f64().unwrap() <= a || t[0].as_f64().unwrap() >= b));
    assert_eq!(r["silences"].as_array().unwrap().len(), 3);
}

/// One broken sample in a float recording must not turn the rest of the speech into silence.
#[test]
fn one_broken_sample_does_not_hide_the_speech_after_it() {
    let d = tempfile::tempdir().unwrap();
    let (mut sound, list) = babble(20., 4);
    let clean = d.path().join("clean.wav");
    write_sound(&clean, &sound, "1", "pcm_f32le");
    let spoken = |file: &Path, out: &str| -> f64 {
        let r = good("silence", &d.path().join(out), json!({ "file": file }));
        list.iter().flat_map(|w| {
            let (a, b) = (w["start"].as_f64().unwrap(), w["end"].as_f64().unwrap());
            cuts(&r).into_iter().map(|(x, y)| (x as f64 / SR as f64, y as f64 / SR as f64)).map(move |(x, y)| (y.min(b) - x.max(a)).max(0.))
        }).sum()
    };
    let control = spoken(&clean, "c");
    assert!(control < 0.1, "{control}");
    for (i, bad) in [f32::NAN, f32::INFINITY, 1e30].into_iter().enumerate() {
        sound[3 * SR] = bad;
        let broken = d.path().join(format!("broken{i}.wav"));
        write_sound(&broken, &sound, "1", "pcm_f32le");
        let lost = spoken(&broken, &format!("b{i}"));
        assert!(lost < 0.1, "{lost:.1} s of words would be cut after one broken sample, {control:.1} s without it");
    }
}

/// One short line in five quiet minutes. The room is 40 dB below the voice.
#[test]
fn a_mostly_silent_recording_is_not_called_noisy() {
    let d = tempfile::tempdir().unwrap();
    let mut r = Random(3);
    let mut sound: Vec<f32> = (0..300 * SR).map(|_| (r.next() - 0.5) as f32 * 0.002).collect();
    let (voice, words) = babble(4., 9);
    sound[120 * SR..124 * SR].copy_from_slice(&voice);
    let src = d.path().join("a.wav");
    write_sound(&src, &sound, "1", "pcm_s16le");
    // Nearly all of it would go, so first there is only a question.
    let r = good("silence", &d.path().join("q"), json!({ "file": src }));
    assert_eq!((&r["op"]["times"], &r["silences"], &r["seconds_saved"]), (&json!([]), &json!([]), &json!(0.)));
    assert!(r["needs_confirmation"]["seconds"].as_f64().unwrap() > 250. && r["note"].as_str().unwrap().contains("Confirm"), "{r}");
    let r = good("silence", &d.path().join("s"), json!({ "file": src, "confirm_large_cut": true }));
    assert!(r["needs_confirmation"].is_null() && unheard(&r).len() == 2, "{r}");
    assert!(r["seconds_saved"].as_f64().unwrap() > 250., "saved {} s, note {}", r["seconds_saved"], r["note"]);
    let lost: f64 = words.iter().flat_map(|w| {
        let (a, b) = (120. + w["start"].as_f64().unwrap(), 120. + w["end"].as_f64().unwrap());
        cuts(&r).into_iter().map(move |(x, y)| ((y as f64 / SR as f64).min(b) - (x as f64 / SR as f64).max(a)).max(0.))
    }).sum();
    println!("5 minutes with one 4 s line: saved {} s, {lost:.3} s of words cut", r["seconds_saved"]);
    assert!(lost < 0.05, "{lost}");
}

/// The finished step goes straight to `edit`, so it has to be one that `edit` accepts.
#[test]
fn a_muted_recording_does_not_suggest_cutting_everything() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("muted.wav");
    write_sound(&src, &vec![0.; 10 * SR], "1", "pcm_s16le");
    let r = good("silence", &d.path().join("s"), json!({ "file": src }));
    assert!(r["note"].as_str().unwrap().contains("No sound was found"), "{r}");
    let edit = job("edit", &d.path().join("e"), json!({ "file": src, "ops": [r["op"]] }));
    assert!(edit["error"].is_null(), "suggested {} and then: {}", r["op"], edit["error"]);
}

/// Seconds of steady music that would be cut when noise 20 dB louder plays over it.
fn music_lost(noise: f64) -> f64 {
    let d = tempfile::tempdir().unwrap();
    let music = |i: usize| { let t = i as f32 / SR as f32 * std::f32::consts::TAU; 0.02 * ((220. * t).sin() + (277. * t).sin()) };
    let mut sound: Vec<f32> = (0..60 * SR).map(music).collect();
    let mut r = Random(5);
    sound[30 * SR..][..(noise * SR as f64) as usize].iter_mut().for_each(|x| *x += (r.next() - 0.5) as f32);
    let file = d.path().join("bang.wav");
    write_sound(&file, &sound, "1", "pcm_s24le");
    // Confirmed, so that only knowing music from silence can save it.
    let r = good("silence", &d.path().join("s"), json!({ "file": file, "confirm_large_cut": true }));
    r["seconds_saved"].as_f64().unwrap()
}

/// Steady music stays when a bang is louder than it.
#[test]
fn a_bang_does_not_turn_music_into_silence() {
    assert_eq!([0.2, 0.5, 1.].map(music_lost), [0.; 3]);
}

#[test]
fn longer_loud_sound_does_not_turn_music_into_silence() {
    assert_eq!(music_lost(3.), 0.);
    assert_eq!(music_lost(20.), 0.);
}

/// Loud speech, then 12 s of a background, then 6 s of a quiet room, and speech again.
/// Returns the result and the seconds cut from the background and from the quiet room. The start
/// of a new background counts as sound for a second or so, which keeps a little more of it.
fn background(dir: &Path, name: &str, graph: &str, level: f32, more: Value) -> (Value, f64, f64) {
    let (mut voice, _) = babble(12., 8);
    // Made-up speech comes with a room of its own. The only room here is the one added below.
    voice.iter_mut().filter(|x| x.abs() <= 0.001).for_each(|x| *x = 0.);
    let peak = voice.iter().fold(0f32, |m, x| m.max(x.abs()));
    let bed = dir.join("bed.wav");
    ffmpeg(&["-f", "lavfi", "-i", graph, "-t", "12", "-ar", "48000", "-ac", "1", text(&bed)]);
    let bed = samples(&bed, SR, 1);
    let gain = 10f32.powf((level - db(&bed)) / 20.);
    let mut sound: Vec<f32> = voice.iter().map(|x| x * 0.7 / peak).collect();
    sound.extend(bed.iter().map(|x| x * gain));
    sound.resize(30 * SR, 0.);
    sound.extend(voice.iter().map(|x| x * 0.7 / peak));
    sound.iter_mut().zip(noise(42 * SR, -70., 6)).for_each(|(x, n)| *x += n);
    let file = dir.join(format!("{name}.wav"));
    write_sound(&file, &sound, "1", "pcm_s24le");
    let mut c = json!({ "file": file, "confirm_large_cut": true });
    c.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let r = good("silence", &dir.join(format!("{name}-{level}-{}", more.as_object().unwrap().len())), c);
    let gone = |a: usize, b: usize| cuts(&r).iter().map(|c| c.1.min(b).saturating_sub(c.0.max(a))).sum::<usize>() as f64 / SR as f64;
    let (music, quiet) = (gone(12 * SR, 24 * SR), gone(24 * SR, 30 * SR));
    println!("{name} at {level} dB: {music:.2} of 12 s cut, {quiet:.2} of 6 s of quiet room cut, {}", r["warnings"]);
    (r, music, quiet)
}

fn has(r: &Value, code: &str) -> bool {
    r["warnings"].as_array().unwrap().iter().any(|w| w["code"] == code)
}

const MUSIC: [(&str, &str); 4] = [
    ("two notes", "aevalsrc='sin(2*PI*220*t)+sin(2*PI*277*t)'"),
    ("chords", "aevalsrc='sin(2*PI*t*110*pow(2,floor(mod(t,4))*5/12))+sin(2*PI*t*165*pow(2,floor(mod(t,4))*5/12))+sin(2*PI*t*277.2*pow(2,floor(mod(t,4))*5/12))'"),
    ("vibrato", "aevalsrc='sin(2*PI*660*t+4*sin(2*PI*5.5*t))+0.5*sin(2*PI*1320*t+8*sin(2*PI*5.5*t))'"),
    ("plucked", "aevalsrc='exp(-4*mod(t,0.25))*sin(2*PI*t*220*pow(2,floor(mod(t*4,4))*4/12))'"),
];

/// Music under half of the file, so asking for confirmation plays no part.
#[test]
fn background_music_is_kept_and_the_quiet_after_it_is_cut() {
    let d = tempfile::tempdir().unwrap();
    for (name, graph) in MUSIC {
        for level in [-34., -45., -55.] {
            let (r, music, quiet) = background(d.path(), name, graph, level, json!({}));
            assert!(music < 0.05, "{name} at {level}: {music} s of music cut");
            assert!(quiet > 5., "{name} at {level}: only {quiet} s of the quiet room cut");
            // Plucked notes stand out so far that they count as sound anyway.
            assert!(name == "plucked" || !has(&r, "loud_background_kept") && has(&r, "music_kept") && r["background_sound"][0]["kind"] == "music", "{r}");
        }
    }
}

/// Softer music may be cut, and a person can choose to cut any. Neither happens without a word.
#[test]
fn music_is_never_cut_without_asking() {
    let d = tempfile::tempdir().unwrap();
    let (r, music, _) = background(d.path(), "chosen", MUSIC[0].1, -34., json!({ "cut_music": true }));
    assert!(music > 10. && has(&r, "cuts_music"), "{r}");
    for (name, graph) in MUSIC {
        for level in [-63., -68.] {
            let (r, music, _) = background(d.path(), name, graph, level, json!({}));
            println!("{name} at {level}: {music} s cut");
            assert!(slipped(&r, 12., 24.) < 0.05, "{name} at {level}: {r}");
        }
    }
}

fn made(length: f64, sound: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..(length * SR as f64) as usize).map(|i| sound(i as f64 / SR as f64) as f32).collect()
}

/// 12 s of a background between two spoken parts and followed by a quiet room, as the levels of
/// left and right. Returns the result and the seconds cut from the background.
fn between_speech(dir: &Path, name: &str, room: f32, left: &[f32], right: &[f32]) -> (Value, f64) {
    let voice: Vec<f32> = LINES.iter().flat_map(|l| speak(dir, l)).take(15 * SR).collect();
    assert_eq!(voice.len(), 15 * SR);
    let side = |bed: &[f32], seed: u64| {
        let mut s = voice.clone();
        s.extend(bed);
        s.resize(43 * SR, 0.);
        s.extend(&voice);
        s.iter_mut().zip(noise(58 * SR, room, seed)).for_each(|(x, n)| *x += n);
        s
    };
    let both: Vec<f32> = side(left, 6).into_iter().zip(side(right, 7)).flat_map(|(a, b)| [a, b]).collect();
    let file = dir.join(format!("{name}.wav"));
    write_sound(&file, &both, "2", "pcm_s24le");
    let r = good("silence", &dir.join(name), json!({ "file": file, "confirm_large_cut": true }));
    let gone = cuts(&r).iter().map(|c| c.1.min(27 * SR).saturating_sub(c.0.max(15 * SR))).sum::<usize>() as f64 / SR as f64;
    println!("{name}: {gone:.2} of 12 s cut, {}", r["warnings"]);
    (r, gone)
}

fn at(level: f32, sound: &[f32]) -> Vec<f32> {
    let gain = 10f32.powf((level - db(sound)) / 20.);
    sound.iter().map(|x| x * gain).collect()
}

fn faded(sound: &[f32]) -> Vec<f32> {
    let n = sound.len() as f32;
    sound.iter().enumerate().map(|(i, x)| x * (2. * (1. - i as f32 / n)).min(1.)).collect()
}

const TURN: f64 = std::f64::consts::TAU;

/// Deep, quick, distorted, fading, plucked and treble music can still be cut, but a person is
/// asked to hear it first. A soft end is not hidden by the long quiet after it.
#[test]
fn cuts_that_hold_music_are_listed() {
    let d = tempfile::tempdir().unwrap();
    let deep = |hertz: f64| made(12., move |t| (TURN * hertz * t).sin());
    let saw = |f: f64, t: f64| 2. * (t * f).fract() - 1.;
    let chord = made(12., |t| (8. * (saw(82.4, t) + saw(123.6, t) + saw(164.8, t))).tanh());
    let quick = made(12., |t| {
        let (n, u) = ((t / 0.1) as usize, t % 0.1);
        let hertz = [262., 330., 392., 523., 659., 523., 392., 330.][n % 8];
        (1..4).map(|h| (TURN * hertz * h as f64 * u).sin() / h as f64).sum::<f64>() * (u.min(0.1 - u) / 0.004).min(1.)
    });
    let pluck = made(12., |t| if t < 5. { 0. } else { (TURN * 392. * t).sin() * (-6. * (t - 5.)).exp() });
    let mut missed = Vec::new();
    for (name, sound) in [
        ("bass-54", at(-54., &deep(55.))), ("bass-68", at(-68., &deep(31.))), ("low-bass-48-fade", faded(&at(-48., &deep(41.)))),
        ("chord-42", at(-42., &chord)), ("chord-58", at(-58., &chord)), ("pluck", at(-86., &pluck)),
        ("quick-64", at(-64., &quick)), ("quick-70", at(-70., &quick)), ("treble-50", at(-50., &deep(9000.))), ("whistle-64", at(-64., &deep(16_500.))),
    ] {
        let (r, gone) = between_speech(d.path(), name, -72., &sound, &sound);
        let slip = slipped(&r, 15., 27.);
        // The pluck is in one place. The quiet before and after it may be cut.
        if gone > 0.05 && slip > 0.05 && (name != "pluck" || slipped(&r, 20., 20.3) > 0.) {
            missed.push(format!("{name}: {slip:.2} s, {}", r["silences"]));
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}

/// Notes or a fading wash on the right, and louder hiss on the left all the time.
#[test]
fn hiss_in_one_channel_hides_nothing_in_the_other() {
    let d = tempfile::tempdir().unwrap();
    let notes = made(12., |t| (TURN * 220. * t).sin() + (TURN * 277. * t).sin());
    for (name, sound) in [("notes-50", at(-50., &notes)), ("notes-66", at(-66., &notes)), ("wash-60", faded(&noise(12 * SR, -60., 13)))] {
        let mut hiss = vec![0.; 58 * SR];
        hiss.iter_mut().zip(noise(58 * SR, -56., 11)).for_each(|(h, n)| *h = n);
        let voice = LINES.iter().flat_map(|l| speak(d.path(), l)).take(15 * SR).collect::<Vec<_>>();
        let quiet = noise(58 * SR, -76., 12);
        let both: Vec<f32> = (0..58 * SR).flat_map(|i| {
            let v = if i < 15 * SR { voice[i] } else if i >= 43 * SR { voice[i - 43 * SR] } else { 0. };
            let bed = if (15 * SR..27 * SR).contains(&i) { sound[i - 15 * SR] } else { 0. };
            [v + hiss[i], v + bed + quiet[i]]
        }).collect();
        let file = d.path().join(format!("{name}.wav"));
        write_sound(&file, &both, "2", "pcm_s24le");
        let r = good("silence", &d.path().join(name), json!({ "file": file, "confirm_large_cut": true }));
        println!("{name}: {}", r["silences"]);
        assert!(slipped(&r, 15., 27.) < 0.05, "{r}");
        // The hiss alone would be listed too, so check that the rise is found beside it.
        let before = |s: &&Value| s["cut"][0].as_f64().unwrap() < 26.;
        assert!(r["silences"].as_array().unwrap().iter().filter(before).all(|s| s["above_quietest_db"].as_f64().unwrap() > 8.), "{r}");
    }
}

/// Without notes nobody can tell a wash from a room, but it is louder than the quietest moment.
#[test]
fn a_wash_that_fades_is_never_called_safe() {
    let d = tempfile::tempdir().unwrap();
    for (level, seed, room) in [(-45., 21, -72.), (-54., 23, -72.), (-54., 24, -70.), (-54., 25, -66.), (-58., 26, -70.), (-62., 27, -72.)] {
        let swell = |t: f64| (1. + 0.6 * (TURN * 0.5 * t).sin()) * t.min(1.).min((12. - t) / 6.);
        let mut wash = at(level, &noise(12 * SR, -20., seed));
        wash.iter_mut().enumerate().for_each(|(i, x)| *x *= swell(i as f64 / SR as f64) as f32);
        let (r, gone) = between_speech(d.path(), &format!("swell{level}-{seed}"), room, &wash, &wash);
        // The last second is as soft as the room.
        assert!(gone > 0.3 && slipped(&r, 15., 26.) < 0.05, "{level} over {room}: {}", r["silences"]);
    }
}

/// Speech in the middle channel and a sound in the deep bass channel, which a mix to stereo loses.
#[test]
fn the_deep_bass_channel_is_heard() {
    let d = tempfile::tempdir().unwrap();
    let voice: Vec<f32> = LINES.iter().flat_map(|l| speak(d.path(), l)).take(10 * SR).collect();
    for (layout, count, speaks, deep) in [("2.1", 3, 0, 2), ("5.1", 6, 2, 3), ("7.1", 8, 2, 3)] {
        for level in [-15., -35., -50., -66.] {
            let tone = at(level, &made(12., |t| (TURN * 50. * t).sin()));
            let mut sound = Vec::new();
            let rooms: Vec<Vec<f32>> = (0..count).map(|c| noise(40 * SR, -78., 40 + c as u64)).collect();
            for i in 0..40 * SR {
                for (c, room) in rooms.iter().enumerate() {
                    let v = if i % (30 * SR) < 10 * SR && c == speaks { voice[i % (30 * SR)] } else { 0. };
                    let t = if (10 * SR..22 * SR).contains(&i) && c == deep { tone[i - 10 * SR] } else { 0. };
                    sound.push(v + t + room[i]);
                }
            }
            let (raw, file) = (d.path().join("lfe.raw"), d.path().join(format!("{layout}{level}.wav")));
            std::fs::write(&raw, sound.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()).unwrap();
            ffmpeg(&["-f", "f32le", "-ar", "48000", "-channel_layout", layout, "-i", text(&raw), "-c:a", "pcm_s24le", text(&file)]);
            let r = good("silence", &d.path().join(format!("{layout}{level}-s")), json!({ "file": file, "confirm_large_cut": true }));
            println!("{layout} at {level} dB: {}", r["silences"]);
            assert!(slipped(&r, 10., 22.) < 0.05, "{layout} {level}: {r}");
            let loudest = r["silences"].as_array().unwrap().iter().map(|s| s["loudest_db"].as_f64().unwrap()).fold(-200., f64::max);
            assert!(cuts(&r).iter().all(|c| c.0 > 22 * SR) || (loudest - level as f64).abs() < 1.5, "{loudest} for {level}");
        }
    }
}

/// The same sound in every pause is its own quietest moment, and one pause alone has nothing to
/// be compared with. A recording with a silent gap has a quieter moment than its room.
#[test]
fn what_cannot_be_compared_is_not_called_safe() {
    let d = tempfile::tempdir().unwrap();
    let voice: Vec<f32> = LINES.iter().flat_map(|l| speak(d.path(), l)).take(15 * SR).collect();
    // Speech without any gap: the same second over and over, with its pauses filled.
    let solid: Vec<f32> = noise(10 * SR, -20., 3).iter().enumerate().map(|(i, x)| x * (1. + (i as f32 / 4000.).sin())).collect();
    for (name, speech, pauses, bed, safe) in [("every pause", &voice, 4, -58., false), ("one pause", &solid, 1, -66., false), ("a room", &voice, 4, -68., true)] {
        let mut sound = speech.clone();
        for _ in 0..pauses {
            sound.resize(sound.len() + 4 * SR, 0.);
            sound.extend(speech);
        }
        let length = sound.len();
        if name == "one pause" {
            let wash = noise(4 * SR, bed, 5);
            sound[10 * SR..14 * SR].copy_from_slice(&wash);
        } else {
            sound.iter_mut().zip(noise(length, bed, 5)).for_each(|(x, n)| *x += n);
        }
        // A steady offset is not a sound.
        sound.iter_mut().for_each(|x| *x += 0.01);
        let file = d.path().join("c.wav");
        write_sound(&file, &sound, "1", "pcm_s24le");
        let r = good("silence", &d.path().join(name), json!({ "file": file }));
        let (all, free) = (cuts(&r).len(), unheard(&r).len());
        println!("{name}: {free} of {all} safe, {}", r["silences"]);
        assert!(all >= pauses && free == if safe { all } else { 0 }, "{r}");
        if name == "a room" {
            // Zeros before the first sound and after the last are not a quieter room.
            let padded = [vec![0.; SR], sound.clone(), vec![0.; SR]].concat();
            write_sound(&file, &padded, "1", "pcm_s24le");
            let r = good("silence", &d.path().join("padded"), json!({ "file": file }));
            assert!(unheard(&r).len() >= pauses, "{r}");
            sound[length / 2..length / 2 + SR].fill(0.);
            write_sound(&file, &sound, "1", "pcm_s24le");
            let r = good("silence", &d.path().join("gap"), json!({ "file": file }));
            assert!(unheard(&r).len() < cuts(&r).len(), "{r}");
        }
    }
}

/// Room noise is no music. It is cut, after asking when it is not the quietest room here, unless it is really loud.
#[test]
fn room_noise_is_still_silence() {
    let d = tempfile::tempdir().unwrap();
    for (name, graph) in [
        ("hiss", "anoisesrc=c=white:seed=1"), ("pink", "anoisesrc=c=pink:seed=2"), ("rumble", "anoisesrc=c=brown:seed=3"),
        ("fan", "anoisesrc=c=white:seed=4,lowpass=f=400"), ("narrow", "anoisesrc=c=white:seed=5,bandpass=f=1000:width_type=h:w=300"),
    ] {
        for level in [-66., -57., -47.] {
            let (r, gone, quiet) = background(d.path(), name, graph, level, json!({}));
            assert!(gone > 10. && quiet > 5. && r["background_sound"] == json!([]), "{name} at {level}: {r}");
            assert!(!has(&r, "music_kept"), "{r}");
            // Next to it nothing changes: the short pauses between words need no listening.
            assert!(slipped(&r, 31., 42.) > 0.3, "{r}");
            // It could also be music without clear notes, so a person is asked to listen.
            assert!(slipped(&r, 12., 24.) < 0.05, "{name} at {level}: {}", r["silences"]);
        }
    }
    let (r, gone, quiet) = background(d.path(), "hiss", "anoisesrc=c=white:seed=1", -30., json!({}));
    assert!(gone < 0.05 && quiet > 5. && has(&r, "loud_background_kept"), "{r}");
}

/// A change from mono to stereo must not move the silences after it.
#[test]
fn a_channel_change_keeps_silences_in_place() {
    let d = tempfile::tempdir().unwrap();
    let mut lists = Vec::new();
    for (name, channels) in [("same.ts", "1"), ("changed.ts", "2")] {
        let (file, _, words) = two_halves(d.path(), name, "128:72", channels);
        let r = good("silence", &d.path().join(format!("s-{name}")), json!({ "file": file, "min_silence": 0.4, "keep_pause": 0.1, "sentence_pause": 0.1 }));
        let lost: f64 = words.iter().flat_map(|w| {
            let (a, b) = (w["start"].as_f64().unwrap() + 0.03, w["end"].as_f64().unwrap() - 0.03);
            cuts(&r).into_iter().map(move |(x, y)| ((y as f64 / SR as f64).min(b) - (x as f64 / SR as f64).max(a)).max(0.))
        }).sum();
        assert!(lost < 0.05, "{name}: {lost} s of words cut");
        lists.push(cuts(&r));
    }
    println!("{} silences, {} in the second half", lists[0].len(), lists[0].iter().filter(|c| c.0 > 10 * SR).count());
    assert!(lists[0].iter().any(|c| c.0 > 11 * SR) && lists[0].len() == lists[1].len(), "{lists:?}");
    assert!(lists[0].iter().zip(&lists[1]).all(|(a, b)| a.0.abs_diff(b.0) < SR / 20 && a.1.abs_diff(b.1) < SR / 20), "{lists:?}");
}

/// 10 s of speech, 12 s that hold `sound`, 6 s of the room, 6 s of speech and 4 s of the room, as
/// one track. The last pause is there to compare the first one with.
fn track(voice: Option<&[f32]>, sound: Option<&[f32]>, room: f32, seed: u64) -> Vec<f32> {
    let mut t = if room < -150. { vec![0.; 38 * SR] } else { noise(38 * SR, room, seed) };
    for (from, part) in [(0, voice), (28 * SR, voice.map(|v| &v[..6 * SR])), (10 * SR, sound)] {
        t[from..].iter_mut().zip(part.unwrap_or(&[])).for_each(|(t, x)| *t += x);
    }
    t
}

fn lines(dir: &Path) -> Vec<f32> {
    LINES.iter().flat_map(|l| speak(dir, l)).take(10 * SR).collect()
}

/// One file with any channels, given as one list of samples each and FFmpeg's name for the layout.
fn write_channels(file: &Path, channels: &[Vec<f32>], layout: &str, codec: &str) {
    let raw = file.with_extension("raw");
    std::fs::write(&raw, (0..channels[0].len()).flat_map(|i| channels.iter().flat_map(move |c| c[i].to_le_bytes())).collect::<Vec<_>>()).unwrap();
    ffmpeg(&["-f", "f32le", "-ar", "48000", "-channel_layout", layout, "-i", text(&raw), "-c:a", codec, text(file)]);
}

/// Recorders and capture programs save each voice as a track of its own. A cut takes time out of
/// all of them.
#[test]
fn a_cut_is_safe_only_when_every_sound_track_is_quiet() {
    let d = tempfile::tempdir().unwrap();
    let voice = lines(d.path());
    let guest = at(-17., &voice[..3 * SR]);
    let hum = at(-70., &made(12., |t| (TURN * 220. * t).sin()));
    let p = |name: &str| d.path().join(name);
    for (name, sound) in [
        ("host", track(Some(&voice), None, -72., 1)), ("guest", track(None, Some(&guest), -70., 2)), ("hum", track(None, Some(&hum), -78., 3)),
        ("empty", track(None, None, -75., 4)), ("unused", track(None, None, -200., 5)), ("short", track(None, None, -75., 6)[..12 * SR].to_vec()),
    ] {
        write_sound(&p(&format!("{name}.wav")), &sound, "1", "pcm_s24le");
    }
    let join = |name: &str, tracks: &[&str]| {
        let files: Vec<_> = tracks.iter().map(|t| p(&format!("{t}.wav"))).collect();
        let maps: Vec<_> = (0..tracks.len()).map(|i| i.to_string()).collect();
        let mut args: Vec<&str> = files.iter().flat_map(|f| ["-i", text(f)]).collect();
        args.extend(maps.iter().flat_map(|m| ["-map", m]));
        let file = p(name);
        args.extend(["-c:a", "flac", text(&file)]);
        ffmpeg(&args);
        file
    };
    let ask = |file: &Path, track: usize| good("silence", &p(&format!("{}-{track}", file.file_stem().unwrap().to_str().unwrap())), json!({ "file": file, "track": track, "confirm_large_cut": true }));

    for (name, tracks, chosen, other) in [("guest", ["host", "empty", "guest"], 0, 2), ("first", ["guest", "host", "empty"], 1, 0), ("tone", ["host", "hum", "empty"], 0, 1)] {
        let r = ask(&join(&format!("{name}.mka"), &tracks), chosen);
        println!("{name}: {} {}", r["silences"], r["warnings"]);
        assert!(slipped(&r, 10., if name == "tone" { 22. } else { 13. }) == 0. && has(&r, "sound_on_other_tracks"), "{r}");
        let hit = r["silences"].as_array().unwrap().iter().find(|s| s["cut"][0].as_f64().unwrap() < 13. && s["cut"][1].as_f64().unwrap() > 10.).unwrap();
        assert_eq!(hit["sound_on_tracks"], json!([other]), "{r}");
        assert!(name == "tone" || hit["loudest_db"].as_f64().unwrap() > -25., "{r}");
    }

    // Quiet tracks change nothing: one with a room, one never used and one that ends early.
    let r = ask(&join("quiet.mka", &["host", "empty", "unused", "short"]), 0);
    assert!(!cuts(&r).is_empty() && unheard(&r) == cuts(&r) && r["warnings"] == json!([]) && r["tracks_checked"] == json!([0, 1, 2, 3]), "{r}");

    // A track that cannot be read, or that ends before it should, is named, and nothing is called safe.
    for (name, tracks, was, now) in [("unreadable", ["host", "empty"], "A_FLAC", "A_NONE"), ("damaged", ["host", "short"], "00:00:12", "00:00:38")] {
        let file = join(&format!("{name}.mka"), &tracks);
        let mut data = std::fs::read(&file).unwrap();
        let last = data.windows(was.len()).rposition(|w| w == was.as_bytes()).unwrap();
        data[last..last + was.len()].copy_from_slice(now.as_bytes());
        std::fs::write(&file, data).unwrap();
        let r = ask(&file, 0);
        assert!(!cuts(&r).is_empty() && unheard(&r).is_empty() && has(&r, "tracks_not_checked") && r["tracks_not_checked"] == json!([1]), "{name}: {r}");
    }
}

/// The same recording made at a low level and turned up later. Its own room is the measure.
#[test]
fn a_low_recording_is_judged_by_its_own_room() {
    let d = tempfile::tempdir().unwrap();
    let voice = at(-52., &lines(d.path()));
    // A whisper follows the voice, and a wash of steady noise fades in and stays.
    let whisper: Vec<f32> = noise(voice.len(), -20., 8).iter().zip(&voice).map(|(n, v)| n * (0.0002 + v.abs())).collect();
    let mut wash = noise(12 * SR, -84., 9);
    wash.iter_mut().enumerate().for_each(|(i, x)| *x *= (i as f32 / SR as f32).min(1.));
    let [whisper, nothing] = [at(-75., &whisper[..3 * SR]), vec![]];
    for (name, sound) in [("whisper", &whisper), ("wash", &wash), ("room", &nothing)] {
        let mut lists = Vec::new();
        for up in [0., 20.] {
            let gain = 10f32.powf(up / 20.);
            let sound: Vec<f32> = track(Some(&voice), Some(sound), -97., 10).iter().map(|x| x * gain).collect();
            let file = d.path().join(format!("{name}{up}.wav"));
            write_sound(&file, &sound, "1", "pcm_f32le");
            let r = good("silence", &d.path().join(format!("{name}{up}-s")), json!({ "file": file, "confirm_large_cut": true }));
            println!("{name} +{up} dB: {}", r["silences"]);
            match name {
                "whisper" => assert!(cuts(&r).iter().all(|c| c.1 <= 10 * SR || c.0 >= 13 * SR), "the whisper is cut: {r}"),
                "wash" => assert!(slipped(&r, 11., 22.) == 0., "{r}"),
                _ => assert!(!cuts(&r).is_empty() && unheard(&r) == cuts(&r), "{r}"),
            }
            lists.push(r["silences"].as_array().unwrap().iter().map(|s| (s["cut"].clone(), s["safe"].clone())).collect::<Vec<_>>());
        }
        assert_eq!(lists[0], lists[1], "{name}: turning it up changes the answer");
    }
}

/// Files whose channels are not what their number suggests, and files that change on the way.
/// Mixed to mono or stereo, the sound in one channel would be lost.
#[test]
fn every_channel_is_heard_in_its_own_layout() {
    let d = tempfile::tempdir().unwrap();
    let voice = lines(d.path());
    let deep = at(-15., &made(3., |t| (TURN * 50. * t).sin()));
    let channel = |v: bool, s: Option<&[f32]>, seed: u64| track(v.then_some(&voice), s, -74., seed);
    let check = |name: &str, file: &Path, from: f64, clean: f64| {
        let r = good("silence", &d.path().join(format!("{name}-s")), json!({ "file": file, "confirm_large_cut": true }));
        println!("{name}: {}", r["silences"]);
        assert!(slipped(&r, from, from + 3.) == 0., "{name}: {r}");
        // The rest is a quiet room, so this is not only because everything is listed.
        assert!(slipped(&r, clean, clean + 6.) > 4., "{name}: {r}");
    };
    for (layout, count, bass) in [("FC+LFE", 2, 1), ("FL+LFE", 2, 1), ("3.1", 4, 3), ("4.1", 5, 3), ("FC+LFE+BC+SL", 4, 1), ("stereo", 2, 1)] {
        let all: Vec<_> = (0..count).map(|c| channel(c == 0, (c == bass).then_some(&deep), 20 + c as u64)).collect();
        let file = d.path().join(format!("{layout}.wav"));
        write_channels(&file, &all, layout, "pcm_s24le");
        // It has to be the layout this case is about.
        let shown = ffprobe_layout(&file);
        assert!(shown.contains(layout), "{shown}");
        check(layout, &file, 10., 22.);
    }

    // The second part has more channels than the first.
    let notes = at(-15., &made(3., |t| (TURN * 262. * t).sin()));
    let against: Vec<f32> = notes.iter().map(|x| -x).collect();
    let mono = [channel(true, None, 30)];
    let opposite = [channel(true, Some(&notes), 31), channel(true, Some(&against), 32)];
    let stereo = [channel(true, None, 33), channel(true, None, 34)];
    let mut six: Vec<_> = (0..6).map(|c| channel(c == 2, None, 35 + c)).collect();
    six[3] = channel(false, Some(&deep), 41);
    for (name, first, second) in [("mono-stereo", (&mono[..], "mono"), (&opposite[..], "stereo")), ("stereo-5.1", (&stereo[..], "stereo"), (&six[..], "5.1"))] {
        let mut data = Vec::new();
        for (channels, layout) in [first, second] {
            let part = d.path().join("part.ac3");
            write_channels(&part, channels, layout, "ac3");
            data.extend(std::fs::read(&part).unwrap());
        }
        let (whole, file) = (d.path().join("whole.ac3"), d.path().join(format!("{name}.ts")));
        std::fs::write(&whole, data).unwrap();
        ffmpeg(&["-i", text(&whole), "-c", "copy", text(&file)]);
        check(name, &file, 48., 22.);
    }
}

fn ffprobe_layout(file: &Path) -> String {
    let out = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=channel_layout", "-of", "csv=p=0"]).arg(file).output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// Not a pass or fail: how far above the room quiet speech must be before it is safe.
#[test]
#[ignore = "measurement"]
fn how_quiet_can_speech_be() {
    let d = tempfile::tempdir().unwrap();
    for above in [20., 15., 10., 6., 3., 0.] {
        let room = -50.;
        let mut s = scene(d.path(), 0.);
        for (kind, a, b) in s.parts.clone() {
            if kind == "quiet" {
                let gain = 10f32.powf((room + above - db(&s.speech[a..b])) / 20.);
                s.speech[a..b].iter_mut().for_each(|x| *x *= gain);
            }
        }
        let mixed: Vec<f32> = s.speech.iter().zip(noise(s.speech.len(), room, 7)).map(|(a, b)| a + b).collect();
        let file = d.path().join("q.wav");
        write_sound(&file, &mixed, "1", "pcm_s24le");
        let r = good("silence", &d.path().join(format!("q{above}")), json!({ "file": file }));
        println!("quiet speech {above} dB above the room: {:?} ms lost, {} s of silence still cut", &lost(&s, room, &cuts(&r))[2..4], r["seconds_saved"]);
    }
}
