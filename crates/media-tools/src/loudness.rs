//! Bring a mix to a loudness target. Plain gain when it fits, a true-peak limiter only when it must.
use crate::{can_read, ff, files::rename_new, media_file, number, round, stated_sound, Originals, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Level {
    pub integrated: f64,
    pub range: f64,
    pub peak: f64,
    /// What was really read: seconds of sound and number of pictures.
    pub seconds: f64,
    pub pictures: u64,
    log: String,
}

/// Holds unfinished passes, and removes only what this job made.
struct Work(PathBuf);
impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn measure(file: &Path, track: usize, video: bool) -> Result<Level> {
    let log = ff::ffmpeg(|c| {
        ff::input(c, file);
        if video {
            c.args(["-map", "0:V:0", "-c:v", "copy"]);
        }
        // After the meter, one plain channel at a known size shows how much sound there was.
        let filter = "ebur128=peak=true:framelog=quiet,aresample=48000:async=1:first_pts=0,pan=mono|c0=c0";
        c.args(["-map", &format!("0:a:{track}"), "-af", filter, "-c:a", "pcm_s16le", "-f", "null", "-"]);
    })
    .map_err(|e| can_read(file).err().unwrap_or(e))?;
    ff::read_to_the_end(file, &log)?;
    let summary = log.rsplit_once("Summary:").ok_or("No loudness measurement")?.1;
    let read = |key: &str| {
        let line = summary.lines().find_map(|l| l.trim().strip_prefix(key))?;
        let word = line.split_whitespace().next()?;
        if word == "-inf" { Some(f64::NEG_INFINITY) } else { word.parse().ok() }
    };
    let total = |key: &str| {
        let digits = summary.rsplit_once(key)?.1.trim_start().split(|c: char| !c.is_ascii_digit()).next()?;
        digits.parse::<u64>().ok()
    };
    Ok(Level {
        integrated: read("I:").ok_or("No loudness measurement")?,
        range: read("LRA:").unwrap_or(0.),
        peak: read("Peak:").ok_or("No peak measurement")?,
        seconds: total("audio:").ok_or("Cannot tell how long this sound is")? as f64 * 1024. / 96000.,
        pictures: if video { total("frame=").ok_or("Cannot count the pictures")? } else { 0 },
        log,
    })
}

pub fn run(output: &Path, config: &Value) -> Result<Value> {
    let source = media_file(&config["file"])?;
    let target = number(config, "target_lufs", -16., -31., -9.)?;
    let ceiling = number(config, "true_peak", -1.5, -9., -0.5)?;
    let track = number(config, "audio_track", 0., 0., 63.)? ;
    if track.fract() != 0. {
        return Err("audio_track must be a whole number".into());
    }
    let track = track as usize;
    let originals = Originals::of([&source]);
    let info = ff::probe(&source)?;
    if track >= info.audio.len() {
        return Err("This file has no such audio track".into());
    }
    let video = info.video.is_some();
    let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let kind = match (video, extension.as_str()) {
        (false, _) => "wav",
        (true, "mov") => "mov",
        (true, "mp4" | "m4v") => "mp4",
        (true, _) => "mkv",
    };
    let done = output.join(format!("master.{kind}"));
    let taken = || format!("This folder already holds a master.{kind}. Nothing was replaced. Use a new folder.");
    if done.exists() {
        return Err(taken());
    }
    let input = measure(&source, track, video)?;
    // Loudness is defined over blocks of 0.4 seconds.
    if input.seconds < 0.4 {
        return Err("This sound is shorter than 0.4 seconds, too short to measure its loudness. Nothing was changed.".into());
    }
    if let Some(stated) = stated_sound(&info, track, &input.log).filter(|s| s - input.seconds > 0.5) {
        return Err(format!("This file is cut short. It should hold {stated:.1} seconds of sound, but only {:.1} can be read.", input.seconds));
    }
    if input.integrated <= -69.9 {
        return Err("This track is silent or too quiet to measure. Nothing was changed.".into());
    }
    let (mut gain, mut limit) = (target - input.integrated, ceiling - 0.3);
    let mut limited = input.peak + gain > ceiling;
    let mut tried: Vec<Value> = Vec::new();
    let work = output.join("passes");
    std::fs::create_dir(&work).map_err(|e| format!("Cannot create a folder for unfinished work. Use a new job folder. ({e})"))?;
    let work = Work(work);
    // Each pass measures the finished, encoded file and corrects what is left.
    for pass in 1..=6 {
        let file = work.0.join(format!("pass-{pass}.{kind}"));
        let mut filter = format!("volume={gain:.3}dB:precision=double");
        if limited {
            // Limit at four times the rate so peaks between samples are caught.
            let ratio = 10f64.powf(limit / 20.);
            filter += &format!(",aresample=192000,alimiter=limit={ratio:.6}:attack=5:release=80:level=false:latency=true");
        }
        filter += ",aresample=48000:async=1:first_pts=0";
        let log = ff::ffmpeg(|c| {
            if kind == "mkv" {
                // AVI and MPEG files leave out times that Matroska needs.
                c.args(["-fflags", "+genpts"]);
            }
            ff::input(c, &source);
            if video {
                c.args(["-map", "0:V:0", "-c:v", "copy"]);
            }
            c.args(["-map", &format!("0:a:{track}"), "-af", &filter, "-ar", "48000"]);
            c.args(if video { &["-c:a", "aac", "-b:a", "256k"][..] } else { &["-c:a", "pcm_s24le"][..] });
            if kind != "wav" && kind != "mkv" {
                c.args(["-movflags", "+faststart"]);
            }
            c.arg(&file);
        })
        .map_err(|e| can_read(&source).err().unwrap_or_else(|| format!("The finished .{kind} file could not be made. Its picture may need converting first. ({e})")))?;
        ff::read_to_the_end(&source, &log)?;
        let level = measure(&file, 0, video)?;
        tried.push(json!({"gain_db": round(gain), "limited": limited, "lufs": level.integrated, "true_peak": level.peak}));
        let (off, over) = (level.integrated - target, level.peak - ceiling);
        if off.abs() <= 0.3 && over <= 0. {
            if (level.seconds - input.seconds).abs() > 0.15 || level.pictures != input.pictures {
                return Err(format!("The finished file does not match its source: {:.2} and {:.2} seconds of sound, {} and {} pictures. It was discarded.",
                    level.seconds, input.seconds, level.pictures, input.pictures));
            }
            let length = ff::probe(&file)?.duration;
            rename_new(&file, &done).map_err(|e| if done.exists() { taken() } else { format!("Cannot name the finished file: {e}") })?;
            let mut result = json!({"preset": "loudness", "output": done, "target_lufs": target, "true_peak_ceiling": ceiling,
                "before": {"lufs": input.integrated, "true_peak": input.peak.max(-120.), "range": input.range},
                "after": {"lufs": level.integrated, "true_peak": level.peak, "range": level.range},
                "gain_db": round(gain), "method": if limited { "gain and limiter" } else { "gain" },
                "passes": tried, "duration": length, "picture": if video { json!("copied") } else { Value::Null },
                "source_audio_tracks": info.audio.len(), "audio_track": track,
                "review_required": true});
            originals.record(&mut result);
            return Ok(result);
        }
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        gain -= off;
        if over > 0. {
            if limited {
                limit -= over + 0.1;
            }
            limited = true;
        }
    }
    Err(format!("Could not reach {target} LUFS under {ceiling} dBTP. Try a lower target. Passes: {}", Value::from(tried)))
}
