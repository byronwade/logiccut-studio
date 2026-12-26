//! Which cuts stay within `MARGIN` of the quietest moment of the same recording. Every channel is
//! judged alone and in five ranges of pitch, so nothing loud hides something soft in another place.
//! Soft sound no louder than the room cannot be told from it.
use crate::{levels::percentile, media::{sample, Decoder, Media}, tone::{transform, turns, window}};
use media_core::Result;
use std::{io::Read, ops::Range, path::Path};

const RATE: usize = 48_000;
const SIZE: usize = 4096;
const HOP: usize = SIZE / 2;
const EVERY: f64 = HOP as f64 / RATE as f64;
/// Where each range of pitch starts and ends, in bins of 11.7 Hz: 23, 141, 598, 2400, 9000 Hz and up.
const EDGES: [usize; 6] = [2, 12, 51, 205, 768, HOP];
const BANDS: usize = EDGES.len() - 1;
/// Looks in one moment, about a third of a second.
const MOMENT: usize = 8;

/// How much the level of one steady background differs from moment to moment, in dB.
pub const MARGIN: f32 = 5.;
/// Louder than this can be heard, even when the whole recording is like it.
pub const AUDIBLE: f32 = -63.;
/// A range of pitch this far below its whole channel at the quietest is covered by the rest.
const COVERED: f32 = 15.;
/// This far below the recording's own loud parts is nothing, however far it is turned up.
const DEPTH: f32 = 80.;
/// Only digital silence is below this.
const EMPTY: f32 = -150.;

/// Start and end in seconds.
type Span = (f64, f64);

pub struct Cut {
    /// The loudest moment in the loudest channel, in dB. It reaches 0.04 s past both ends.
    pub loudest: f32,
    /// How far the cut rises above the quietest moment, where it stands out most.
    pub above: f32,
    pub safe: bool,
}

impl Cut {
    /// The worse of two tracks. A cut is safe only when it is in both.
    pub fn and(&mut self, other: &Cut) {
        (self.loudest, self.above) = (self.loudest.max(other.loudest), self.above.max(other.above));
        self.safe &= other.safe;
    }
}

pub struct Background {
    /// Bands in one look at all channels together.
    width: usize,
    /// Power of each band, by look and channel.
    looks: Vec<f32>,
    /// Below this there is nothing in this recording, in dB.
    nothing: f32,
    /// Looks from the first sound to the last. Zeros outside it are not a part of the recording.
    whole: Range<usize>,
}

impl Background {
    pub fn read(file: &Path, track: usize, media: &Media) -> Result<Background> {
        let channels = media.channels;
        let mut decoder = Decoder::measure(file, track, media, RATE as u32)?;
        let (window, turn) = (window(SIZE), turns(SIZE));
        let mut held = vec![0f32; SIZE * channels];
        let mut b = Background { width: channels * BANDS, looks: vec![], nothing: EMPTY, whole: 0..0 };
        let (mut bytes, full, mut count) = (Vec::new(), HOP * channels * 4, 0);
        let mut wave = vec![(0., 0.); SIZE];
        loop {
            bytes.clear();
            decoder.out.by_ref().take(full as u64).read_to_end(&mut bytes).map_err(|e| format!("Cannot read the sound: {e}"))?;
            let ended = bytes.len() < full;
            bytes.resize(full, 0);
            held.drain(..HOP * channels);
            held.extend(bytes.chunks_exact(4).map(|b| sample(b).clamp(-100., 100.)));
            count += 1;
            // The first look needs two parts.
            if count > 1 {
                for channel in 0..channels {
                    let one = held.iter().skip(channel).step_by(channels);
                    wave.iter_mut().zip(one.zip(&window)).for_each(|(w, (x, shape))| *w = (x * shape, 0.));
                    transform(&mut wave, &turn);
                    // Scaled so that all bands together are the mean square of the samples.
                    let power = |bins: &[(f32, f32)]| bins.iter().map(|(a, b)| a * a + b * b).sum::<f32>() * 16. / 3. / (SIZE as f32).powi(2);
                    b.looks.extend(EDGES.windows(2).map(|e| power(&wave[e[0]..e[1]])));
                }
            }
            if ended {
                break;
            }
        }
        decoder.finish()?;
        // How loud the recording is for a tenth of its time or more. One bang does not count.
        let levels: Vec<f32> = b.looks.chunks_exact(b.width).map(loudest).collect();
        b.nothing = (percentile(&levels, 0.9) - DEPTH).max(EMPTY);
        let sounds = |look: &[f32]| loudest(look) > b.nothing;
        let count = b.looks.len() / b.width;
        let first = b.looks.chunks_exact(b.width).position(sounds).unwrap_or(count);
        let after = b.looks.rchunks_exact(b.width).position(sounds).unwrap_or(0);
        // The last look can hold the end of the sound, and only a part of it.
        b.whole = first..(count - after).saturating_sub(1).max(first);
        Ok(b)
    }

