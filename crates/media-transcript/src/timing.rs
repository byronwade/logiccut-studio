//! Repair word times that the engine stretched over silence, and say which ones to doubt.
//!
//! The engine hears a recording with the long pauses cut out, so a word next to a cut can come
//! back on the wrong side of the pause. It also tends to start a word too early when there is
//! a shorter pause before it. Over music there is no quiet to measure, so where a voice begins
//! decides as well.
use crate::{audio::RATE, Word};

/// Loudness is judged in steps of a hundredth of a second.
const STEP: usize = RATE / 100;
/// Less sound than this, in seconds, is not a word.
const SHORTEST: f64 = 0.06;

pub struct Sound {
    level: Vec<f64>,
    /// How loud the quietest tenth is.
    pub floor: f64,
    /// How loud the loudest tenth is.
    loud: f64,
}

impl Sound {
    pub fn new(sound: &[i16]) -> Self {
        let level: Vec<f64> = sound.chunks(STEP)
            .map(|c| (c.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / c.len() as f64).sqrt()).collect();
        let mut sorted = level.clone();
        sorted.sort_by(f64::total_cmp);
        let at = |tenth: usize| sorted.get(sorted.len() * tenth / 10).copied().unwrap_or(0.);
        Self { floor: at(1), loud: at(9), level }
    }

    fn between(&self, start: f64, end: f64) -> &[f64] {
        let at = |t: f64| ((t * 100.).round().max(0.) as usize).min(self.level.len());
        &self.level[at(start)..at(end).max(at(start))]
    }

    /// Sound energy above the steady background.
    fn energy(&self, start: f64, end: f64) -> f64 {
        self.between(start, end).iter().map(|l| (l * l - self.floor * self.floor).max(0.)).sum()
    }

    /// Where a steady background is nearly as loud as the speech, judged over eight seconds at a
    /// time so that clean sound elsewhere cannot hide it.
    pub fn noisy(&self, speech: &[[f64; 2]]) -> Vec<[f64; 2]> {
        const SPAN: usize = 800;
        const NEXT: usize = 100;
        let mut spoken = vec![false; self.level.len()];
        for s in speech {
            let at = |t: f64| ((t * 100.).round().max(0.) as usize).min(spoken.len());
            let (from, to) = (at(s[0]), at(s[1]));
            spoken[from..to.max(from)].fill(true);
        }
        let mut found: Vec<[usize; 2]> = Vec::new();
        for from in (0..self.level.len().saturating_sub(SPAN - NEXT).max(1)).step_by(NEXT) {
            let to = (from + SPAN).min(self.level.len());
            let voice: Vec<f64> = (from..to).filter(|i| spoken[*i]).map(|i| self.level[i].powi(2)).collect();
            // Half a second of speech is too little to judge by.
            if voice.len() < 50 {
                continue;
            }
            let mut sorted = self.level[from..to].to_vec();
            sorted.sort_by(f64::total_cmp);
            if sorted[sorted.len() / 10] * 2. > (voice.iter().sum::<f64>() / voice.len() as f64).sqrt() {
                match found.last_mut() {
                    Some(last) if from <= last[1] => last[1] = to,
                    _ => found.push([from, to]),
                }
            }
        }
        found.into_iter().map(|f| f.map(|i| i as f64 / 100.)).collect()
    }
}

/// Correct the times and return a mark for each word whose times are doubtful.
/// `stretches` are the pieces of sound that the engine heard joined together, in order, and
/// `voices` are the places that sound like speech.
pub fn repair(words: &mut [Word], stretches: &[[f64; 2]], voices: &[[f64; 2]], sound: &Sound) -> Vec<bool> {
    words.iter_mut().map(|word| {
        let crossed = rejoin(word, stretches, sound);
        leave_quiet(word, sound);
        let cramped = wait_for_voice(word, voices);
        let length = word.end - word.start;
        crossed || cramped || length > longest(&word.text) || length < 0.02
    }).collect()
}

/// More seconds than most words take. Measured on three synthetic English voices.
pub fn longest(text: &str) -> f64 {
    // A digit, or a character of a script written without spaces, stands for more sound than a letter.
    let letters: usize = text.chars().filter(|c| c.is_alphanumeric()).map(|c| if c.is_numeric() || c as u32 >= 0x2e80 { 4 } else { 1 }).sum();
    0.15 + 0.06 * letters as f64
}

