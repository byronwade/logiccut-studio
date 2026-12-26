//! What a recording holds, and its sound as a stream that can start anywhere.
use media_core::{ff, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Stdio},
};

/// Frames per second as an exact fraction. Sound-only recordings use steps of 10 ms.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rate(pub u32, pub u32);

const COMMON: [Rate; 12] = [
    Rate(24000, 1001), Rate(24, 1), Rate(25, 1), Rate(30000, 1001), Rate(30, 1), Rate(48, 1), Rate(50, 1),
    Rate(60000, 1001), Rate(60, 1), Rate(120, 1), Rate(144, 1), Rate(240, 1),
];

impl Rate {
    pub fn fps(self) -> f64 {
        self.0 as f64 / self.1 as f64
    }
    pub fn time(self, frame: i64) -> f64 {
        frame as f64 * self.1 as f64 / self.0 as f64
    }
    /// The sample where a frame starts. Always from the whole count, so nothing adds up to drift.
    pub fn sample(self, frame: i64, sample_rate: u32) -> i64 {
        let (n, d) = (frame as i128 * self.1 as i128 * sample_rate as i128, self.0 as i128);
        ((2 * n + d).div_euclid(2 * d)) as i64
    }
    fn parse(v: &Value) -> Option<Rate> {
        let (n, d) = v.as_str()?.split_once('/')?;
        Some(Rate(n.parse().ok()?, d.parse().ok()?)).filter(|r| r.0 > 0 && r.1 > 0 && r.fps() <= 1000.)
    }
}

/// Enough to notice that a recording was replaced since the edit was made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: u128,
}

impl Source {
    pub fn of(path: &Path) -> Result<Source> {
        let m = std::fs::metadata(path).map_err(|_| "The recording for this edit is missing. Put it back or relink it.")?;
        let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        Ok(Source { path: path.into(), bytes: m.len(), modified: modified.map_or(0, |d| d.as_millis()) })
    }
    pub fn check(&self) -> Result<()> {
        if Source::of(&self.path)? == *self {
            Ok(())
        } else {
            Err("This recording has changed since the edit was made. Start a new edit.".into())
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    pub rate: Rate,
    /// Whole frames from the start to the end of the longest stream.
    pub frames: i64,
    pub video: bool,
    /// When the last picture ends. Sound can run on after it.
    pub video_end: f64,
    pub variable: bool,
    /// Whether the file lists where its pictures are, so a seek is exact.
    pub indexed: bool,
    /// Seconds from the start of the file to the first picture and the first sound, for formats
    /// where FFmpeg counts from the chosen stream instead of from the file. Zero for the rest.
    pub picture_late: f64,
    pub sound_late: f64,
    pub sample_rate: u32,
    pub channels: usize,
    /// FFmpeg's name for the channel layout. Empty when it has none.
    pub layout: String,
    pub tracks: usize,
    /// Picture size as shown: turned upright, with square pixels.
    pub size: (f64, f64),
    /// What to tell a person when the file ends before it should.
    pub warning: Option<String>,
}

/// The most channels a sound track has at any moment. Some files change it on the way.
pub fn most_channels(file: &Path, track: usize, media: &Media) -> Result<usize> {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "error", "-select_streams", &format!("a:{track}"), "-show_entries", "frame=channels", "-of", "csv=p=0"]);
    ff::input(&mut c, file);
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
    let lines = BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok());
    let most = lines.filter_map(|l| l.trim_matches(',').parse().ok()).fold(media.channels, usize::max);
    if child.wait().map_err(|e| e.to_string())?.success() { Ok(most) } else { Err(UNREADABLE.into()) }
}

const UNREADABLE: &str = "FFmpeg could not read all of this recording's sound";

/// When the last packet of each stream ends, in seconds by the file's own clock, reading on from
/// a time. None for a stream without packets there, and infinite when its packets have no times.
fn last_packets(file: &Path, from: f64) -> Result<Vec<Option<f64>>> {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "error", "-show_entries", "packet=stream_index,pts_time,dts_time,duration_time", "-of", "csv=p=0"]);
    if from > 0. {
        c.args(["-read_intervals", &format!("{from:.3}")]);
    }
    ff::input(&mut c, file);
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
    let mut ends: Vec<Option<f64>> = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
        let mut parts = line.split(',');
        let Some(i) = parts.next().and_then(|p| p.parse::<usize>().ok()) else { continue };
        let mut time = || parts.next().and_then(|p| p.parse::<f64>().ok());
        // AVI has no display times for its pictures, only the order they are decoded in.
        let (shown, decoded, length) = (time(), time(), time().unwrap_or(0.));
        let end = shown.or(decoded).map(|t| t + length);
        if ends.len() <= i {
            ends.resize(i + 1, None);
        }
        ends[i] = match (ends[i].filter(|e| e.is_finite()), end) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b).or(Some(f64::INFINITY)),
        };
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(ends)
}

