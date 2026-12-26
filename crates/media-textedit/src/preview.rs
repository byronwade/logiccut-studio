//! Render an edit. Pictures are encoded in pieces that later previews use again, so a change
//! costs only the pieces beside it. Sound is joined sample by sample with short crossfades.
use crate::{edit::Edit, media::{shift, Sound}, save, timeline::Segment, unused};
use media_core::{ff, local_path, number, round, Result};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{atomic::{AtomicUsize, Ordering}, Mutex},
    time::Instant,
};

/// Long stretches are split on a fixed grid of the recording, so a new cut spoils only one piece.
const PIECE_SECONDS: f64 = 20.;

struct Look {
    height: u32,
    crf: u32,
}

impl Look {
    fn size(&self, edit: &Edit) -> (u32, u32) {
        let (w, h) = edit.media.size;
        let height = if self.height == 0 { h } else { self.height as f64 };
        let even = |x: f64| ((x / 2.).round() as u32 * 2).max(2);
        (even(w * height / h), even(height))
    }

    /// Show the source from `lead` seconds after the seek point as steady frames, and keep `pieces`.
    fn filter(&self, edit: &Edit, late: f64, lead: f64, first: i64, pieces: &[Piece]) -> String {
        let rate = edit.media.rate;
        let keep: Vec<String> = pieces.iter().map(|(at, n)| format!("between(n,{},{})", at - first, at - first + n - 1)).collect();
        let end = pieces.last().map_or(0, |(at, n)| at + n - first);
        // A capture can change its picture size. Every piece must still come out the same size.
        let (w, h) = self.size(edit);
        let size = format!("scale=w='2*round(min({w},{h}*dar)/2)':h='2*round(min({h},{w}/dar)/2)':eval=frame:flags=bilinear,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:eval=frame");
        // `fps` shows the latest frame at each moment, which also settles a varying frame rate.
        // Sound can outlast the picture. Then the last frame stays on screen.
        format!("setpts=PTS+{late:.6}/TB,tpad=stop=-1:stop_mode=clone,fps={}/{}:start_time={lead:.6},trim=end_frame={end},select='{}',settb={}/{},setpts=N,{size},setsar=1,format=yuv420p",
            rate.0, rate.1, keep.join("+"), rate.1, rate.0)
    }
}

/// The first thing FFmpeg complained about, without its internal names.
fn reason(log: &str) -> &str {
    let line = log.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("FFmpeg gave no reason.");
    line.strip_prefix('[').and_then(|l| l.split_once("] ")).map_or(line, |l| l.1)
}

/// First source frame and length.
type Piece = (i64, i64);

fn file_of(folder: &Path, p: &Piece) -> PathBuf {
    folder.join(format!("{}-{}.h264", p.0, p.1))
}

/// A running checksum, FNV-1a.
fn sum(start: u64, data: &[u8]) -> u64 {
    data.iter().fold(start, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3))
}
const SUM: u64 = 0xcbf2_9ce4_8422_2325;

/// A saved piece ends with its checksum. A power cut can leave a file empty or full of zeros.
fn is_intact(file: &Path) -> std::io::Result<bool> {
    let mut data = File::open(file)?;
    let size = data.metadata()?.len();
    if size <= 8 {
        return Ok(false);
    }
    let (mut hash, mut chunk) = (SUM, vec![0; 1 << 16]);
    let mut body = (&mut data).take(size - 8);
    loop {
        match body.read(&mut chunk)? {
            0 => break,
            n => hash = sum(hash, &chunk[..n]),
        }
    }
    let mut stored = [0; 8];
    data.read_exact(&mut stored)?;
    Ok(hash == u64::from_le_bytes(stored))
}

/// Pieces close together share one pass over the source, because starting FFmpeg costs more
/// than decoding a few seconds that are not needed.
fn runs(pieces: &[Piece], fps: f64) -> Vec<&[Piece]> {
    let (near, most) = ((5. * fps) as i64, (60. * fps) as i64);
    let (mut list, mut from) = (Vec::new(), 0);
    for i in 1..=pieces.len() {
        let split = i == pieces.len() || {
            let (last, next) = (pieces[i - 1], pieces[i]);
            let gap = next.0 - last.0 - last.1;
            // Moved words can share a frame or two of their pause, which one pass cannot repeat.
            !(0..=near).contains(&gap) || next.0 + next.1 - pieces[from].0 > most || i - from >= 80
        };
        if split && i > from {
            list.push(&pieces[from..i]);
            from = i;
        }
    }
    list
}

