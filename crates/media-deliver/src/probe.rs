//! Reading media facts, and running FFmpeg with progress.
use crate::{ff, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const VIDEO: &str = "mp4 m4v mov mkv webm avi mpg mpeg m2v mxf m2ts ts mts flv ogv 3gp gif vob dv wmv";
pub const AUDIO: &str = "mp3 mp2 flac aif aiff wav m4a aac ogg opus weba wma ac3 caf dts mka alac";
pub const IMAGE: &str = "png bmp tga jpg jpeg tif tiff webp exr dpx avif";

pub fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}
pub fn listed(extension: &str, list: &str) -> bool {
    list.split(' ').any(|e| e == extension)
}

/// An exact fraction, such as 30000/1001 frames a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ratio(pub i64, pub i64);

impl Ratio {
    pub fn read(text: &str) -> Option<Ratio> {
        let (a, b) = text.split_once(['/', ':']).unwrap_or((text, "1"));
        let r = Ratio(a.trim().parse().ok()?, b.trim().parse().ok()?);
        (r.0 > 0 && r.1 > 0).then(|| r.reduced())
    }
    pub fn reduced(self) -> Ratio {
        let (mut a, mut b) = (self.0, self.1);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Ratio(self.0 / a, self.1 / a)
    }
    pub fn value(self) -> f64 {
        self.0 as f64 / self.1 as f64
    }
    /// The usual rate this is meant to be, if it is close to one.
    pub fn usual(self) -> Option<Ratio> {
        [Ratio(24000, 1001), Ratio(24, 1), Ratio(25, 1), Ratio(30000, 1001), Ratio(30, 1), Ratio(48000, 1001), Ratio(48, 1),
            Ratio(50, 1), Ratio(60000, 1001), Ratio(60, 1), Ratio(100, 1), Ratio(120000, 1001), Ratio(120, 1)]
            .into_iter()
            .map(|r| (r, (r.value() / self.value() - 1.).abs()))
            .filter(|r| r.1 < 0.02)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|r| r.0)
    }
}
impl std::fmt::Display for Ratio {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.1 == 1 { write!(f, "{}", self.0) } else { write!(f, "{}/{}", self.0, self.1) }
    }
}

#[derive(Clone, Debug)]
pub struct Picture {
    pub index: u64,
    pub codec: String,
    /// As stored, before rotation.
    pub width: u32,
    pub height: u32,
    /// Shape of one pixel.
    pub sar: f64,
    pub rotation: i64,
    pub pixels: String,
    pub matrix: String,
    pub primaries: String,
    pub transfer: String,
    pub range: String,
    pub rate: Ratio,
    /// False when frames are not evenly spaced.
    pub steady: bool,
    pub interlaced: bool,
    pub base: Ratio,
    pub timecode: Option<String>,
    /// Seconds from the start of the file to the end of the last frame.
    pub end: f64,
}

#[derive(Clone, Debug)]
pub struct Sound {
    pub index: u64,
    pub codec: String,
    pub rate: u32,
    pub channels: u32,
    pub base: Ratio,
    pub language: Option<String>,
    /// Seconds after the start of the file.
    pub start: f64,
    pub duration: Option<f64>,
    /// Seconds from the start of the file to its last sample, if the file says.
    pub end: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Media {
    pub start: f64,
    pub duration: f64,
    pub picture: Option<Picture>,
    pub sound: Vec<Sound>,
    /// Streams that are neither picture, sound nor a timecode track.
    pub other: usize,
    pub tags: Value,
}

/// A tag by name. Matroska writes its names in capitals.
pub fn tag<'a>(part: &'a Value, name: &str) -> Option<&'a str> {
    part["tags"].as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))?.1.as_str()
}

fn ffprobe(file: &Path, args: &[&str]) -> Command {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "error", "-threads", "2"]).args(args);
    ff::input(&mut c, file);
    c
}

