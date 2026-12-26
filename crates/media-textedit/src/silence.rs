//! Find silences and say how much of each to cut. Every silence keeps a pause. The rule for the
//! person using it is in `RULE`: a cut that is not proven quiet is always one to listen to.
use crate::{background::{Background, Cut}, levels::{percentile, Levels, STEP}, media::{self, Media}, pairs, tone::{Tones, EVERY}, unused, words};
use media_core::{media_file, number, round, Result};
use serde_json::{json, Value};
use std::path::Path;

const RULE: &str = "A cut is marked safe only when it is below -63 dB and stays within 5 dB of the quietest moment in this recording, in every channel of every sound track. Levels are averages over a third of a second. Sound more than 75 dB below the loud parts of its track counts as nothing. Listen to all other cuts first. Soft sound no louder than the room can still be in a safe cut.";

/// Silence this close to the speaking level is music or a busy room, not a pause.
const BELOW_SPEECH: f32 = 12.;
/// A background this far below rare speech is a quiet room and not music.
const EMPTY_ROOM: f32 = 30.;
/// Nobody calls this silence, whatever else is in the recording. A noisy fan is about -48 dB.
const LOUD: f32 = -40.;
/// A tone above this level is heard as music. Hum and whine from a computer are usually lower.
const HEARD_TONE: f32 = -60.;
/// Below this level a tone cannot be heard at all.
const LOST_TONE: f32 = -85.;
/// The share of a sound that is tones. Room noise measures 0 and music mostly above 0.5.
const MUSICAL: f32 = 0.2;
/// Rests this long in music, in seconds, belong to it.
const REST: f64 = 1.;

/// How loud the speech is. Speech can be a tiny part of a recording, so also look only at the
/// moments that stand out from the background. They count when they last a second or more in
/// all and the rest is far below them, like an empty room. Music stays much closer.
fn speech_level(above: &[f32], loud: &[f32], margin: f32) -> f32 {
    let clear: Vec<f32> = above.iter().zip(loud).filter(|(a, _)| **a > margin + 3.).map(|(_, l)| *l).collect();
    let usual = percentile(loud, 0.98);
    let clear = if clear.len() < 100 { usual } else { percentile(&clear, 0.95) };
    if clear - usual > EMPTY_ROOM { clear } else { usual }
}

/// Quiet stretches in seconds, and the level of the speech. `margin` is how far sound must
/// stand above the noise, in dB.
pub fn find(levels: &Levels, margin: f32) -> (Vec<(f64, f64)>, f32) {
    let above = levels.above_noise();
    let loud = levels.loudness();
    let speech = speech_level(&above, &loud, margin);
    let ceiling = speech - BELOW_SPEECH;
    let mut sound: Vec<bool> = (0..above.len()).map(|i| {
        let strong = above[i] > margin + 3.;
        let steady = above[i] > margin && (i > 0 && above[i - 1] > margin || above.get(i + 1).is_some_and(|a| *a > margin));
        strong || steady || (loud[i] > ceiling && loud[i] > -95.)
    }).collect();
    // Follow each sound out to where it really fades, so soft starts and endings stay whole.
    let soft = margin * 0.6;
    for i in 1..sound.len() {
        sound[i] |= sound[i - 1] && above[i] > soft;
    }
    for i in (1..sound.len()).rev() {
        sound[i - 1] |= sound[i] && above[i - 1] > soft;
    }
    let mut list = Vec::new();
    let mut from = 0;
    for part in sound.chunk_by(|a, b| a == b) {
        if !part[0] {
            list.push((from as f64 * STEP, (from + part.len()) as f64 * STEP));
        }
        from += part.len();
    }
    (list, speech)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Music,
    /// Too loud for a silence, but not music.
    Loud,
    /// A tone so soft that it is cut, but a person should hear it first.
    Faint,
}

