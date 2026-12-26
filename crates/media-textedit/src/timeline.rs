//! Turn an order of words and a list of removed times into exact frames and samples.
//!
//! Every cut sits on a frame, and sound follows from the frame count. Picture and sound are
//! cut at the same place, so no number of cuts can move them apart.
use crate::{levels::STEP, media::Rate, Word};
use media_core::{round, Result};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Longer than this without words is content of its own. Removing a word beside it leaves it alone.
const SCENE: f64 = 2.;
/// Where word times may be wrong by about this much, look for a quieter place to cut.
const SLACK: f64 = 0.06;
/// Sound this far above the noise at a cut is likely to be heard.
const ROUGH: f32 = 15.;

/// A word, or a long stretch without words.
#[derive(Clone, Debug)]
pub struct Token {
    pub start: f64,
    pub end: f64,
    pub word: Option<usize>,
}

pub struct Tokens {
    pub list: Vec<Token>,
    /// Where each word is in `list`.
    pub of_word: Vec<usize>,
}

impl Tokens {
    pub fn new(words: &[Word], length: f64) -> Tokens {
        let mut t = Tokens { list: vec![], of_word: vec![] };
        let mut at = 0.;
        for (i, w) in words.iter().enumerate() {
            if w.start - at > SCENE {
                t.list.push(Token { start: at, end: w.start, word: None });
            }
            t.of_word.push(t.list.len());
            t.list.push(Token { start: w.start, end: w.end, word: Some(i) });
            at = w.end;
        }
        if length - at > SCENE || words.is_empty() {
            t.list.push(Token { start: at, end: length, word: None });
        }
        t
    }
    /// The tokens for words [first, after last], with any long gaps between them.
    pub fn span(&self, words: &Range<usize>) -> Range<usize> {
        self.of_word[words.start]..self.of_word[words.end - 1] + 1
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// First frame in the result, first frame in the recording, and length, in frames.
    pub at: i64,
    pub source: i64,
    pub frames: i64,
    /// The same three in samples.
    pub at_sample: i64,
    pub source_sample: i64,
    pub samples: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Join {
    /// First frame after the cut, and that moment in seconds.
    pub at: i64,
    pub time: f64,
    /// Sound above the background noise just beside the cut. Zero or less is a clean cut.
    pub above_noise_db: f64,
    /// True when the cut goes through sound and should be listened to.
    pub rough: bool,
}

/// A word where it now plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub id: usize,
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub frames: i64,
    pub samples: i64,
    pub segments: Vec<Segment>,
    pub joins: Vec<Join>,
    pub words: Vec<Placed>,
}

pub struct Plan<'a> {
    pub words: &'a [Word],
    pub tokens: &'a Tokens,
    pub rate: Rate,
    pub sample_rate: u32,
    pub frames: i64,
    pub handle: f64,
    /// Sound above the noise at every step. Empty when there is no sound.
    pub above: &'a [f32],
}

