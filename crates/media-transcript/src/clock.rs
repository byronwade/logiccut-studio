//! Which frame is on screen at a given moment, from the video's real frame times.
use media_core::{ff, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::Stdio,
};

/// Steady video needs only its exact rate. Anything else keeps the time of every frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    pub rate: [u32; 2],
    pub first: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<Vec<f64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub number: u64,
    pub start: f64,
    /// The middle of the frame. Seek here: players can round a frame's edge to its neighbour.
    pub seek: f64,
}

impl Clock {
    pub fn at(&self, time: f64) -> Frame {
        let length = self.rate[1] as f64 / self.rate[0] as f64;
        let (number, start, end) = match self.times.as_deref() {
            Some(times) if !times.is_empty() => {
                let i = times.partition_point(|t| *t <= time + 1e-6).saturating_sub(1);
                (i as u64, times[i], times.get(i + 1).copied().unwrap_or(times[i] + length))
            }
            _ => {
                let n = ((time - self.first) / length + 1e-6).floor().max(0.);
                (n as u64, self.first + n * length, self.first + (n + 1.) * length)
            }
        };
        Frame { number, start, seek: (start + end) / 2. }
    }
}

fn ratio(text: &str) -> Option<[u32; 2]> {
    let (n, d) = text.split_once('/')?;
    Some([n.parse().ok()?, d.parse().ok()?]).filter(|r: &[u32; 2]| r[0] > 0 && r[1] > 0)
}

/// Read every frame time without decoding pictures.
pub fn read(file: &Path) -> Result<Option<Clock>> {
    let mut c = ff::command("ffprobe");
    c.args(["-v", "error", "-select_streams", "V:0", "-show_entries"]);
    c.args(["format=start_time:stream=r_frame_rate,avg_frame_rate:packet=pts_time,flags", "-of", "compact"]);
    ff::input(&mut c, file);
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
    let (mut times, mut rates, mut zero) = (Vec::<f64>::new(), Vec::new(), 0.);
    // Lines such as packet|pts_time=1.001000|flags=K__
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line.map_err(|e| format!("Cannot read this video's frame times: {e}"))?;
        let value = |key: &str| line.split('|').find_map(|p| p.strip_prefix(key)?.strip_prefix('='));
        let time = |key| value(key).and_then(|v| v.parse::<f64>().ok());
        if line.starts_with("packet|") {
            if !value("flags").unwrap_or("").contains('D') {
                times.extend(time("pts_time"));
            }
        } else if line.starts_with("stream|") {
            rates.extend(["r_frame_rate", "avg_frame_rate"].into_iter().filter_map(|k| ratio(value(k)?)));
        } else if line.starts_with("format|") {
            zero = time("start_time").unwrap_or(0.);
        }
    }
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("Cannot read this video's frame times".into());
    }
    times.iter_mut().for_each(|t| *t -= zero);
    times.sort_by(f64::total_cmp);
    let Some(first) = times.first().copied() else { return Ok(None) };
    for rate in &rates {
        // Matroska rounds times to a millisecond, so allow that much drift and no more.
        let length = rate[1] as f64 / rate[0] as f64;
        if times.iter().enumerate().all(|(i, t)| (t - first - i as f64 * length).abs() < 0.0015) {
            return Ok(Some(Clock { rate: *rate, first, times: None }));
        }
    }
    let rate = rates.last().copied().unwrap_or([25, 1]);
    Ok(Some(Clock { rate, first, times: Some(times) }))
}