/// The part of a wav or avi file that is missing, going by the size in bytes at its start.
/// FFprobe takes what is left of such a file for the whole.
fn missing_part(file: &Path) -> Option<f64> {
    let mut head = [0; 8];
    let mut f = std::fs::File::open(file).ok()?;
    f.read_exact(&mut head).ok()?;
    let size = u32::from_le_bytes(head[4..].try_into().unwrap());
    // Programs that write as they go leave a huge size here.
    (&head[..4] == b"RIFF" && size < 0x7fff_f000).then_some(1. - f.metadata().ok()?.len() as f64 / (size as f64 + 8.))
}

pub fn probe(file: &Path, track: usize, wanted: Option<f64>) -> Result<Media> {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "warning", "-show_entries"]);
    c.arg("format=format_name,duration,start_time:stream=index,codec_type,duration,start_time,r_frame_rate,avg_frame_rate,sample_rate,channels,channel_layout,width,height,sample_aspect_ratio:stream_side_data=rotation:stream_disposition=attached_pic:stream_tags=DURATION");
    c.args(["-of", "json"]);
    ff::input(&mut c, file);
    let out = c.output().map_err(ff::missing)?;
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let Some(streams) = v["streams"].as_array().filter(|_| out.status.success()) else {
        return Err("This file is not media that Studio can read".into());
    };
    let secs = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    let zero = secs(&v["format"]["start_time"]).unwrap_or(0.);
    let whole = secs(&v["format"]["duration"]).unwrap_or(0.);
    let declared = |s: &Value| {
        let tag = || s["tags"]["DURATION"].as_str()?.split(':').try_fold(0., |t, p| Some(t * 60. + p.parse::<f64>().ok()?));
        secs(&s["duration"]).or_else(tag)
    };
    let end = |s: &Value| {
        let start = secs(&s["start_time"]).unwrap_or(zero) - zero;
        secs(&s["duration"]).map(|d| start + d).or_else(|| declared(s)).unwrap_or(whole)
    };
    let format = v["format"]["format_name"].as_str().unwrap_or("");
    let one_of = |names: &[&str]| names.iter().any(|n| format.contains(n));
    let late = |s: Option<&&Value>| {
        if one_of(&["mpeg", "ogg", "nut"]) { s.and_then(|s| secs(&s["start_time"])).map_or(0., |t| (t - zero).max(0.)) } else { 0. }
    };
    let sounds: Vec<_> = streams.iter().filter(|s| s["codec_type"] == "audio").collect();
    let picture = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let sound = sounds.get(track);
    if sound.is_none() && track > 0 {
        return Err(format!("This recording has no sound track {}", track + 1));
    }
    if sound.is_none() && picture.is_none() {
        return Err("This file has no picture or sound to edit".into());
    }
    let nearest = |fps: f64| *COMMON.iter().min_by(|a, b| (a.fps() - fps).abs().total_cmp(&(b.fps() - fps).abs())).unwrap();
    let (mut rate, mut variable) = (Rate(100, 1), false);
    if let Some(p) = picture {
        let (stated, average) = (Rate::parse(&p["r_frame_rate"]), Rate::parse(&p["avg_frame_rate"]));
        (rate, variable) = match (stated, average) {
            (Some(s), Some(a)) if (s.fps() / a.fps() - 1.).abs() < 0.002 => (s, false),
            // Frames are missing now and then. Keep the full rate so none of the others is lost.
            (Some(s), Some(_)) if COMMON.iter().any(|c| (c.fps() - s.fps()).abs() < 0.01) => (s, true),
            (_, Some(a)) => (nearest(a.fps()), true),
            (Some(s), None) => (s, false),
            _ => return Err("Cannot tell this video's frame rate".into()),
        };
        if let Some(fps) = wanted {
            rate = nearest(fps);
            if (rate.fps() - fps).abs() > 0.01 {
                return Err("fps must be a common rate such as 23.976, 24, 25, 29.97, 30, 50, 59.94 or 60".into());
            }
        }
    }
    // The length can be a guess from the bit rate, or a promise that a cut-off file does not keep.
    let chosen = [picture, sound.copied()];
    let mut ends = chosen.map(|s| s.map_or(0., end));
    let stated = ends[0].max(ends[1]);
    let short = missing_part(file).is_some_and(|part| part * stated > 0.5);
    let guessed = short || stated <= 0. || String::from_utf8_lossy(&out.stderr).contains("Estimating duration from bitrate");
    let read = |from: f64| -> Result<[f64; 2]> {
        let list = last_packets(file, from)?;
        let last = |i: usize| list.get(chosen[i]?["index"].as_u64()? as usize).copied().flatten();
        Ok([0, 1].map(|i| last(i).map_or(0., |t| if t.is_finite() { (t - zero).max(0.) } else { ends[i] })))
    };
    let early = |real: &[f64; 2]| (0..2).any(|i| real[i] < ends[i] - 1.);
    let mut warning = None;
    // Stream files are timed by their last packet, so only the others can promise too much.
    if guessed || !one_of(&["mpeg"]) && early(&read(zero + stated - 5.)?) {
        let real = read(0.)?;
        let last = real[0].max(real[1]);
        if last > 0. && (guessed || early(&real)) {
            // Matroska counts its length from zero, even when its first picture comes later.
            let spare = zero.max(0.) + 1.;
            let missing = |i: usize| chosen[i].and_then(declared).is_some_and(|d| real[i] < d.min(ends[i]) - spare);
            if !guessed && last < stated.min(whole) - spare {
                warning = Some(format!("This recording is cut off. It should last {stated:.1} s, but only the first {last:.1} s can be read."));
            } else if !guessed && (missing(0) || missing(1)) {
                let (what, i) = if missing(0) { ("picture", 0) } else { ("sound", 1) };
                warning = Some(format!("Part of this recording is missing. Its {what} should last {:.1} s, but it ends at {:.1} s.", ends[i], real[i]));
            }
            ends = real;
        }
    }
    let video_end = ends[0];
    let length = ends[0].max(ends[1]);
    if short {
        warning = Some(format!("This recording is cut off. Only the first {length:.1} s can be read."));
    }
    let frames = (length * rate.fps()).round() as i64;
    if frames < 1 {
        return Err("Cannot tell how long this recording is".into());
    }
    Ok(Media {
        rate, frames, variable, video_end, warning,
        indexed: one_of(&["mov", "matroska", "avi", "wav", "flac", "mp3", "ogg"]),
        picture_late: late(picture.as_ref()),
        sound_late: late(sound),
        video: picture.is_some(),
        sample_rate: sound.and_then(|s| secs(&s["sample_rate"])).unwrap_or(48000.) as u32,
        channels: sound.and_then(|s| s["channels"].as_u64()).unwrap_or(0) as usize,
        layout: sound.and_then(|s| s["channel_layout"].as_str()).filter(|l| *l != "unknown" && !l.contains(' ')).unwrap_or("").into(),
        tracks: sounds.len(),
        size: picture.map_or((0., 0.), shown_size),
    })
}