pub fn read(file: &Path) -> Result<Media> {
    let out = ffprobe(file, &["-show_format", "-show_streams", "-of", "json"]).output().map_err(ff::missing)?;
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let streams = v["streams"].as_array().filter(|_| out.status.success())
        .ok_or_else(|| format!("Cannot read this media: {}", String::from_utf8_lossy(&out.stderr).trim()))?;
    let secs = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    // Matroska keeps stream lengths in a tag such as 00:00:05.000000000.
    let length = |s: &Value| {
        secs(&s["duration"]).or_else(|| tag(s, "duration")?.split(':').try_fold(0., |t, p| Some(t * 60. + p.parse::<f64>().ok()?)))
    };
    let word = |s: &Value, k: &str| s[k].as_str().filter(|t| *t != "unknown").unwrap_or("").to_owned();
    let mut media = Media {
        start: secs(&v["format"]["start_time"]).unwrap_or(0.),
        duration: secs(&v["format"]["duration"]).unwrap_or(0.),
        picture: None, sound: vec![], other: 0, tags: v["format"].clone(),
    };
    for s in streams {
        let index = s["index"].as_u64().unwrap_or(0);
        match s["codec_type"].as_str() {
            Some("video") if s["disposition"]["attached_pic"] != 1 && media.picture.is_none() => {
                let real = Ratio::read(&word(s, "r_frame_rate")).unwrap_or(Ratio(25, 1));
                let mean = Ratio::read(&word(s, "avg_frame_rate")).unwrap_or(real);
                let steady = (real.value() / mean.value() - 1.).abs() < 0.002;
                let turn = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64()).unwrap_or(0.);
                media.picture = Some(Picture {
                    index, codec: word(s, "codec_name"),
                    width: s["width"].as_u64().unwrap_or(0) as u32, height: s["height"].as_u64().unwrap_or(0) as u32,
                    sar: Ratio::read(&word(s, "sample_aspect_ratio")).map_or(1., Ratio::value),
                    rotation: turn.round() as i64, pixels: word(s, "pix_fmt"), matrix: word(s, "color_space"),
                    primaries: word(s, "color_primaries"), transfer: word(s, "color_transfer"), range: word(s, "color_range"),
                    rate: if steady { real } else { mean }, steady,
                    interlaced: matches!(s["field_order"].as_str(), Some("tt" | "bb" | "tb" | "bt")),
                    base: Ratio::read(&word(s, "time_base")).unwrap_or(Ratio(1, 1000)),
                    timecode: tag(s, "timecode").or_else(|| tag(&v["format"], "timecode")).map(str::to_owned),
                    end: length(s).map_or(media.duration, |d| secs(&s["start_time"]).unwrap_or(media.start) - media.start + d),
                });
            }
            Some("audio") => media.sound.push(Sound {
                index, codec: word(s, "codec_name"), rate: secs(&s["sample_rate"]).unwrap_or(0.) as u32,
                channels: s["channels"].as_u64().unwrap_or(0) as u32,
                base: Ratio::read(&word(s, "time_base")).unwrap_or(Ratio(1, 1000)),
                language: tag(s, "language").filter(|l| *l != "und").map(str::to_owned),
                start: secs(&s["start_time"]).map_or(0., |t| t - media.start), duration: secs(&s["duration"]),
                // Some Matroska writers count from the start of the file and some from the start of the track.
                end: match (length(s), secs(&s["start_time"]).map_or(0., |t| t - media.start)) {
                    (Some(d), late) if secs(&s["duration"]).is_some() || late.abs() < 0.01 => Some(late + d),
                    _ => None,
                },
            }),
            _ if s["codec_tag_string"] == "tmcd" => {}
            _ => media.other += 1,
        }
    }
    if media.picture.is_none() && media.sound.is_empty() {
        return Err("This file has no picture or sound".into());
    }
    // A recording that was cut off or streamed does not know how long it is.
    if media.duration <= 0. && !listed(&extension(file), IMAGE) {
        media.measured(&ends(file, None)?)?;
    }
    Ok(media)
}

/// When the last packet of each stream ends, on the file's own clock. Reads the file from `from` seconds on, without decoding.
pub fn ends(file: &Path, from: Option<f64>) -> Result<HashMap<u64, f64>> {
    let mut c = ffprobe(file, &["-show_entries", "packet=stream_index,pts_time,duration_time", "-of", "csv=p=0"]);
    if let Some(from) = from {
        // Without an end, ffprobe sometimes reads nothing at all.
        c.args(["-read_intervals", &format!("{from:.3}%+10000000")]);
    }
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
    let mut last = HashMap::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
        let mut parts = line.trim().split(',');
        let (Some(Ok(index)), Some(Ok(at))) = (parts.next().map(str::parse::<u64>), parts.next().map(str::parse::<f64>)) else { continue };
        let end = at + parts.next().and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.);
        last.entry(index).and_modify(|e: &mut f64| *e = e.max(end)).or_insert(end);
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(last)
}

impl Media {
    /// Use what is really in the file in place of what it says about its length.
    fn measured(&mut self, ends: &HashMap<u64, f64>) -> Result<()> {
        let end = |i: u64| ends.get(&i).map(|e| e - self.start);
        let picture = self.picture.as_ref().and_then(|p| end(p.index));
        let sound: Vec<_> = self.sound.iter().map(|a| end(a.index)).collect();
        self.duration = picture.iter().chain(sound.iter().flatten()).copied().fold(0., f64::max);
        if self.duration <= 0. {
            return Err("Nothing in this file can be played".into());
        }
        if let Some(p) = &mut self.picture {
            p.end = picture.unwrap_or(0.);
        }
        self.sound.iter_mut().zip(sound).for_each(|(a, end)| a.end = end.or(Some(0.)));
        Ok(())
    }

