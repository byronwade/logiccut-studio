//! The picture's shape and its real frame times.
use crate::{ff, Result};
use serde_json::Value;
use std::path::Path;

/// Frame times as exact fractions, or as measured times when the rate varies.
#[derive(Clone, Debug)]
pub struct Grid {
    num: i64,
    den: i64,
    /// Microseconds before the first frame.
    offset: i64,
    times: Vec<i64>,
}

impl Grid {
    pub fn new(num: i64, den: i64) -> Self {
        Self { num, den, offset: 0, times: vec![] }
    }

    /// Accepts 25, 29.97 or "30000/1001".
    pub fn parse(v: &Value) -> Result<Self> {
        let bad = "fps must be a frame rate such as 25, 29.97 or 30000/1001";
        if let Some((n, d)) = v.as_str().and_then(|s| s.split_once('/')) {
            let (n, d) = (n.trim().parse::<i64>().map_err(|_| bad)?, d.trim().parse::<i64>().map_err(|_| bad)?);
            return if d > 0 && n / d >= 1 && n / d <= 1000 { Ok(Self::new(n, d)) } else { Err(bad.into()) };
        }
        let f = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|f| (1. ..=1000.).contains(f)).ok_or(bad)?;
        // 23.976, 29.97 and 59.94 are short names for exact NTSC rates.
        let whole = f.ceil();
        if f.fract() > 0. && (f - whole * 1000. / 1001.).abs() < 0.006 {
            return Ok(Self::new(whole as i64 * 1000, 1001));
        }
        Ok(Self::new((f * 1000.).round() as i64, 1000))
    }

    pub fn fps(&self) -> f64 {
        self.num as f64 / self.den as f64
    }

    pub fn varies(&self) -> bool {
        !self.times.is_empty()
    }

    fn micros(&self, frame: i64) -> i64 {
        if let Some(last) = self.times.last() {
            let n = self.times.len() as i64;
            let step = self.den * 1_000_000 / self.num;
            return if frame < n { self.times[frame.max(0) as usize] } else { last + (frame - n + 1) * step };
        }
        self.offset + (frame as i128 * self.den as i128 * 1_000_000).div_euclid(self.num as i128) as i64
    }

    /// The caption time for a frame. Rounded down, because a time even slightly after
    /// the frame would show the caption one frame late.
    pub fn ms(&self, frame: i64) -> i64 {
        self.micros(frame).div_euclid(1000).max(0)
    }

    pub fn nearest(&self, ms: i64) -> i64 {
        let us = ms * 1000;
        if self.times.is_empty() {
            let n = (us - self.offset) as i128 * self.num as i128;
            let d = self.den as i128 * 1_000_000;
            return (2 * n + d).div_euclid(2 * d).max(0) as i64;
        }
        let i = self.times.partition_point(|t| *t < us) as i64;
        if i > 0 && us - self.micros(i - 1) <= self.micros(i) - us { i - 1 } else { i }
    }

    /// ASS only stores hundredths of a second, so fast video is burned in slowed time.
    pub fn stretch(&self) -> i64 {
        let tight = self.times.windows(2).any(|w| w[1] - w[0] < 14_000);
        if self.fps() > 70. || tight { 10 } else { 1 }
    }

    /// A time in hundredths, midway between this frame and the one before, so no
    /// rounding in the renderer can move the caption by a frame.
    pub fn between(&self, frame: i64) -> i64 {
        let before = if frame > 0 { self.micros(frame - 1) } else { self.micros(0) - 20_000 };
        ((before + self.micros(frame)) * self.stretch() + 10_000).div_euclid(20_000).max(0)
    }
}

pub struct Video {
    pub width: i64,
    pub height: i64,
    pub grid: Grid,
    /// Frames in the video, and so the first frame past its end.
    pub frames: i64,
    pub square: bool,
    /// What is wrong, when the file is cut short.
    pub short: Option<String>,
    /// Everything in the file, as FFprobe lists it.
    pub streams: Vec<Value>,
}

impl Video {
    /// A half-copied file still says how long it should be. Compare that with what a finished copy holds.
    pub fn cut(&self, kept: i64) -> Option<String> {
        let what = match &self.short {
            Some(s) => s.clone(),
            None if kept < self.frames => format!("This video should hold {} frames, but only {kept} could be read", self.frames),
            None => return None,
        };
        Some(what + ". It may be damaged or only partly copied.")
    }
}

/// Streams of one kind. Cover pictures are not video.
pub fn of<'a>(streams: &'a [Value], kind: &'a str) -> impl Iterator<Item = &'a Value> {
    streams.iter().filter(move |s| s["codec_type"] == kind && s["disposition"]["attached_pic"] != 1)
}

pub fn codec(stream: &Value) -> &str {
    stream["codec_name"].as_str().unwrap_or("")
}

/// Timecode, sensor and other data tracks. Chapters also look like one in an MP4.
pub fn data(streams: &[Value]) -> usize {
    of(streams, "data").filter(|s| s["codec_tag_string"] != "text").count()
}

/// Pictures really held in a finished file.
pub fn count(file: &Path) -> Result<i64> {
    let out = ffprobe(file, &["-select_streams", "V:0", "-count_packets", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])?;
    String::from_utf8_lossy(&out).trim().trim_end_matches(',').parse().map_err(|_| "Cannot read the finished video back".into())
}