fn shown_size(s: &Value) -> (f64, f64) {
    let side = |k: &str| s[k].as_f64().unwrap_or(0.).max(2.);
    let pixel = s["sample_aspect_ratio"].as_str().and_then(|r| r.split_once(':'))
        .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)).filter(|r| r.is_finite() && *r > 0.).unwrap_or(1.);
    let turned = s["side_data_list"].as_array().is_some_and(|l| l.iter().any(|d| d["rotation"].as_f64().is_some_and(|r| (r / 90.).round() as i64 % 2 != 0)));
    if turned { (side("height") / pixel, side("width")) } else { (side("width") * pixel, side("height")) }
}

/// What to add to a stream's times after a seek, so that they count from the start of the file.
pub fn shift(late: f64, seek: f64) -> f64 {
    (late - seek).max(0.)
}

/// One sound track as raw samples from a moment on, with silence where the recording has none.
///
/// FFmpeg starts its filters again when a recording changes its channels or sample rate. The
/// filter that keeps time would then repeat all the time before the change as silence. So one
/// FFmpeg settles the format and a second one, which sees no change, keeps time.
pub struct Decoder {
    parts: [Child; 2],
    pub out: ChildStdout,
}

impl Decoder {
    /// For playing: the whole track in the layout it starts with.
    pub fn play(file: &Path, track: usize, media: &Media, seek: i64) -> Result<Decoder> {
        let layout = if media.layout.is_empty() { String::new() } else { format!(":channel_layouts={}", media.layout) };
        Decoder::start(file, track, media, seek, &layout, media.sample_rate)
    }

    /// For measuring: every channel by its number, whatever its name, and never mixed with another.
    /// A channel that is not there for a part of the track is silent for that part.
    pub fn measure(file: &Path, track: usize, media: &Media, rate: u32) -> Result<Decoder> {
        // With gains of exactly 1, FFmpeg's pan still mixes to the layout it expects for this number.
        let each: String = (0..media.channels).map(|c| format!("|c{c}=0.999999*c{c}")).collect();
        Decoder::start(file, track, media, 0, &format!(",pan={}c{each}", media.channels), rate)
    }