    /// Make sure the file goes on for as long as it says. A copy that stopped half way still promises its full length.
    pub fn confirm(&mut self, file: &Path) -> Result<Option<String>> {
        if listed(&extension(file), IMAGE) {
            return Ok(None);
        }
        let said = self.picture.iter().map(|p| p.end).chain(self.sound.iter().filter_map(|a| a.end)).fold(0., f64::max);
        let said = if said > 0. { said } else { self.duration };
        let ours: Vec<u64> = self.picture.iter().map(|p| p.index).chain(self.sound.iter().map(|a| a.index)).collect();
        let last = |ends: &HashMap<u64, f64>| ours.iter().filter_map(|i| ends.get(i)).copied().fold(f64::MIN, f64::max) - self.start;
        // The last few seconds answer this for a healthy file, however long it is.
        let tail = last(&ends(file, Some((self.start + said - 5.).max(self.start)))?);
        if (tail - said).abs() <= 1. {
            return Ok(None);
        }
        let all = ends(file, None)?;
        let real = last(&all);
        if (real - said).abs() <= 1. {
            return Ok(None);
        }
        // These store an exact length. Others, such as raw AAC, only allow a guess.
        let exact = self.tags["format_name"].as_str().is_some_and(|n| ["mp4", "matroska", "avi", "mxf"].iter().any(|k| n.contains(k)));
        if exact && real < said {
            return Err(format!("This file should last {said:.1} seconds but stops after {:.1}. It looks like a copy or recording that never finished. Copy it again, or export the good part first.", real.max(0.)));
        }
        self.measured(&all)?;
        Ok(Some(format!("The file says it lasts {said:.1} seconds, but it holds {:.1}. All of that was used.", self.duration)))
    }
}

/// The largest share of any track of the first input that could not be decoded, from a log made with `COUNT`.
pub fn unreadable(log: &str) -> f64 {
    let number = |line: &str, before: &str| line.split_once(before)?.0.rsplit([' ', ';']).find(|w| !w.is_empty())?.parse::<f64>().ok();
    let share = |line: &str| {
        // Pictures that were patched up from their neighbors are counted apart.
        let patched = if line.contains("(video)") { log.matches("corrupt decoded frame").count() as f64 } else { 0. };
        let bad = number(line, " decode errors").unwrap_or(0.) + patched;
        Some((bad / number(line, " packets read")?.max(1.)).min(1.))
    };
    log.lines().filter(|l| l.contains("Input stream #0:")).filter_map(share).fold(0., f64::max)
}
/// Makes FFmpeg report how much of each track it could decode.
pub const COUNT: [&str; 2] = ["-v", "repeat+level+verbose"];

/// Every packet of one stream, as (shown time, is a keyframe, is hidden), in file order.
pub fn packets(file: &Path, stream: u64) -> Result<Vec<(i64, bool, bool)>> {
    let mut c = ffprobe(file, &["-select_streams", &stream.to_string(), "-show_entries", "packet=pts,flags", "-of", "csv=p=0"]);
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(ff::missing)?;
    let mut found = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line.map_err(|e| e.to_string())?;
        let mut parts = line.trim().split(',');
        let (Some(Ok(time)), flags) = (parts.next().map(str::parse), parts.next().unwrap_or("")) else { continue };
        found.push((time, flags.contains('K'), flags.contains('D')));
    }
    let end = child.wait_with_output().map_err(|e| e.to_string())?;
    if !end.status.success() {
        let why: String = String::from_utf8_lossy(&end.stderr).trim().chars().take(200).collect();
        return Err(format!("Cannot read the frame times ({}) {why}", end.status));
    }
    Ok(found)
}

/// Leaves progress.json in the job folder for Studio to show. Purely advisory.
pub struct Progress {
    file: PathBuf,
    last: Option<Instant>,
}

impl Progress {
    pub fn new(folder: &Path) -> Progress {
        Progress { file: folder.join("progress.json"), last: None }
    }
    pub fn say(&mut self, done: f64, phase: &str) {
        if self.last.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) && done < 1. {
            return;
        }
        self.last = Some(Instant::now());
        let _ = std::fs::write(&self.file, json!({"progress": done.clamp(0., 1.), "phase": phase}).to_string());
    }
}