/// Put a word that lies across a cut on the side where it sounds. True if it lay across one.
fn rejoin(word: &mut Word, stretches: &[[f64; 2]], sound: &Sound) -> bool {
    let middle = (word.start + word.end) / 2.;
    let Some(home) = stretches.iter().position(|s| middle <= s[1] + 0.02).filter(|i| middle >= stretches[*i][0] - 0.02) else {
        return false;
    };
    // The word's place in every stretch it reaches, as the engine heard them end to end.
    let mut pieces = Vec::new();
    let (mut start, mut end) = (word.start, word.end);
    for i in (0..=home).rev() {
        if i < home {
            let pause = stretches[i + 1][0] - stretches[i][1];
            (start, end) = (start - pause, end - pause);
        }
        pieces.push([start.max(stretches[i][0]), end.min(stretches[i][1])]);
        if start >= stretches[i][0] - 0.02 {
            break;
        }
    }
    pieces.reverse();
    (start, end) = (word.start, word.end);
    for i in home + 1..stretches.len() {
        if end <= stretches[i - 1][1] + 0.02 {
            break;
        }
        let pause = stretches[i][0] - stretches[i - 1][1];
        (start, end) = (start + pause, end + pause);
        pieces.push([start.max(stretches[i][0]), end.min(stretches[i][1])]);
    }
    if pieces.len() < 2 {
        return false;
    }
    let length = |p: &[f64; 2]| p[1] - p[0];
    let energy = |p: &[f64; 2]| sound.energy(p[0], p[1]);
    let mut best = pieces.iter().copied().max_by(|a, b| length(a).total_cmp(&length(b))).unwrap();
    // Usually the word was stretched back over the cut, so the later side wins unless the
    // earlier one is clearly louder. A sliver cannot hold a word, and where nothing sounds on
    // either side, the word stays where most of it was reported.
    pieces.retain(|p| length(p) >= SHORTEST);
    if pieces.iter().any(|p| energy(p) > (sound.loud * 0.1).powi(2) * SHORTEST * 100.) {
        best = pieces[0];
        for piece in &pieces[1..] {
            if energy(piece) * 2. >= energy(&best) {
                best = *piece;
            }
        }
    }
    (word.start, word.end) = (best[0], best[1].max(best[0]));
    true
}

/// Start a word after the last quiet stretch inside it.
fn leave_quiet(word: &mut Word, sound: &Sound) {
    // Digits stand for several spoken words, which may have pauses between them.
    if word.end - word.start < 0.2 || word.text.contains(|c: char| c.is_ascii_digit()) {
        return;
    }
    let inside = sound.between(word.start, word.end);
    let mut sorted = inside.to_vec();
    sorted.sort_by(f64::total_cmp);
    let quiet = sorted[sorted.len() * 9 / 10] * 0.12;
    let (mut run, mut from) = (0, 0);
    for (i, level) in inside.iter().enumerate() {
        if *level > quiet {
            if run >= 12 {
                from = i;
            }
            run = 0;
        } else {
            run += 1;
        }
    }
    if inside.len() - from >= 6 {
        word.start += from as f64 / 100.;
    }
}