/// What can be heard in a quiet stretch, as (start, end, kind). Quiet is only relative: next to a
/// loud sound, music can be in the background and still be music.
fn heard_in(loud: &[f32], tones: &[f32], start: f64, end: f64) -> Vec<(f64, f64, Kind)> {
    let long = EVERY * 2.;
    let level = |from: f64, to: f64| {
        let at = |t: f64| ((t / STEP).round() as usize).min(loud.len());
        let part = &loud[at(from)..at(to)];
        10. * (part.iter().map(|db| 10f32.powf(db / 10.)).sum::<f32>() / part.len().max(1) as f32 + 1e-12).log10()
    };
    let first = (start / EVERY).ceil() as usize;
    let looks = (first..tones.len()).map(|i| (i, i as f64 * EVERY)).take_while(|(_, t)| t + long <= end + STEP);
    let mut runs: Vec<(f64, f64, Kind, usize)> = Vec::new();
    for (i, from) in looks {
        let to = from + long;
        let now = level(from, to);
        // Half a second steadies the level of noise.
        let kind = if tones[i] > MUSICAL && now > HEARD_TONE {
            Kind::Music
        } else if level((from - 0.2).max(start), (to + 0.2).min(end)) > LOUD {
            Kind::Loud
        } else if tones[i] > MUSICAL && now > LOST_TONE {
            Kind::Faint
        } else {
            continue;
        };
        match runs.iter_mut().rev().find(|r| r.2 == kind).filter(|r| from - r.1 <= REST) {
            Some(r) => (r.1, r.3) = (to, r.3 + 1),
            None => runs.push((from, to, kind, 1)),
        }
    }
    // One look alone can be the end of a word.
    let list: Vec<_> = runs.into_iter().filter(|r| r.3 > 1).map(|(a, b, kind, _)| {
        (if a - start <= REST { start } else { a }, if end - b <= REST { end } else { b }, kind)
    }).collect();
    // A tone takes a moment to show, so the start of loud music is only loud at first.
    let in_music = |s: &(f64, f64, Kind)| s.2 != Kind::Music && list.iter().any(|m| m.2 == Kind::Music && m.0 <= s.0 && m.1 >= s.1);
    list.iter().filter(|s| !in_music(s)).copied().collect()
}

struct Found {
    whole: (f64, f64),
    cut: (f64, f64),
    sentence: bool,
}

impl Found {
    fn over(&self, sound: &(f64, f64, Kind)) -> bool {
        self.cut.0 < sound.1 && self.cut.1 > sound.0
    }
}

/// All that is measured of one sound track.
struct Heard {
    levels: Levels,
    tones: Tones,
    background: Background,
}

fn listen(file: &Path, track: usize, media: &Media) -> Result<Heard> {
    if media.channels == 0 {
        return Err("This recording has no sound to check".into());
    }
    std::thread::scope(|s| {
        let most = s.spawn(|| media::most_channels(file, track, media));
        let background = s.spawn(|| Background::read(file, track, media));
        let mut tones = Tones::new(media.channels);
        let levels = Levels::listen(file, track, media, |bytes| tones.hear(bytes.chunks_exact(4).map(media::sample)));
        let (background, channels) = (background.join().unwrap(), most.join().unwrap()?);
        if channels > media.channels {
            // Channels that come later were not heard yet.
            return listen(file, track, &Media { channels, ..media.clone() });
        }
        Ok(Heard { levels: levels?, tones, background: background? })
    })
}

impl Heard {
    /// Each cut on this track, with what can be heard in the silence it is in.
    fn judge(&self, found: &[Found], sounds: &[(f64, f64, Kind)]) -> Vec<Cut> {
        let mut cuts = self.background.judge(&found.iter().map(|f| (f.whole, f.cut)).collect::<Vec<_>>());
        cuts.iter_mut().zip(found).for_each(|(c, f)| c.safe &= !sounds.iter().any(|s| f.over(s)));
        cuts
    }
}

fn tenth(db: f32) -> f64 {
    (db.max(-120.) as f64 * 10.).round() / 10.
}

fn flag(config: &Value, key: &str) -> Result<bool> {
    match &config[key] {
        Value::Null => Ok(false),
        v => v.as_bool().ok_or_else(|| format!("{key} must be true or false")),
    }
}

