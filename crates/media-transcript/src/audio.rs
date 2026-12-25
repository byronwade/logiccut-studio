//! Stream a recording's sound as 16 kHz mono and cut it into parts at quiet moments.
use media_core::{ff, Result};
use std::{
    io::{BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdout, Stdio},
};

pub const RATE: usize = 16_000;

pub struct Reader {
    child: Child,
    pipe: BufReader<ChildStdout>,
    /// Stereo sound holds left and right by turns.
    held: Vec<i16>,
    sides: usize,
    ended: bool,
    size: usize,
}

impl Reader {
    /// Gaps and late starts become silence, so a sample's place is always its real time.
    /// `zero` is the container's own start time. FFmpeg would otherwise count some formats,
    /// such as MPEG-TS, from the first sound instead of the first picture.
    pub fn open(file: &Path, track: usize, zero: f64, part_seconds: f64) -> Result<Self> {
        let sides = if is_stereo(file, track)? { 2 } else { 1 };
        let mut c = ff::command("ffmpeg");
        c.args(["-v", "error", "-nostdin", "-threads", "2", "-copyts"]);
        ff::input(&mut c, file);
        c.args(["-map", &format!("0:a:{track}"), "-af"]);
        c.arg(format!("asetpts=PTS-{zero:.6}/TB,aresample=16000:async=1:first_pts=0"));
        c.args(["-ac", &sides.to_string(), "-f", "s16le", "-"]).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = c.spawn().map_err(ff::missing)?;
        let pipe = BufReader::with_capacity(1 << 16, child.stdout.take().unwrap());
        Ok(Self { child, pipe, held: Vec::new(), sides, ended: false, size: (part_seconds * RATE as f64) as usize })
    }

    fn fill(&mut self, samples: usize) -> Result<()> {
        while self.held.len() < samples * self.sides && !self.ended {
            let mut bytes = Vec::new();
            let want = ((samples * self.sides - self.held.len()) * 2) as u64;
            self.pipe.by_ref().take(want).read_to_end(&mut bytes).map_err(|e| format!("Cannot read the sound: {e}"))?;
            self.held.extend(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
            if (bytes.len() as u64) < want {
                self.ended = true;
                if !self.child.wait().map_err(|e| e.to_string())?.success() {
                    return Err("FFmpeg could not read all of this recording's sound".into());
                }
            }
        }
        Ok(())
    }

    /// Drop samples that an earlier run already finished. False if the sound is shorter than that.
    pub fn skip(&mut self, samples: usize) -> Result<bool> {
        let mut left = samples;
        while left > 0 {
            self.fill(left.min(RATE * 60))?;
            let n = left.min(self.held.len() / self.sides);
            if n == 0 {
                return Ok(false);
            }
            self.held.drain(..n * self.sides);
            left -= n;
        }
        Ok(true)
    }

    pub fn part(&mut self) -> Result<Option<Vec<i16>>> {
        self.fill(self.size)?;
        if self.held.is_empty() {
            return Ok(None);
        }
        let mut sound = if self.sides == 2 { mono(&self.held) } else { self.held.clone() };
        if sound.len() >= self.size {
            sound.truncate(quietest(&sound));
        }
        self.held.drain(..sound.len() * self.sides);
        Ok(Some(sound))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn is_stereo(file: &Path, track: usize) -> Result<bool> {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "error", "-select_streams", &format!("a:{track}"), "-show_entries", "stream=channels", "-of", "csv=p=0"]);
    ff::input(&mut c, file);
    Ok(String::from_utf8_lossy(&c.output().map_err(ff::missing)?.stdout).split_whitespace().next() == Some("2"))
}

/// Mix left and right, second by second. When the two cancel out, as they do when one side of a
/// microphone cable is wired backwards, take the louder side alone.
fn mono(pairs: &[i16]) -> Vec<i16> {
    let mut sound = Vec::with_capacity(pairs.len() / 2);
    for second in pairs.chunks(RATE * 2) {
        let (mut left, mut right, mut both) = (0i64, 0i64, 0i64);
        for p in second.chunks_exact(2) {
            let (l, r) = (p[0] as i64, p[1] as i64);
            (left, right, both) = (left + l * l, right + r * r, both + (l + r) * (l + r) / 4);
        }
        // One silent side alone makes the mix a quarter as strong.
        let cancelled = both * 10 < left.max(right);
        let side = usize::from(right > left);
        sound.extend(second.chunks_exact(2).map(|p| if cancelled { p[side] } else { ((p[0] as i32 + p[1] as i32) / 2) as i16 }));
    }
    sound
}

/// The middle of the quietest third of a second in the last quarter.
fn quietest(sound: &[i16]) -> usize {
    const STEP: usize = RATE / 50;
    const SPAN: usize = 16;
    let from = sound.len() * 3 / 4;
    let power: Vec<f64> = sound[from..].chunks_exact(STEP)
        .map(|c| c.iter().map(|s| (*s as f64).powi(2)).sum()).collect();
    let best = power.windows(SPAN).enumerate()
        .min_by(|a, b| a.1.iter().sum::<f64>().total_cmp(&b.1.iter().sum()));
    best.map_or(sound.len(), |(i, _)| from + (i + SPAN / 2) * STEP)
}

pub fn write_wav(file: &Path, sound: &[i16]) -> std::io::Result<()> {
    let size = sound.len() as u32 * 2;
    let mut data = Vec::with_capacity(44 + size as usize);
    data.extend(b"RIFF");
    data.extend((36 + size).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend((RATE as u32).to_le_bytes());
    data.extend((RATE as u32 * 2).to_le_bytes());
    data.extend(b"\x02\0\x10\0data");
    data.extend(size.to_le_bytes());
    data.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
    std::fs::File::create(file)?.write_all(&data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_is_mixed_unless_its_sides_cancel() {
        let wave: Vec<i16> = (0..RATE as i32 * 3 / 2).map(|i| (i * 37 % 8000 - 4000) as i16).collect();
        let pairs = |right: fn(i16) -> i16| wave.iter().flat_map(|l| [*l, right(*l)]).collect::<Vec<_>>();
        let half: Vec<i16> = wave.iter().map(|v| v / 2).collect();
        assert_eq!(mono(&pairs(|l| l)), wave);
        assert_eq!(mono(&pairs(|_| 0)), half);
        assert_eq!(mono(&pairs(|l| -l)), wave);
        assert_eq!(mono(&pairs(|l| -(l / 10 * 9))), wave);
        assert_eq!(mono(&[0; 6]), [0; 3]);
    }
}