pub fn ffprobe(file: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "error"]).args(args);
    ff::input(&mut c, file);
    let out = c.output().map_err(ff::missing)?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("Cannot read this media: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

pub fn streams(file: &Path) -> Result<Value> {
    let out = ffprobe(file, &["-show_streams", "-show_format", "-of", "json"])?;
    serde_json::from_slice(&out).map_err(|_| "Cannot read this media".into())
}

pub fn probe(file: &Path) -> Result<Video> {
    let v = streams(file)?;
    let list = v["streams"].as_array().cloned().unwrap_or_default();
    let s = of(&list, "video").next().ok_or("This file has no video")?;
    let secs = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    let rate = |key: &str| {
        let (n, d) = s[key].as_str()?.split_once('/')?;
        Some((n.parse::<i64>().ok()?, d.parse::<i64>().ok()?)).filter(|(n, d)| *n > 0 && *d > 0)
    };
    let (num, den) = rate("r_frame_rate").or_else(|| rate("avg_frame_rate")).ok_or("Cannot read the frame rate of this video")?;
    let average = rate("avg_frame_rate").map_or(0., |(n, d)| n as f64 / d as f64);
    let zero = secs(&v["format"]["start_time"]).unwrap_or(0.);
    let start = secs(&s["start_time"]).unwrap_or(zero);
    let mut grid = Grid::new(num, den);
    grid.offset = ((start - zero) * 1e6).round().max(0.) as i64;
    // Matroska keeps the end of each stream in a tag such as 00:00:05.000000000.
    let tagged = s["tags"]["DURATION"].as_str().and_then(|t| t.split(':').try_fold(0., |t, p| Some(t * 60. + p.parse::<f64>().ok()?)));
    let length = secs(&s["duration"]).or(tagged.map(|t| t - (start - zero))).or_else(|| Some(secs(&v["format"]["duration"])? - (start - zero))).unwrap_or(0.);
    let mut frames = s["nb_frames"].as_str().and_then(|n| n.parse().ok()).unwrap_or((length * grid.fps()).round() as i64);
    // When each picture appears, and when the last one goes away, in microseconds.
    let times = || -> Result<(Vec<i64>, i64)> {
        let out = ffprobe(file, &["-select_streams", "V:0", "-show_entries", "packet=pts_time,duration_time", "-of", "csv=p=0"])?;
        let list = String::from_utf8_lossy(&out);
        let micros = |t: f64| (t * 1e6).round() as i64;
        let mut end = 0;
        let mut list: Vec<i64> = list.lines().filter_map(|l| {
            let mut parts = l.trim().split(',').map(|v| v.parse::<f64>().ok());
            let at = parts.next()?.filter(|t| *t >= start - 0.0005)?;
            end = end.max(micros(at - zero + parts.next().flatten().unwrap_or(0.)));
            Some(micros(at - zero))
        }).collect();
        list.sort_unstable();
        list.dedup();
        Ok((list, end))
    };
    let step = 1e6 / grid.fps();
    // A few dropped frames hardly change the average rate, but they do change the count.
    // Matroska states a rate and a length without counting, so there every frame is looked at.
    let varies = s["nb_frames"].is_null() || (grid.fps() / average.max(0.001) - 1.).abs() > 0.001 || frames != (length * grid.fps()).round() as i64;
    let mut short = None;
    if varies {
        // Phones and screen recorders do this, so use every frame's own time.
        let (list, end) = times()?;
        let (Some(first), Some(last)) = (list.first(), list.last()) else {
            return Err("Cannot read the frame times of this video".into());
        };
        frames = list.len() as i64;
        // Only the picture's own length counts here, because sound may run on past it.
        let gap = list.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0) as f64 / 1e6;
        let lasts = (end - first) as f64 / 1e6; // the last picture may be held for a while
        if secs(&s["duration"]).or(tagged.map(|t| t - (start - zero))).is_some_and(|t| t > lasts + (2. * gap).max(1.)) {
            short = Some(format!("This video says it lasts {length:.1} seconds, but its picture stops after {lasts:.1}"));
        }
        // Only the count was off: the frames themselves are evenly spaced.
        if list.windows(2).any(|w| ((w[1] - w[0]) as f64 - step).abs() > 1500.) {
            if last > first {
                (grid.num, grid.den) = ((frames - 1) * 1_000_000, last - first);
            }
            grid.times = list;
        }
    }
    let turn = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64()).unwrap_or(0.);
    let (mut width, mut height) = (s["width"].as_i64().unwrap_or(0), s["height"].as_i64().unwrap_or(0));
    if (turn.abs() % 180. - 90.).abs() < 1. {
        std::mem::swap(&mut width, &mut height); // FFmpeg turns the picture upright before drawing on it
    }
    if width < 16 || height < 16 {
        return Err("Cannot read the size of this video".into());
    }
    let square = matches!(s["sample_aspect_ratio"].as_str(), None | Some("1:1" | "0:1" | "N/A"));
    Ok(Video { width, height, grid, frames, square, short, streams: list })
}