pub fn job(output: &Path, config: &Value) -> Result<Value> {
    unused(output, &["levels.bin"])?;
    let file = media_file(&config["file"])?;
    let track = number(config, "track", 0., 0., 63.)? as usize;
    let shortest = number(config, "min_silence", 0.75, 0.2, 30.)?;
    let keep = number(config, "keep_pause", 0.35, 0.1, 10.)?;
    let keep_sentence = number(config, "sentence_pause", keep.max(0.6), 0.1, 10.)?;
    let margin = number(config, "margin_db", 6.5, 3., 30.)? as f32;
    let protect = pairs(&config["protect"], "protect")?;
    let (cut_music, confirmed) = (flag(config, "cut_music")?, flag(config, "confirm_large_cut")?);
    let words = words(config)?.map_or(vec![], |w| w.0);
    let media = media::probe(&file, track, None)?;
    let own = listen(&file, track, &media)?;
    let levels = &own.levels;
    let stored = output.join("levels.bin");
    levels.save(&stored, &media::Source::of(&file)?, track)?;
    let length = media.rate.time(media.frames);

    // Where nothing may be cut: spoken words and the parts a person protected.
    let mut kept: Vec<(f64, f64)> = words.iter().map(|w| (w.start, w.end)).chain(protect.iter().copied()).collect();
    let loud = levels.loudness();
    let (quiet, speech) = find(levels, margin);
    let sounds: Vec<(f64, f64, Kind)> = quiet.iter().flat_map(|q| heard_in(&loud, &own.tones.shares, q.0, q.1)).collect();
    if !cut_music {
        kept.extend(sounds.iter().filter(|s| s.2 != Kind::Faint).map(|s| (s.0, s.1)));
    }
    kept.sort_by(|a, b| a.0.total_cmp(&b.0));
    let heard = levels.0.len() as f64 * STEP;
    let (mut found, mut saved, mut left) = (Vec::<Found>::new(), 0., 0);
    let mut next = 0;
    let mut spoken = 0;
    for (start, end) in quiet {
        let end = if end + STEP >= heard.min(length) { length } else { end };
        while next < kept.len() && kept[next].1 <= start {
            next += 1;
        }
        let mut parts = Vec::new();
        let mut at = start;
        for k in kept[next..].iter().take_while(|k| k.0 < end) {
            if k.0 > at {
                parts.push((at, k.0));
            }
            at = at.max(k.1);
        }
        if at < end {
            parts.push((at, end));
        }
        for (start, end) in parts {
            while spoken < words.len() && words[spoken].start < (start + end) / 2. {
                spoken += 1;
            }
            let sentence = spoken > 0 && words[spoken - 1].text.trim_end_matches(['"', '\u{201d}', ')']).ends_with(['.', '?', '!', '\u{2026}']);
            let pause = if sentence { keep_sentence } else { keep };
            // More of the pause goes before the next word, where a breath or a soft start sits.
            let cut_from = if start <= 0. { 0. } else { start + pause * 0.45 };
            let cut_to = if end >= length { length } else { end - pause * 0.55 };
            if end - start < shortest || cut_to - cut_from < 0.15 {
                left += usize::from(end - start >= 0.25);
                continue;
            }
            saved += cut_to - cut_from;
            found.push(Found { whole: (start, end), cut: (round(cut_from), round(cut_to)), sentence });
        }
    }
    // A step that removes everything is no use to anyone.
    let empty = saved > length - 0.1;
    if empty {
        (found, saved) = (vec![], 0.);
    }
    let quietest = percentile(&loud, 0.05);
    let mut warnings = Vec::new();
    let mut warn = |code: &str, message: String| warnings.push(json!({ "code": code, "message": message }));
    let cut_through = |s: &(f64, f64, Kind)| found.iter().any(|f| f.over(s));
    let total = |kind: Kind| sounds.iter().filter(|s| s.2 == kind).map(|s| s.1 - s.0).sum::<f64>();
    let (music, noise) = (total(Kind::Music), total(Kind::Loud));
    let chosen = cut_music && sounds.iter().any(|s| s.2 != Kind::Faint && cut_through(s));
    if chosen {
        warn("cuts_music", format!("These cuts remove music or other sound that can be heard, about {:.1} seconds of it. You asked for this with cut_music.", music + noise));
    } else if !cut_music && music > 0. {
        warn("music_kept", format!("About {music:.1} seconds of background is music or a steady tone, so it was kept. Set cut_music to treat it as silence."));
    }
    if !cut_music && noise > 0. {
        warn("loud_background_kept", format!("About {noise:.1} seconds of background is too loud to be silence, so it was kept. Set cut_music to treat it as silence."));
    }
    // Losing most of a recording is a choice for a person, not a suggestion.
    let share = saved / length;
    let ask = share > 0.5 && !confirmed;
    let mut confirm = Value::Null;
    if ask {
        warn("most_would_go", format!("Cutting every silence would remove {saved:.1} of {length:.1} seconds, so nothing is suggested yet. If that is what you want, confirm it with confirm_large_cut."));
        confirm = json!({ "reason": "large_cut", "seconds": round(saved), "share": round(share), "listen": [] });
        (found, saved) = (vec![], 0.);
    }
    // Every cut is judged, and what is not safe is listed. There is no third way out of here.
    let mut judged = own.judge(&found, &sounds);
    // A cut takes the same time out of every track, so each of them has to be quiet there.
    let mut others = vec![Vec::new(); found.len()];
    let (mut checked, mut unknown) = (vec![track], Vec::new());
    for other in (0..media.tracks).filter(|t| *t != track && !found.is_empty()) {
        // What is missing from a damaged track would look like silence.
        let whole = media::probe(&file, other, None).ok().filter(|m| m.warning.is_none() || m.warning == media.warning);
        let Some(Ok(heard)) = whole.map(|m| listen(&file, other, &m)) else {
            judged.iter_mut().for_each(|c| c.safe = false);
            unknown.push(other);
            continue;
        };
        checked.push(other);
        let loud = heard.levels.loudness();
        let sounds: Vec<_> = found.iter().flat_map(|f| heard_in(&loud, &heard.tones.shares, f.whole.0, f.whole.1)).collect();
        for ((mine, cut), tracks) in judged.iter_mut().zip(heard.judge(&found, &sounds)).zip(&mut others) {
            mine.and(&cut);
            if !cut.safe {
                tracks.push(other);
            }
        }
    }
    let names = |list: &[usize]| list.iter().map(|t| (t + 1).to_string()).collect::<Vec<_>>().join(", ");
    if !unknown.is_empty() {
        warn("tracks_not_checked", format!("Sound track {} could not be checked in full, so no cut is marked safe. Listen to it before you cut.", names(&unknown)));
    }
    let with: Vec<usize> = checked.iter().copied().filter(|t| others.iter().any(|o| o.contains(t))).collect();
    if !with.is_empty() {
        let count = others.iter().filter(|o| !o.is_empty()).count();
        warn("sound_on_other_tracks", format!("{count} of {} cuts may hold sound on another sound track: {}. A cut takes the same time out of every track.", found.len(), names(&with)));
    }
    let mut listen = Vec::new();
    let mut silences = Vec::new();
    for ((f, heard), others) in found.iter().zip(&judged).zip(&others) {
        let safe = heard.safe;
        if !safe {
            listen.push(f.cut);
        }
        silences.push(json!({
            "start": round(f.whole.0), "end": round(f.whole.1), "cut": f.cut, "pause_kept": round(f.whole.1 - f.whole.0 - (f.cut.1 - f.cut.0)),
            "sentence_end": f.sentence, "loudest_db": tenth(heard.loudest), "above_quietest_db": tenth(heard.above), "safe": safe, "listen": !safe, "sound_on_tracks": others,
        }));
    }
    if !listen.is_empty() {
        let loudest = silences.iter().filter(|s| s["listen"] == true).filter_map(|s| s["loudest_db"].as_f64()).fold(-120., f64::max);
        warn("listen_first", format!("Listen first: {} of {} cuts may hold more than an empty room. The loudest reaches {loudest:.0} dB.", listen.len(), found.len()));
        let seconds = listen.iter().map(|c| c.1 - c.0).sum::<f64>();
        confirm = json!({ "reason": "listen", "seconds": round(seconds), "share": round(seconds / length), "listen": listen });
    }
    let sounds: Vec<Value> = sounds.iter().filter(|s| s.2 != Kind::Faint).map(|s| json!({ "start": round(s.0), "end": round(s.1), "kind": if s.2 == Kind::Music { "music" } else { "loud" } })).collect();
    let mut result = json!({
        "file": file, "duration": round(length), "silences": silences, "pauses_left_alone": left,
        "seconds_saved": round(saved), "op": { "op": "trim", "times": found.iter().map(|f| f.cut).collect::<Vec<_>>() }, "levels": stored,
        "speech_db": round(speech as f64), "quietest_db": round(quietest as f64), "warning": media.warning,
        "tracks_checked": checked, "tracks_not_checked": unknown, "background_sound": sounds, "needs_confirmation": confirm, "warnings": warnings, "rule": RULE,
    });
    if found.is_empty() {
        result["note"] = if empty {
            "No sound was found in this recording, so nothing was marked. Check that this is the right track."
        } else if ask {
            "Cutting every silence would remove most of this recording. Confirm it first."
        } else if music + noise > 0. && !cut_music {
            "The quiet parts hold music or other sound that can be heard, so nothing was marked as silence."
        } else if speech - quietest < BELOW_SPEECH + 3. {
            "Most of this recording is about equally loud, so nothing was marked as silence."
        } else {
            "There is no silence long enough to cut."
        }.into();
    }
    Ok(result)
}