    fn start(file: &Path, track: usize, media: &Media, seek: i64, shape: &str, rate: u32) -> Result<Decoder> {
        let mut c = ff::command("ffmpeg");
        c.args(["-v", "error", "-nostdin", "-threads", "2"]);
        if seek > 0 {
            c.args(["-ss", &seek.to_string()]);
        }
        ff::input(&mut c, file);
        c.args(["-map", &format!("0:a:{track}"), "-af"]);
        c.arg(format!("asetpts=PTS+{:.6}/TB,aformat=sample_fmts=flt:sample_rates={}{shape},atrim=start=0", shift(media.sound_late, seek as f64), media.sample_rate));
        c.args(["-c:a", "pcm_f32le", "-f", "nut", "-"]);
        let mut first = c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
        let mut c = ff::command("ffmpeg");
        c.args(["-v", "error", "-nostdin", "-copyts", "-f", "nut", "-i", "pipe:0", "-af"]);
        c.args([&format!("aresample={rate}:async=1:min_hard_comp=0.02:first_pts=0"), "-f", "f32le", "-"]);
        c.stdin(first.stdout.take().unwrap()).stdout(Stdio::piped()).stderr(Stdio::null());
        match c.spawn() {
            Ok(mut second) => Ok(Decoder { out: second.stdout.take().unwrap(), parts: [first, second] }),
            Err(e) => {
                let _ = first.kill();
                let _ = first.wait();
                Err(ff::missing(e))
            }
        }
    }

    /// Call after the last sample.
    pub fn finish(&mut self) -> Result<()> {
        for part in &mut self.parts {
            if !part.wait().map_err(|e| e.to_string())?.success() {
                return Err(UNREADABLE.into());
            }
        }
        Ok(())
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        for part in &mut self.parts {
            let _ = part.kill();
            let _ = part.wait();
        }
    }
}

/// Recordings in floating point can hold broken samples. One would spoil every sum it is part of.
pub fn sample(b: &[u8]) -> f32 {
    let x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if x.is_finite() { x } else { 0. }
}

/// Decoded samples by position. Reads forward and starts again only for a jump.
pub struct Sound<'a> {
    file: &'a Path,
    track: usize,
    media: &'a Media,
    rate: i64,
    channels: usize,
    /// Seconds to start early. A seek without an index can land late.
    early: i64,
    decoder: Option<Decoder>,
    held: Vec<f32>,
    /// Position of the first held sample.
    base: i64,
    bytes: Vec<u8>,
}

impl<'a> Sound<'a> {
    pub fn new(file: &'a Path, track: usize, media: &'a Media) -> Self {
        let early = if media.indexed { 1 } else { 12 };
        Sound { file, track, media, rate: media.sample_rate as i64, channels: media.channels, early, decoder: None, held: vec![], base: 0, bytes: vec![0; 1 << 16] }
    }

    fn open(&mut self, at: i64) -> Result<()> {
        self.decoder = None;
        // Start on a whole second, early enough for a compressed track to settle.
        let second = (at / self.rate - self.early).max(0);
        self.decoder = Some(Decoder::play(self.file, self.track, self.media, second)?);
        self.held.clear();
        self.base = second * self.rate;
        Ok(())
    }

    fn end(&self) -> i64 {
        self.base + (self.held.len() / self.channels) as i64
    }

    /// Fill `out` from `start`. Before the beginning and after the end there is silence.
    pub fn read(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        out.fill(0.);
        let (first, last) = (start.max(0), start + (out.len() / self.channels) as i64);
        if last <= first {
            return Ok(());
        }
        if self.decoder.is_none() || first < self.base || first > self.end() + 20 * self.rate {
            self.open(first)?;
        }
        while self.end() < last {
            let behind = (first.min(self.end()) - self.rate - self.base).max(0) as usize;
            if behind > 2 * self.rate as usize {
                self.held.drain(..behind * self.channels);
                self.base += behind as i64;
            }
            let decoder = self.decoder.as_mut().unwrap();
            let mut n = 0;
            while n < self.bytes.len() {
                match decoder.out.read(&mut self.bytes[n..]).map_err(|e| format!("Cannot read the sound: {e}"))? {
                    0 => break,
                    k => n += k,
                }
            }
            if n == 0 {
                decoder.finish()?;
                break;
            }
            self.held.extend(self.bytes[..n].chunks_exact(4).map(sample));
        }
        let have = self.end().min(last);
        if have > first {
            let from = (first - self.base) as usize * self.channels;
            let to = (first - start) as usize * self.channels;
            let n = (have - first) as usize * self.channels;
            out[to..to + n].copy_from_slice(&self.held[from..from + n]);
        }
        Ok(())
    }
}
