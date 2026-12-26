//! How loud a recording is every 10 ms, and how far that is above its own background noise.
use crate::{media::{most_channels, sample, Decoder, Media, Source}, save};
use media_core::Result;
use std::{f32::consts::PI, io::Read, path::Path};

pub const STEP: f64 = 0.01;
const RATE: f32 = 16_000.;
const SIZE: usize = 160;

/// Level in dB for low, middle and high voice sound. Quiet consonants show only in the
/// high band and quiet vowels only in the low one, so each is judged on its own noise.
pub struct Levels(pub Vec<[f32; 3]>);

/// Second-order Butterworth filter.
#[derive(Clone, Copy)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Filter {
    fn new(hertz: f32, high: bool) -> Filter {
        let (sin, cos) = (2. * PI * hertz / RATE).sin_cos();
        let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
        let edge = if high { 1. + cos } else { 1. - cos };
        let middle = if high { -edge } else { edge };
        let a0 = 1. + alpha;
        Filter { b: [edge / 2. / a0, middle / a0, edge / 2. / a0], a: [-2. * cos / a0, (1. - alpha) / a0], z: [0.; 2] }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

impl Levels {
    pub fn read(file: &Path, track: usize, media: &Media) -> Result<Levels> {
        let all = Media { channels: most_channels(file, track, media)?, ..media.clone() };
        Levels::listen(file, track, &all, |_| ())
    }

    /// Also hands on the sound at 16 kHz, as raw samples with the channels in turn.
    pub fn listen(file: &Path, track: usize, media: &Media, mut hear: impl FnMut(&[u8])) -> Result<Levels> {
        let count = media.channels;
        let mut decoder = Decoder::measure(file, track, media, RATE as u32)?;
        let mut pipe = std::io::BufReader::with_capacity(1 << 16, &mut decoder.out);
        let bank = [
            [Filter::new(100., true), Filter::new(900., false)],
            [Filter::new(900., true), Filter::new(3000., false)],
            [Filter::new(3000., true), Filter::new(7500., false)],
        ];
        let mut banks = vec![bank; count];
        let mut bytes = vec![0u8; SIZE * count * 4];
        let mut list = Vec::new();
        while pipe.read_exact(&mut bytes).is_ok() {
            hear(&bytes);
            let mut loudest = [0f32; 3];
            for (channel, bank) in banks.iter_mut().enumerate() {
                let mut power = [1e-15f32; 3];
                for frame in bytes.chunks_exact(4 * count) {
                    let b = &frame[channel * 4..channel * 4 + 4];
                    let x = sample(b).clamp(-100., 100.) + 1e-20;
                    for (filters, power) in bank.iter_mut().zip(&mut power) {
                        let y = filters[0].run(x);
                        let y = filters[1].run(y);
                        *power += y * y / SIZE as f32;
                    }
                }
                for (l, p) in loudest.iter_mut().zip(power) {
                    *l = l.max(p);
                }
            }
            list.push(loudest.map(|p| 10. * p.log10()));
        }
        decoder.finish()?;
        Ok(Levels(list))
    }

    /// The first line names the recording, so levels from another one are never used.
    pub fn save(&self, file: &Path, source: &Source, track: usize) -> Result<()> {
        let mut data = name(source, track).into_bytes();
        data.extend(self.0.iter().flatten().flat_map(|db| ((db * 100.) as i16).to_le_bytes()));
        save(file, &data)
    }

    pub fn load(file: &Path, source: &Source, track: usize) -> Option<Levels> {
        let data = std::fs::read(file).ok()?;
        let body = data.strip_prefix(name(source, track).as_bytes())?;
        let db = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]) as f32 / 100.;
        Some(Levels(body.chunks_exact(6).map(|b| [db(b), db(&b[2..]), db(&b[4..])]).collect()))
    }

    /// Whole level at each step, for people and for comparing passages.
    pub fn loudness(&self) -> Vec<f32> {
        self.0.iter().map(|b| 10. * b.iter().map(|d| 10f32.powf(d / 10.)).sum::<f32>().log10()).collect()
    }

    /// How far each step stands above the background noise around it, in dB.
    pub fn above_noise(&self) -> Vec<f32> {
        const BINS: usize = 170;
        // Nothing this far below the recording's own loud parts is worth hearing, however far a
        // recording is turned up. Digital silence is at -150 dB.
        let lowest = (percentile(&self.loudness(), 0.98) - 60.).clamp(-130., -80.);
        const WINDOW: usize = 8;
        let seconds = self.0.len().div_ceil(100);
        let mut result = vec![f32::MIN; self.0.len()];
        for band in 0..3 {
            // A short average steadies the noise without hiding a consonant.
            let power: Vec<f32> = self.0.iter().map(|b| 10f32.powf(b[band] / 10.)).collect();
            let smooth: Vec<f32> = (0..power.len()).map(|i| {
                let near = &power[i.saturating_sub(1)..(i + 2).min(power.len())];
                10. * (near.iter().sum::<f32>() / near.len() as f32).log10()
            }).collect();
            let mut counts = vec![[0u32; BINS]; seconds];
            for (i, db) in smooth.iter().enumerate().filter(|(_, db)| **db > lowest - 15.) {
                counts[i / 100][((db - lowest + 20.).max(0.) as usize).min(BINS - 1)] += 1;
            }
            let floor = |from: usize, to: usize| {
                let mut sum = [0u32; BINS];
                for block in &counts[from..to] {
                    sum.iter_mut().zip(block).for_each(|(s, n)| *s += n);
                }
                let need = sum.iter().sum::<u32>() / 10;
                let mut seen = 0;
                sum.iter().position(|n| { seen += n; seen > need }).map_or(lowest, |b| (b as f32 - 19.5 + lowest).max(lowest))
            };
            // The noise can change at any moment, so look back and ahead apart and use the nearer match.
            let floors: Vec<f32> = (0..seconds)
                .map(|s| floor(s.saturating_sub(WINDOW - 1), s + 1).max(floor(s, (s + WINDOW).min(seconds))))
                .collect();
            for (i, db) in smooth.iter().enumerate() {
                result[i] = result[i].max(db - floors[i / 100]);
            }
        }
        result
    }
}

fn name(source: &Source, track: usize) -> String {
    format!("LogicCut levels 4 {} {} {track}\n", source.bytes, source.modified)
}

pub fn percentile(values: &[f32], share: f64) -> f32 {
    let mut sorted = values.to_vec();
    if sorted.is_empty() {
        return -120.;
    }
    let at = ((sorted.len() - 1) as f64 * share) as usize;
    *sorted.select_nth_unstable_by(at, f32::total_cmp).1
}