impl Plan<'_> {
    /// The loudest sound within a few milliseconds of a time.
    fn noise_at(&self, time: f64) -> f32 {
        let i = (time / STEP).round() as usize;
        let near = self.above.get(i.saturating_sub(1)..(i + 1).min(self.above.len())).unwrap_or(&[]);
        near.iter().fold(0., |m, a| a.max(m))
    }

    /// The best frame to cut on: quiet, near `target`, and between `low` and `high`.
    fn quiet(&self, target: f64, low: f64, high: f64) -> i64 {
        let fps = self.rate.fps();
        let from = (((low - SLACK) * fps).ceil() as i64).max(0);
        let to = (((high + SLACK) * fps).floor() as i64).min(self.frames).max(from);
        let cost = |f: &i64| {
            let t = self.rate.time(*f);
            let outside = (low - t).max(t - high).max(0.);
            self.noise_at(t).min(40.) as f64 + (t - target).abs() * 60. + outside * 500.
        };
        (from..=to).min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap()
    }

    /// Free time after a token (or before it) up to the next one.
    fn room(&self, token: usize, after: bool) -> f64 {
        let list = &self.tokens.list;
        let near = if after { list.get(token + 1) } else { token.checked_sub(1).map(|i| &list[i]) };
        let own = &list[token];
        match near {
            Some(n) if n.word.is_none() => (n.end - n.start).min(2. * self.handle),
            Some(n) => if after { n.start - own.end } else { own.start - n.end },
            None => if after { self.rate.time(self.frames) - own.end } else { own.start },
        }.max(0.)
    }

    /// Where to leave token `p` and enter token `q`.
    fn join(&self, p: usize, q: usize) -> (i64, i64) {
        let (end, start) = (self.tokens.list[p].end, self.tokens.list[q].start);
        let (after, before) = (self.room(p, true), self.room(q, false));
        let h = self.handle;
        let (tail, lead) = if q < p {
            (after.min(2. * h), before.min(2. * h))
        } else if before >= after {
            // Words between were removed. Keep the longer of the two pauses, not both.
            let tail = after.min(h);
            (tail, (before - tail).max(before.min(h)))
        } else {
            let lead = before.min(h);
            ((after - lead).max(after.min(h)), lead)
        };
        let mut out = self.quiet(end + tail, end, end + after);
        let mut into = self.quiet(start - lead, start - before, start);
        if p < q && into < out {
            out = (out + into) / 2;
            into = out;
        }
        (out, into)
    }

    /// `order` holds tokens in playing order. `trims` are removed times, sorted and apart.
    pub fn build(&self, order: &[usize], trims: &[(f64, f64)]) -> Result<Timeline> {
        let (Some(&first), Some(&last)) = (order.first(), order.last()) else {
            return Err("This would remove the whole recording".into());
        };
        let list = &self.tokens.list;
        let fps = self.rate.fps();
        // Round inward, so a handle is never shorter than asked.
        let trims: Vec<(i64, i64)> = trims.iter()
            .map(|(a, b)| ((a * fps - 1e-6).ceil() as i64, ((b * fps + 1e-6).floor() as i64).min(self.frames)))
            .filter(|(a, b)| a < b).collect();

        let mut pieces: Vec<(i64, i64)> = Vec::new();
        let mut words = Vec::new();
        let mut at = 0;
        let mut into = if first == 0 { 0 } else {
            let room = self.room(first, false);
            self.quiet(list[first].start - room.min(2. * self.handle), list[first].start - room, list[first].start)
        };
        let mut from = 0;
        while from < order.len() {
            let to = from + order[from..].windows(2).take_while(|w| w[1] == w[0] + 1).count();
            let end = order[to];
            let (out, next) = if to + 1 < order.len() {
                self.join(end, order[to + 1])
            } else if last + 1 == list.len() {
                (self.frames, 0)
            } else {
                let room = self.room(end, true);
                (self.quiet(list[end].end + room.min(2. * self.handle), list[end].end, list[end].end + room), 0)
            };
            let out = out.max(into + 1).min(self.frames);
            let into_ = into.min(out - 1);

            let mut spoken = order[from..=to].iter().filter_map(|t| list[*t].word).peekable();
            let mut start = into_;
            let mut skip = trims.partition_point(|t| t.1 <= into_);
            while start < out {
                let cut = trims.get(skip).copied().filter(|t| t.0 < out).unwrap_or((out, out));
                skip += 1;
                let stop = cut.0.max(start);
                if stop > start {
                    let (a, b) = (self.rate.time(start), self.rate.time(stop));
                    // A flash of one frame between two cuts helps nobody.
                    let holds_word = spoken.peek().is_some_and(|w| self.words[*w].start < b);
                    if stop - start > 1 || holds_word || (start, stop) == (into_, out) {
                        while let Some(w) = spoken.next_if(|w| (self.words[*w].start + self.words[*w].end) / 2. < b) {
                            let word = &self.words[w];
                            if word.end <= a && word.end > word.start {
                                continue;
                            }
                            let place = |t: f64| round(self.rate.time(at) + (t.clamp(a, b) - a));
                            words.push(Placed { id: w, text: word.text.clone(), start: place(word.start), end: place(word.end) });
                        }
                        at += stop - start;
                        match pieces.last_mut() {
                            Some(p) if p.0 + p.1 == start => p.1 += stop - start,
                            _ => pieces.push((start, stop - start)),
                        }
                    }
                }
                start = cut.1.max(stop);
            }
            into = next;
            from = to + 1;
        }
        if pieces.is_empty() {
            return Err("This would remove the whole recording".into());
        }

        let mut result = Timeline { frames: at, samples: self.rate.sample(at, self.sample_rate), words, ..Default::default() };
        let mut at = 0;
        for (source, frames) in pieces {
            let sample = |f| self.rate.sample(f, self.sample_rate);
            if let Some(before) = result.segments.last() {
                let sides = [self.rate.time(before.source + before.frames), self.rate.time(source)];
                let level = sides.iter().map(|t| self.noise_at(*t)).fold(0., f32::max);
                result.joins.push(Join { at, time: round(self.rate.time(at)), above_noise_db: round(level as f64), rough: level > ROUGH });
            }
            result.segments.push(Segment {
                at, source, frames,
                at_sample: sample(at), source_sample: sample(source), samples: sample(at + frames) - sample(at),
            });
            at += frames;
        }
        Ok(result)
    }
}