/// Start a word where the last voice inside it begins. True if that leaves hardly any time for it,
/// so its end is a guess.
fn wait_for_voice(word: &mut Word, voices: &[[f64; 2]]) -> bool {
    if word.text.contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let after = voices.partition_point(|v| v[0] <= word.end);
    let Some(begin) = after.checked_sub(1).map(|i| voices[i][0]).filter(|b| *b > word.start) else { return false };
    word.start = begin;
    let cramped = word.end - begin < SHORTEST;
    word.end = word.end.max(begin + SHORTEST);
    cramped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tones at the given times, silence elsewhere.
    fn tones(seconds: f64, at: &[[f64; 2]]) -> Sound {
        let sound: Vec<i16> = (0..(seconds * RATE as f64) as usize).map(|i| {
            let t = i as f64 / RATE as f64;
            if at.iter().any(|a| (a[0]..a[1]).contains(&t)) { ((t * 3000.).sin() * 9000.) as i16 } else { 0 }
        }).collect();
        Sound::new(&sound)
    }

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word { text: text.into(), start, end, confidence: 0.9 }
    }

    fn near(word: &Word, start: f64, end: f64) {
        assert!((word.start - start).abs() < 0.02 && (word.end - end).abs() < 0.02, "{word:?} is not at {start} to {end}");
    }

    #[test]
    fn words_go_to_the_side_of_a_pause_where_they_sound() {
        // The engine heard 0 to 3 and 63 to 65 end to end.
        let stretches = [[0., 3.], [63., 65.]];
        // The engine reports a word on the side where its middle falls. This one was spoken at
        // 63.15 but reported from before the pause.
        let sound = tones(66., &[[2.3, 2.6], [63.15, 63.35]]);
        let mut words = [word("moved", 2.3, 2.6), word("then", 2.62, 3.35)];
        assert_eq!(repair(&mut words, &stretches, &[], &sound), [false, true]);
        near(&words[0], 2.3, 2.6);
        near(&words[1], 63.15, 63.35);
        // The same with the middle in the later stretch.
        let mut words = [word("then", 62.8, 63.35)];
        assert_eq!(repair(&mut words, &stretches, &[], &sound), [true]);
        near(&words[0], 63.15, 63.35);
        // The last word before the pause, reported to end after it.
        let sound = tones(66., &[[2.4, 2.8], [64., 64.5]]);
        for (start, end) in [(2.4, 3.3), (62.4, 63.7)] {
            let mut words = [word("goodbye", start, end)];
            assert_eq!(repair(&mut words, &stretches, &[], &sound), [true]);
            assert!((words[0].start - 2.4).abs() < 0.02 && words[0].end <= 3., "{words:?}");
        }
    }

    /// The base model reported "okay" in the quiet after it, with a sliver across the cut.
    #[test]
    fn a_word_reported_in_silence_is_not_thrown_across_a_pause() {
        let stretches = [[43., 44.88], [47.06, 56.]];
        let sound = tones(56., &[[44., 44.34], [47.45, 55.]]);
        for end in [44.91, 45.] {
            let mut words = [word("Okay,", 44.45, end)];
            assert_eq!(repair(&mut words, &stretches, &[], &sound), [true]);
            near(&words[0], 44.45, 44.88);
        }
    }

    #[test]
    fn a_word_between_two_pauses_stays_between_them() {
        let stretches = [[0., 1.], [11., 11.4], [21., 23.]];
        let sound = tones(24., &[[0.2, 0.5], [11.1, 11.3], [22., 22.5]]);
        for (start, end) in [(0.7, 1.3), (10.9, 11.5), (20.7, 21.3)] {
            let mut words = [word("okay", start, end)];
            assert_eq!(repair(&mut words, &stretches, &[], &sound), [true]);
            assert!(words[0].start >= 11. && words[0].end <= 11.41, "{words:?}");
        }
    }

    #[test]
    fn a_word_starts_after_the_quiet_before_it() {
        let sound = tones(3., &[[0., 0.55], [1.2, 1.5], [1.6, 1.8], [2., 2.3], [2.5, 2.8]]);
        // The end of the word before, a pause, then the word with a short break inside it.
        let mut words = [word("somebody", 0.5, 1.8), word("250", 2., 2.8), word("on", 1.2, 1.8)];
        assert_eq!(repair(&mut words, &[], &[], &sound), [false, false, true]);
        near(&words[0], 1.2, 1.8);
        near(&words[1], 2., 2.8);
        near(&words[2], 1.2, 1.8);
    }

    /// Music is as loud as the voice, so only the voice detector knows where a word begins.
    #[test]
    fn a_word_over_music_starts_with_the_voice() {
        let music = tones(6., &[[0., 6.]]);
        let voices = [[0., 1.], [3., 5.]];
        let heard = [word("Nobody", 1.1, 3.4), word("moved", 0.9, 3.03), word("then", 3.4, 3.7), word("30", 0.9, 3.4), word("on", 0.3, 0.5)];
        let mut words = heard.clone();
        assert_eq!(repair(&mut words, &[], &voices, &music), [false, true, false, true, false]);
        near(&words[0], 3., 3.4);
        near(&words[1], 3., 3.06);
        assert_eq!(words[2..], heard[2..]);
        // An engine that does not say where voices are changes nothing.
        let mut words = heard.clone();
        repair(&mut words, &[], &[], &music);
        assert_eq!(words, heard);
    }

    #[test]
    fn noise_is_found_where_it_is() {
        let speech: Vec<_> = (0..60).map(|i| [i as f64 + 0.2, i as f64 + 0.8]).collect();
        assert!(tones(60., &speech).noisy(&speech).is_empty());
        assert_eq!(tones(60., &[[0., 60.]]).noisy(&speech), [[0., 60.]]);
        assert!(tones(60., &[[0., 60.]]).noisy(&[]).is_empty());
        // Clean, then loud for 20 seconds, then clean.
        let mut sounds = speech.clone();
        sounds.push([20., 40.]);
        let [[from, to]] = tones(60., &sounds).noisy(&speech)[..] else { panic!() };
        assert!((from - 20.).abs() <= 2. && (to - 40.).abs() <= 2., "{from} to {to}");
        assert_eq!(tones(3., &[[0., 3.]]).noisy(&[[1., 2.]]), [[0., 3.]]);
    }
}