/// Encode a run of pieces in one pass and store each as its own closed stretch of H.264.
fn encode_run(edit: &Edit, look: &Look, folder: &Path, pieces: &[Piece]) -> Result<()> {
    // Some formats have no index, and a seek can land after the picture we need. Start earlier there.
    let early = if edit.media.indexed { 0. } else { 12. };
    let mut problem = String::new();
    for early in [early, 30.] {
        let first = pieces[0].0;
        let start = edit.media.rate.time(first);
        let seek = (start - early).min(edit.media.video_end - 1.).max(0.);
        let mut c = ff::command("ffmpeg");
        c.args(["-v", "error", "-nostdin", "-threads", "2"]);
        // Starting the filters again at a size change would lose count of the pictures.
        c.args(["-reinit_filter:v", "0"]);
        if seek > 0. {
            c.args(["-noaccurate_seek", "-ss", &format!("{seek:.6}")]);
        }
        ff::input(&mut c, &edit.source.path);
        let (mut total, mut keys) = (0, Vec::new());
        for (_, n) in pieces {
            keys.push(format!("eq(n,{total})"));
            total += n;
        }
        c.args(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf", &look.filter(edit, shift(edit.media.picture_late, seek), start - seek, first, pieces)]);
        c.args(["-frames:v", &total.to_string(), "-fps_mode", "passthrough", "-force_key_frames", &format!("expr:{}", keys.join("+"))]);
        c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", &look.crf.to_string(), "-bf", "0", "-g", "48", "-threads", "2"]);
        c.args(["-f", "h264", "pipe:1"]).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(ff::missing)?;
        let mut log = child.stderr.take().unwrap();
        let log = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = log.read_to_string(&mut text);
            text
        });
        let made = split(child.stdout.take().unwrap(), folder, pieces);
        if made.is_err() {
            let _ = child.kill();
        }
        let ok = child.wait().map_err(|e| e.to_string())?.success();
        let log = log.join().unwrap_or_default();
        if ok && made? {
            return Ok(());
        }
        problem = format!("Cannot render the picture near {start:.2} s. {}", reason(&log));
    }
    Err(problem)
}

/// A piece being written.
struct Part<'a> {
    piece: &'a Piece,
    out: BufWriter<File>,
    pictures: i64,
    sum: u64,
}

/// Cut one H.264 stream into files by counting pictures. False if some are missing.
fn split(mut stream: impl Read, folder: &Path, pieces: &[Piece]) -> Result<bool> {
    let fail = |e: std::io::Error| format!("Cannot save a preview piece: {e}");
    let temporary = |p: &Piece| file_of(folder, p).with_extension(format!("{}.tmp", std::process::id()));
    let mut queue = pieces.iter();
    let mut open = None::<Part>;
    let mut in_picture = true;
    let (mut held, mut scanned, mut ended) = (Vec::<u8>::new(), 0, false);
    let mut chunk = vec![0; 1 << 16];
    let finish = |open: Option<Part>| -> Result<bool> {
        let Some(Part { piece, mut out, pictures, sum }) = open else { return Ok(true) };
        out.write_all(&sum.to_le_bytes()).and_then(|_| out.flush()).map_err(fail)?;
        drop(out);
        let made = pictures == piece.1;
        if made {
            std::fs::rename(temporary(piece), file_of(folder, piece)).map_err(fail)?;
        } else {
            let _ = std::fs::remove_file(temporary(piece));
        }
        Ok(made)
    };
    loop {
        // A unit runs from one 00 00 01 mark to the next.
        let from = scanned.max(4);
        let mark = held.get(from..).and_then(|h| h.windows(3).position(|w| w == [0, 0, 1])).map(|i| i + from);
        let unit = match mark {
            Some(m) => if held[m - 1] == 0 { m - 1 } else { m },
            None if ended => held.len(),
            None => {
                scanned = held.len().saturating_sub(2);
                let n = stream.read(&mut chunk).map_err(fail)?;
                ended = n == 0;
                held.extend_from_slice(&chunk[..n]);
                continue;
            }
        };
        if unit == 0 {
            break;
        }
        let head = if held.starts_with(&[0, 0, 1]) { 3 } else { 4 };
        let kind = held.get(head).map_or(0, |b| b & 31);
        let slice = matches!(kind, 1 | 5);
        // A slice that starts at the first block starts a picture.
        let opens = !slice || held.get(head + 1).is_some_and(|b| b & 128 != 0);
        if in_picture && opens {
            in_picture = false;
            if open.as_ref().is_none_or(|p| p.pictures == p.piece.1) {
                if !finish(open.take())? {
                    return Ok(false);
                }
                let Some(piece) = queue.next() else { return Ok(false) };
                let out = BufWriter::new(File::create(temporary(piece)).map_err(fail)?);
                open = Some(Part { piece, out, pictures: 0, sum: SUM });
            }
        }
        let part = open.as_mut().unwrap();
        if slice && !in_picture {
            in_picture = true;
            part.pictures += 1;
        }
        part.out.write_all(&held[..unit]).map_err(fail)?;
        part.sum = sum(part.sum, &held[..unit]);
        held.drain(..unit);
        scanned = 0;
    }
    Ok(finish(open)? && queue.next().is_none())
}