    /// Mean power of each band in every moment of a range of looks.
    fn moments(&self, looks: Range<usize>) -> impl Iterator<Item = (usize, Vec<f32>)> + '_ {
        let n = MOMENT.min(looks.len()).max(1);
        (looks.start..(looks.end + 1).saturating_sub(n)).map(move |from| {
            let mut sum = vec![0.; self.width];
            for look in self.looks[from * self.width..(from + n) * self.width].chunks_exact(self.width) {
                sum.iter_mut().zip(look).for_each(|(s, p)| *s += p / n as f32);
            }
            (from, sum)
        })
    }

    /// Judge cuts, each given with the silence it is in.
    pub fn judge(&self, cuts: &[(Span, Span)]) -> Vec<Cut> {
        // The middle of look `i` is at `i + 1` steps.
        let look = |t: f64| ((t / EVERY).round() as usize).saturating_sub(1).min(self.looks.len() / self.width);
        let ranges: Vec<_> = cuts.iter().map(|(_, c)| look(c.0)..look(c.1)).collect();
        // A cut can be shorter than a moment, and all of them lie between loud words.
        let short = ranges.iter().filter(|r| r.len() < MOMENT && r.start >= self.whole.start && r.end <= self.whole.end).cloned();
        let mut floor = vec![f32::MAX; self.width];
        let mut channels = vec![f32::MAX; self.width / BANDS];
        for (_, m) in std::iter::once(self.whole.clone()).chain(short).flat_map(|r| self.moments(r)) {
            floor.iter_mut().zip(&m).for_each(|(f, p)| *f = f.min(*p));
            channels.iter_mut().zip(m.chunks_exact(BANDS)).for_each(|(f, c)| *f = f.min(c.iter().sum()));
        }
        for (bands, whole) in floor.chunks_exact_mut(BANDS).zip(channels) {
            bands.iter_mut().for_each(|f| *f = db(*f).max(db(whole) - COVERED).max(self.nothing));
        }
        let above = |m: &[f32]| m.iter().zip(&floor).map(|(p, f)| db(*p) - f).fold(0., f32::max);
        let quiet: Vec<f64> = self.moments(self.whole.clone()).filter(|(_, m)| above(m) <= MARGIN).map(|(i, _)| i as f64 * EVERY).collect();
        cuts.iter().zip(ranges).map(|((silence, _), range)| {
            let (mut top, mut rise) = (db(0.), 0f32);
            for (_, m) in self.moments(range) {
                top = top.max(loudest(&m));
                rise = rise.max(above(&m));
            }
            // One quiet place alone proves nothing: it could be soft music that plays only there.
            let elsewhere = quiet.first().is_some_and(|t| *t < silence.0 - 1.) || quiet.last().is_some_and(|t| *t > silence.1);
            Cut { loudest: top, above: rise, safe: top <= AUDIBLE && rise <= MARGIN && (elsewhere || top <= self.nothing + MARGIN) }
        }).collect()
    }
}

/// The level of the loudest channel in dB.
fn loudest(bands: &[f32]) -> f32 {
    db(bands.chunks_exact(BANDS).map(|c| c.iter().sum()).fold(0., f32::max))
}

fn db(power: f32) -> f32 {
    10. * (power + 1e-18).log10()
}
