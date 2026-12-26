//! Tell music and other steady tones from the noise of a room. A tone is a narrow peak that stays
//! at one pitch. Noise has peaks too, but they are elsewhere a moment later.
use std::f32::consts::TAU;

const RATE: f32 = 16_000.;
/// Samples in one look.
const SIZE: usize = 2048;
/// Seconds from one look to the next. A look is twice as long.
pub const EVERY: f64 = SIZE as f64 / 2. / RATE as f64;
const LOW: usize = bin(100);
const HIGH: usize = bin(7500);
/// How far a peak stands above the sound beside it.
const PEAK: f32 = 20.;

const fn bin(hertz: usize) -> usize {
    (hertz * SIZE + 8000) / 16_000
}

pub struct Tones {
    channels: usize,
    held: Vec<f32>,
    window: Vec<f32>,
    turn: Vec<(f32, f32)>,
    /// The peaks of the last two looks, by channel.
    before: Vec<[Vec<bool>; 2]>,
    /// The share of the sound in the loudest channel that is steady tones, for each look.
    pub shares: Vec<f32>,
}

impl Tones {
    pub fn new(channels: usize) -> Tones {
        Tones {
            channels, held: vec![], window: window(SIZE), turn: turns(SIZE), shares: vec![],
            before: vec![[vec![false; HIGH], vec![false; HIGH]]; channels],
        }
    }

    /// The next samples at 16 kHz, with the channels in turn.
    pub fn hear(&mut self, samples: impl Iterator<Item = f32>) {
        self.held.extend(samples);
        while self.held.len() >= SIZE * self.channels {
            let looks = (0..self.channels).map(|c| self.look(c)).collect::<Vec<_>>();
            self.shares.push(looks.iter().fold((0., 0.), |l, c| if c.0 > l.0 { (c.0, c.1 / c.0) } else { l }).1);
            self.held.drain(..SIZE / 2 * self.channels);
        }
    }

    /// Power of all sound in one channel, and of the tones that were there one window ago too.
    fn look(&mut self, channel: usize) -> (f32, f32) {
        let mut wave: Vec<(f32, f32)> = self.held.iter().skip(channel).step_by(self.channels).zip(&self.window).map(|(x, w)| (x * w, 0.)).collect();
        transform(&mut wave, &self.turn);
        let power: Vec<f32> = wave[..HIGH + 16].iter().map(|(a, b)| a * a + b * b).collect();
        // The middle one of nine neighbours is lower when at least five are. Both sides have to be,
        // so the slope of a rumble is not a peak.
        let lower = |near: std::ops::Range<usize>, than: f32| power[near].iter().filter(|p| **p < than).count() >= 5;
        let peaks: Vec<bool> = (0..HIGH).map(|i| {
            let than = power[i] / PEAK;
            i >= LOW && lower(i + 4..i + 13, than) && lower(i - 12..i - 3, than)
        }).collect();
        let [older, last] = &mut self.before[channel];
        let stays = |i: &usize| peaks[*i] && older[i - 2..(i + 3).min(HIGH)].contains(&true);
        let look = (power[LOW..HIGH].iter().sum(), (LOW..HIGH).filter(stays).map(|i| power[i]).sum());
        std::mem::swap(older, last);
        *last = peaks;
        look
    }
}

pub fn window(size: usize) -> Vec<f32> {
    (0..size).map(|i| 0.5 - 0.5 * (TAU * i as f32 / size as f32).cos()).collect()
}

/// The factors `transform` needs for this size.
pub fn turns(size: usize) -> Vec<(f32, f32)> {
    (0..size / 2).map(|i| (TAU * i as f32 / size as f32).sin_cos()).map(|(s, c)| (c, -s)).collect()
}

/// Fast Fourier transform in place.
pub fn transform(wave: &mut [(f32, f32)], turn: &[(f32, f32)]) {
    let n = wave.len();
    let shift = usize::BITS - n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            wave.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for block in wave.chunks_exact_mut(half * 2) {
            let (a, b) = block.split_at_mut(half);
            for ((a, b), (c, s)) in a.iter_mut().zip(b).zip(turn.iter().step_by(n / 2 / half)) {
                let t = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                *b = (a.0 - t.0, a.1 - t.1);
                *a = (a.0 + t.0, a.1 + t.1);
            }
        }
        half *= 2;
    }
}