/// Run FFmpeg, passing on the seconds written so far, and return its log.
pub fn ffmpeg(threads: usize, build: impl FnOnce(&mut Command), mut at: impl FnMut(f64)) -> Result<String> {
    let n = threads.to_string();
    let mut c = ff::command("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-nostats", "-n", "-progress", "pipe:1", "-stats_period", "0.5"]);
    c.args(["-filter_threads", &n, "-filter_complex_threads", &n, "-threads", &n]);
    build(&mut c);
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(ff::missing)?;
    let mut errors = child.stderr.take().unwrap();
    let log = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
        if let Some(t) = line.strip_prefix("out_time_us=").and_then(|t| t.trim().parse::<f64>().ok()) {
            at(t / 1e6);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let log = log.join().unwrap_or_default();
    if status.success() {
        return Ok(log);
    }
    if log.contains("No space left") {
        return Err("The disk is full".into());
    }
    let marked: Vec<_> = log.lines().filter(|l| l.contains("[error]") || l.contains("[fatal]")).collect();
    let plain = |l: &&str| !l.trim().is_empty() && !["[verbose]", "[info]"].iter().any(|k| l.contains(k));
    let all = if marked.is_empty() { log.lines().filter(plain).collect() } else { marked };
    if all.is_empty() {
        return Err("FFmpeg stopped without saying why".into());
    }
    let tail: Vec<_> = all.into_iter().rev().take(3).map(|l| l.rsplit_once("[error] ").map_or(l, |l| l.1)).collect();
    Err(format!("FFmpeg failed: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" ")))
}

/// Whether an MP4 keeps its index before the media, so it starts playing before it has fully loaded.
pub fn faststart(file: &Path) -> std::io::Result<bool> {
    let mut f = std::fs::File::open(file)?;
    let (end, mut at) = (f.metadata()?.len(), 0u64);
    while at + 8 <= end {
        let mut head = [0u8; 16];
        f.seek(SeekFrom::Start(at))?;
        let n = f.read(&mut head)?;
        let size = match u32::from_be_bytes(head[..4].try_into().unwrap()) {
            1 if n == 16 => u64::from_be_bytes(head[8..].try_into().unwrap()),
            small => small as u64,
        };
        match &head[4..8] {
            b"moov" => return Ok(true),
            b"mdat" => return Ok(false),
            _ if size < 8 => return Ok(false),
            _ => at += size,
        }
    }
    Ok(false)
}

/// A start time moved on by some frames. None when the timecode or rate is unusual.
pub fn move_timecode(code: &str, rate: Ratio, frames: i64) -> Option<String> {
    let drop = code.contains(';');
    let parts: Vec<i64> = code.split([':', ';']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [h, m, s, f] = parts[..] else { return None };
    let base = rate.value().round() as i64;
    if f >= base || drop && base % 30 != 0 {
        return None;
    }
    let skip = if drop { base / 15 } else { 0 };
    let minutes = h * 60 + m;
    let mut n = (minutes * 60 + s) * base + f - skip * (minutes - minutes / 10) + frames;
    let (ten, one) = (base * 600 - skip * 9, base * 60 - skip);
    n = n.rem_euclid(ten * 144);
    if drop {
        let (tens, rest) = (n / ten, n % ten);
        n += skip * 9 * tens + if rest >= base * 60 { skip * ((rest - base * 60) / one + 1) } else { 0 };
    }
    let mark = if drop { ';' } else { ':' };
    Some(format!("{:02}:{:02}:{:02}{mark}{:02}", n / base / 3600, n / base / 60 % 60, n / base % 60, n % base))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecode_moves_and_skips_dropped_numbers() {
        let (ntsc, film) = (Ratio(30000, 1001), Ratio(24, 1));
        for (from, rate, n, want) in [
            ("01:00:00:00", film, 25, "01:00:01:01"), ("00:00:59;29", ntsc, 1, "00:01:00;02"), ("00:09:59;29", ntsc, 1, "00:10:00;00"),
            ("00:00:00;00", ntsc, 107892, "01:00:00;00"), ("23:59:59:23", film, 1, "00:00:00:00"),
            ("00:00:59;59", Ratio(60000, 1001), 1, "00:01:00;04"),
        ] {
            assert_eq!(move_timecode(from, rate, n).as_deref(), Some(want), "{from} + {n}");
        }
        assert_eq!(move_timecode("junk", film, 1), None);
    }

    #[test]
    fn usual_rates() {
        assert_eq!(Ratio(2997, 100).usual(), Some(Ratio(30000, 1001)));
        assert_eq!(Ratio(2389, 100).usual(), Some(Ratio(24000, 1001)));
        assert_eq!(Ratio(15, 1).usual(), None);
    }
}