/// Crossfade two overlapping stretches. The gains follow how alike they are, so neither room
/// noise dips nor a steady tone swells at the join.
fn blend(old: &[f32], new: &[f32], channels: usize, out: &mut Vec<f32>) {
    let (mut ab, mut aa, mut bb) = (0f64, 1e-12f64, 1e-12f64);
    for (a, b) in old.iter().zip(new) {
        ab += (a * b) as f64;
        aa += (a * a) as f64;
        bb += (b * b) as f64;
    }
    let alike = (ab / (aa * bb).sqrt()).clamp(0., 1.) as f32;
    let count = old.len() / channels;
    for (i, (a, b)) in old.chunks_exact(channels).zip(new.chunks_exact(channels)).enumerate() {
        let (up, down) = ((i as f32 + 0.5) / count as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
        let even = 1. / (1. + 2. * alike * up * down).sqrt();
        out.extend(a.iter().zip(b).map(|(a, b)| (a * down + b * up) * even));
    }
}

/// Write the whole edited sound. Cuts stay where they are: each fade borrows the few
/// milliseconds it needs from beyond the cut.
fn sound(edit: &Edit, segments: &[Segment], fade: i64, out: &mut impl Write) -> Result<()> {
    let channels = edit.media.channels;
    let total = edit.media.rate.sample(edit.media.frames, edit.media.sample_rate);
    let mut source = Sound::new(&edit.source.path, edit.track, &edit.media);
    let mut send = |samples: &[f32], bytes: &mut Vec<u8>| {
        bytes.clear();
        bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        out.write_all(bytes).map_err(|e| format!("Cannot write the sound: {e}"))
    };
    let (mut tail, mut mixed, mut bytes) = (Vec::new(), Vec::new(), Vec::new());
    let mut block = Vec::new();
    let mut before = 0;
    for (i, s) in segments.iter().enumerate() {
        let after = segments.get(i + 1).map_or(0, |n| (fade / 2).min(s.samples / 2).min(n.samples / 2));
        if before > 0 {
            block.resize((2 * before) as usize * channels, 0.);
            source.read(s.source_sample - before, &mut block)?;
            mixed.clear();
            blend(&tail, &block, channels, &mut mixed);
            send(&mixed, &mut bytes)?;
        }
        let edge = fade.min(s.samples / 2).max(1);
        let (mut at, end) = (before, s.samples - after);
        while at < end {
            let n = (end - at).min(32_768);
            block.resize(n as usize * channels, 0.);
            source.read(s.source_sample + at, &mut block)?;
            for (k, frame) in block.chunks_exact_mut(channels).enumerate() {
                let k = at + k as i64;
                if i == 0 && s.source_sample > 0 && k < edge {
                    frame.iter_mut().for_each(|x| *x *= k as f32 / edge as f32);
                }
                if i + 1 == segments.len() && s.source_sample + s.samples < total && s.samples - k <= edge {
                    frame.iter_mut().for_each(|x| *x *= (s.samples - k - 1) as f32 / edge as f32);
                }
            }
            send(&block, &mut bytes)?;
            at += n;
        }
        tail.resize((2 * after) as usize * channels, 0.);
        source.read(s.source_sample + s.samples - after, &mut tail)?;
        before = after;
    }
    Ok(())
}

/// The part of the edit between two of its own frames.
fn window(edit: &Edit, from: i64, to: i64) -> Vec<Segment> {
    let sample = |f| edit.media.rate.sample(f, edit.media.sample_rate);
    edit.timeline.segments.iter().filter(|s| s.at < to && s.at + s.frames > from).map(|s| {
        let (a, b) = (s.at.max(from), (s.at + s.frames).min(to));
        let source = s.source + a - s.at;
        Segment {
            at: a - from, source, frames: b - a,
            at_sample: sample(a - from), source_sample: sample(source), samples: sample(b - from) - sample(a - from),
        }
    }).collect()
}

pub fn job(output: &Path, config: &Value) -> Result<Value> {
    let started = Instant::now();
    unused(output, &["progress.json", "picture.h264", "preview.mp4", "preview.mov", "preview.wav", "preview.m4a", "preview.flac"])?;
    let edit = Edit::load(&local_path(&config["edit"])?)?;
    edit.source.check()?;
    let rate = edit.media.rate;
    let height = number(config, "height", 540., 0., 4320.)?;
    if height > 0. && height < 16. {
        return Err("height must be 0 for the recording's own size, or from 16 to 4320".into());
    }
    let look = Look {
        height: height as u32 / 2 * 2,
        crf: number(config, "crf", 24., 0., 40.)? as u32,
    };
    let fade_ms = number(config, "crossfade_ms", 12., 0., 200.)?;
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let workers = number(config, "workers", (cores / 4).clamp(1, 4) as f64, 1., 16.)? as usize;
    // FLAC (16-bit) writes about five times faster than AAC. AAC suits sharing, and PCM keeps every bit.
    let many = edit.media.channels > 8;
    let codec = match &config["sound"] {
        Value::Null => if many { "pcm" } else { "flac" },
        v => v.as_str().filter(|c| ["flac", "aac", "pcm"].contains(c)).ok_or("sound must be flac, aac or pcm")?,
    };
    if many && codec != "pcm" {
        return Err(format!("This recording has {} sound channels, and {codec} holds up to 8. Choose pcm.", edit.media.channels));
    }
    let length = rate.time(edit.timeline.frames);
    let start = number(config, "start", 0., 0., length).map_err(|_| format!("start must be a time in this edit, from 0 to {} seconds", round(length)))?;
    let from = (start * rate.fps()).round() as i64;
    let seconds = number(config, "seconds", length, 0., f64::MAX).map_err(|_| "seconds must be a number above 0")?.min(length);
    let to = (from + (seconds * rate.fps()).round() as i64).min(edit.timeline.frames);
    if to <= from {
        return Err("Choose a part of the edit that is at least one frame long".into());
    }
    let segments = window(&edit, from, to);
    let fade = (fade_ms / 1000. * edit.media.sample_rate as f64).round() as i64;

    let mut picture = None;
    let (mut made, mut frames_made, mut all) = (0, 0, 0);
    let mut cache_folder = None;
    if edit.media.video {
        let folder = if config["cache"].is_null() { output.join("pieces") } else { local_path(&config["cache"])? };
        let folder = folder.join(key(&edit, &look));
        std::fs::create_dir_all(&folder).map_err(|e| format!("Cannot create the preview cache: {e}"))?;
        let grid = (PIECE_SECONDS * rate.fps()).round() as i64;
        let mut order = Vec::new();
        for s in &segments {
            let (mut at, end) = (s.source, s.source + s.frames);
            while at < end {
                let next = ((at / grid + 1) * grid).min(end);
                order.push((at, next - at));
                at = next;
            }
        }
        let mut todo = order.clone();
        todo.sort_unstable();
        todo.dedup();
        all = todo.len();
        todo.retain(|p| !is_intact(&file_of(&folder, p)).unwrap_or(false));
        (made, frames_made) = (todo.len(), todo.iter().map(|p| p.1).sum());
        encode(&edit, &look, &folder, &todo, workers, output)?;
        picture = Some(join(&folder, &order, output)?);
        cache_folder = Some(folder);
    }
    let pictures_done = started.elapsed().as_secs_f64();

    let audio = edit.media.channels > 0;
    let name = match (edit.media.video, codec) {
        (true, "pcm") => "preview.mov",
        (true, _) => "preview.mp4",
        (false, "pcm") => "preview.wav",
        (false, "aac") => "preview.m4a",
        (false, _) => "preview.flac",
    };
    let file = output.join(name);
    let mut c = ff::command("ffmpeg");
    c.args(["-v", "error", "-n", "-nostats"]);
    if let Some(p) = &picture {
        c.args(["-framerate", &format!("{}/{}", rate.0, rate.1), "-f", "h264", "-i"]).arg(p);
    }
    if audio {
        c.args(["-f", "f32le", "-ar", &edit.media.sample_rate.to_string(), "-ac", &edit.media.channels.to_string(), "-i", "pipe:0"]);
    }
    c.args(["-c:v", "copy"]);
    match codec {
        "pcm" => c.args(["-c:a", "pcm_f32le"]),
        "aac" => c.args(["-c:a", "aac", "-b:a", "192k"]),
        _ => c.args(["-c:a", "flac", "-compression_level", "1", "-sample_fmt", "s16"]),
    };
    if codec == "aac" && edit.media.sample_rate > 48_000 {
        c.args(["-ar", "48000"]);
    }
    if name == "preview.wav" {
        c.args(["-rf64", "auto"]);
    } else if codec == "aac" {
        c.args(["-movflags", "+faststart"]);
    }
    let mut child = c.arg(&file).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(ff::missing)?;
    let mut pipe = BufWriter::with_capacity(1 << 18, child.stdin.take().unwrap());
    let sent = if audio { sound(&edit, &segments, fade, &mut pipe) } else { Ok(()) };
    let sent = sent.and_then(|_| pipe.flush().map_err(|e| format!("Cannot write the sound: {e}")));
    drop(pipe);
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    if let Some(p) = &picture {
        let _ = std::fs::remove_file(p);
    }
    if !done.status.success() {
        return Err(format!("Cannot finish the preview: {}", reason(&String::from_utf8_lossy(&done.stderr))));
    }
    sent?;
    Ok(json!({
        "output": file, "duration": round(rate.time(to - from)), "start": round(rate.time(from)),
        "frames": to - from, "cuts": segments.len() - 1,
        "pieces": all, "pieces_encoded": made, "frames_encoded": frames_made, "cache": cache_folder,
        "seconds": { "picture": round(pictures_done), "total": round(started.elapsed().as_secs_f64()) },
        "original_unchanged": edit.source.check().is_ok(), "warning": edit.media.warning,
    }))
}

/// A folder name that changes with the recording, its frame rate or the look of the preview.
fn key(edit: &Edit, look: &Look) -> String {
    let text = format!("3|{:?}|{:?}|{:?}|{}", edit.source, edit.media.rate, look.size(edit), look.crf);
    format!("{:016x}", sum(SUM, text.as_bytes()))
}

fn encode(edit: &Edit, look: &Look, folder: &Path, todo: &[Piece], workers: usize, output: &Path) -> Result<()> {
    let runs = runs(todo, edit.media.rate.fps());
    let progress = output.join("progress.json");
    save(&progress, format!("{{\"done\":0,\"total\":{}}}", todo.len()).as_bytes())?;
    let next = AtomicUsize::new(0);
    let state = Mutex::new((0, Ok(())));
    std::thread::scope(|scope| {
        for _ in 0..workers.min(runs.len()) {
            scope.spawn(|| {
                while let Some(run) = runs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = encode_run(edit, look, folder, run);
                    let mut s = state.lock().unwrap();
                    s.0 += run.len();
                    let _ = std::fs::write(&progress, format!("{{\"done\":{},\"total\":{}}}", s.0, todo.len()));
                    if result.is_err() {
                        next.store(runs.len(), Ordering::Relaxed);
                        s.1 = result;
                    }
                }
            });
        }
    });
    state.into_inner().unwrap().1
}

/// Each piece starts with its own keyframe and settings, so the stream is just the pieces in order.
fn join(folder: &Path, order: &[Piece], output: &Path) -> Result<PathBuf> {
    let file = output.join("picture.h264");
    let fail = |e: std::io::Error| format!("Cannot join the preview: {e}");
    let mut out = File::create_new(&file).map_err(fail)?;
    for piece in order {
        let part = File::open(file_of(folder, piece)).map_err(fail)?;
        let size = part.metadata().map_err(fail)?.len();
        std::io::copy(&mut part.take(size.saturating_sub(8)), &mut out).map_err(fail)?;
    }
    Ok(file)
}
