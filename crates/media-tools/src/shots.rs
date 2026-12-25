//! Find where shots change. Hard cuts are jumps. Fades and dissolves are frames that
//! mix the picture before with the picture after, which camera movement does not do.
use crate::{ff, media_file, round, Originals, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::Stdio,
};

const SIZE: usize = 48 * 27 * 3;
type Frame = Box<[u8]>;

#[derive(Clone, Debug)]
pub struct Boundary {
    pub kind: &'static str,
    pub start: f64,
    pub end: f64,
    /// False when the picture on both sides keeps changing too, as drifting colors do.
    pub sure: bool,
}
impl Boundary {
    pub fn time(&self) -> f64 {
        (self.start + self.end) / 2.
    }
}

/// Decode every picture, small, and hand each one over with its time.
fn frames(file: &Path, mut each: impl FnMut(Frame, f64)) -> Result<()> {
    const FAULT: &str = "Cannot read every frame of this video";
    let mut c = ff::command("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-nostats", "-threads", "4"]);
    ff::input(&mut c, file);
    c.args(["-map", "0:V:0", "-vf", "scale=48:27:flags=area,format=rgb24,showinfo=checksum=0", "-fps_mode", "passthrough"]);
    c.args(["-f", "rawvideo", "-"]).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(ff::missing)?;
    let log = BufReader::new(child.stderr.take().unwrap());
    let (send, times) = std::sync::mpsc::channel::<f64>();
    let reader = std::thread::spawn(move || {
        let mut errors = String::new();
        for line in log.split(b'\n').map_while(|l| l.ok()) {
            let line = String::from_utf8_lossy(&line);
            // It can land in the middle of a line about a picture.
            if line.contains("Error") {
                errors += &line;
            }
            if !line.starts_with("[Parsed_showinfo") {
                continue;
            }
            let time = line.split_once(" pts_time:").and_then(|l| l.1.split_whitespace().next()?.parse().ok());
            if time.is_some_and(|t| send.send(t).is_err()) {
                break;
            }
        }
        errors
    });
    let mut pipe = BufReader::new(child.stdout.take().unwrap());
    let mut frame = vec![0u8; SIZE];
    while pipe.read_exact(&mut frame).is_ok() {
        // The log line comes before its picture. If it is missing, times and pictures no longer pair up.
        let Ok(time) = times.recv() else { break };
        each(frame.clone().into_boxed_slice(), time);
    }
    drop(pipe);
    let ok = child.wait().map_err(|e| e.to_string())?.success();
    let errors = reader.join().map_err(|_| FAULT)?;
    ff::read_to_the_end(file, &errors)?;
    if ok && times.try_recv().is_err() { Ok(()) } else { Err(FAULT.into()) }
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u64).sum::<u64>() as f64 / a.len() as f64
}

fn mean(f: &[u8]) -> f64 {
    f.iter().map(|x| *x as u64).sum::<u64>() as f64 / f.len() as f64
}

fn is_black(f: &[u8]) -> bool {
    mean(f) < 8.
}

/// How alike two pictures are once overall brightness is set aside, from -1 to 1.
fn likeness(a: &[u8], b: &[u8]) -> f64 {
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb) = (0., 0., 0.);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as f64 - ma, *y as f64 - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt().max(1.)
}

/// Best mix of a and b that makes m, and how much of the change it fails to explain.
fn mix(a: &[u8], b: &[u8], m: &[u8]) -> (f64, f64) {
    let (mut dot, mut size, mut own) = (0i64, 0i64, 0i64);
    for ((x, y), z) in a.iter().zip(b).zip(m) {
        let (d, e) = (*y as i64 - *x as i64, *z as i64 - *x as i64);
        dot += d * e;
        size += d * d;
        own += e * e;
    }
    let size = (size as f64).max(1.);
    let share = dot as f64 / size;
    (share, ((own as f64 - share * dot as f64).max(0.) / size).sqrt())
}

/// Whether a change goes out to black, comes in from it, or neither.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    None,
    Out,
    In,
}

/// A gradual change between two times.
#[derive(Clone, Copy)]
struct Blend {
    start: f64,
    end: f64,
    change: f64,
    side: Side,
    sure: bool,
}

/// Works through a recording piece by piece and forgets pictures it no longer needs. Each
/// piece is judged with enough on both sides that the pieces make no difference.
pub struct Detector {
    piece: f64,
    from: Option<f64>,
    frames: Vec<Frame>,
    times: Vec<f64>,
    /// How much each picture differs from the one before.
    steps: Vec<f64>,
    cuts: Vec<(f64, Side)>,
    blends: Vec<Blend>,
}

impl Detector {
    /// The longest change is 3 seconds, and 2 seconds after it are looked at too.
    const MARGIN: f64 = 6.;

    pub fn new(piece_seconds: f64) -> Self {
        Detector { piece: piece_seconds, from: None, frames: vec![], times: vec![], steps: vec![], cuts: vec![], blends: vec![] }
    }

    pub fn push(&mut self, frame: Frame, time: f64) {
        self.steps.push(self.frames.last().map_or(0., |last| difference(last, &frame)));
        self.frames.push(frame);
        self.times.push(time);
        let to = *self.from.get_or_insert(time) + self.piece;
        if time >= to + Self::MARGIN {
            self.scan(to);
            self.from = Some(to);
            let old = self.times.partition_point(|t| *t < to - Self::MARGIN);
            self.frames.drain(..old);
            self.times.drain(..old);
            self.steps.drain(..old);
        }
    }

    fn scan(&mut self, to: f64) {
        let from = self.from.unwrap_or(0.);
        let now = |t: f64| t >= from && t < to;
        let (list, times) = (&self.frames, &self.times);
        let cuts = find_cuts(list, times, &self.steps);
        self.cuts.extend(cuts.iter().filter(|c| now(times[**c])).map(|c| (times[*c], beside_black(list, times, *c))));
        find_blends(list, times, &cuts, now, &mut self.blends);
    }

    pub fn finish(mut self) -> Vec<Boundary> {
        self.scan(f64::INFINITY);
        join(self.cuts, self.blends)
    }
}

fn find_cuts(list: &[Frame], times: &[f64], step: &[f64]) -> Vec<usize> {
    let n = list.len();
    let mut gaps: Vec<f64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f64::total_cmp);
    let rate = gaps.get(gaps.len() / 2).filter(|g| **g > 0.).map_or(30., |g| (1. / g).min(1000.));
    let span = |seconds: f64, least: usize| ((seconds * rate).round() as usize).max(least);
    let (reach, ahead, back) = (span(0.2, 6), span(0.133, 4), span(0.167, 5));
    let is_cut = |i: &usize| {
        let (i, size) = (*i, step[*i]);
        if size <= 8. {
            return false;
        }
        let mut near: Vec<f64> = (i.saturating_sub(reach).max(1)..(i + reach + 1).min(n)).filter(|j| *j != i).map(|j| step[j]).collect();
        near.sort_by(f64::total_cmp);
        let most = near.last().copied().unwrap_or(0.);
        // In a fast montage other cuts are close by. Then the usual step decides, and the two
        // pictures must also be unlike, which low-rate movement between repeated frames is not.
        let montage = || size > 2.5 * near[near.len() / 2] && likeness(&list[i - 1], &list[i]) < 0.5;
        // A flash comes back to the same picture, so it is not a new shot.
        let flash = || (1..=ahead).any(|k| i + k < n && difference(&list[i - 1], &list[i + k]) < size * 0.35)
            || (2..=back).any(|k| i >= k && difference(&list[i - k], &list[i]) < size * 0.35);
        (size > 2.5 * most || montage()) && !flash()
    };
    (1..n).filter(is_cut).collect()
}

/// A quick fade can be one big jump, with black no more than a fifth of a second away.
fn beside_black(list: &[Frame], times: &[f64], cut: usize) -> Side {
    let black = |i: &usize| is_black(&list[*i]);
    let near = |i: &usize| (times[*i] - times[cut]).abs() < 0.21;
    let darker = mean(&list[cut]) < mean(&list[cut - 1]);
    if darker && (cut..list.len()).take_while(near).any(|i| black(&i)) {
        Side::Out
    } else if !darker && (0..cut).rev().take_while(near).any(|i| black(&i)) {
        Side::In
    } else {
        Side::None
    }
}

/// Test windows of about a quarter second to three seconds, on at most 30 pictures a second.
fn find_blends(list: &[Frame], times: &[f64], cuts: &[usize], now: impl Fn(f64) -> bool, found: &mut Vec<Blend>) {
    let mut grid: Vec<usize> = Vec::new();
    for (i, t) in times.iter().enumerate() {
        if grid.last().is_none_or(|g| t - times[*g] > 0.0325) {
            grid.push(i);
        }
    }
    let n = grid.len();
    let (at, picture) = (|g: usize| times[grid[g]], |g: usize| &list[grid[g]]);
    for seconds in [0.2, 0.3, 0.4, 0.533, 0.667, 0.833, 1., 1.267, 1.6, 2., 2.5, 3.] {
        let mut j = 0;
        for i in 0..n {
            while j < n && at(j) - at(i) < seconds - 0.017 {
                j += 1;
            }
            if j == n {
                break;
            }
            let next = cuts.partition_point(|c| *c <= grid[i]);
            if !now(at(i)) || j - i < 5 || cuts.get(next).is_some_and(|c| *c <= grid[j]) {
                continue;
            }
            let (a, b, length) = (picture(i), picture(j), j - i);
            let change = difference(a, b);
            if change < 12. {
                continue;
            }
            // How far the mix strays from a straight line, and how much of the change it leaves unexplained.
            // Movement inside the shots leaves some of both.
            let (mut stray, mut error) = (0f64, 0f64);
            for k in [4, 2, 6, 1, 3, 5, 7] {
                let m = i + length * k / 8;
                let (share, left) = mix(a, b, picture(m));
                stray = stray.max((share - (at(m) - at(i)) / (at(j) - at(i))).abs());
                error = error.max(left);
                if stray > 0.16 || error > 0.6 {
                    break;
                }
            }
            if stray > 0.16 || error > 0.6 {
                continue;
            }
            let side = match (is_black(a), is_black(b)) {
                (false, true) => Side::Out,
                (true, false) => Side::In,
                _ => Side::None,
            };
            // The same picture getting brighter or darker is a lighting change.
            // A dissolve starts and stops. A picture that drifts all the time does not count.
            let half = length / 2;
            let shot = |c: usize| grid.partition_point(|g| *g < c);
            let first = if next > 0 { shot(cuts[next - 1]) } else { 0 };
            let last = cuts.get(next).map_or(n, |c| shot(*c)) - 1;
            let (before, after) = (i.saturating_sub(half).max(first), (j + half).min(last));
            let moved = [difference(picture(before), a), difference(b, picture(after))];
            let around = moved[0].max(moved[1]);
            let (like, stops) = (likeness(a, b), change / around.max(0.01));
            let straight = stray < 0.055 && error < 0.52;
            let real = if side != Side::None {
                // Many fades ease in and out. Then the picture itself must only change in brightness.
                straight || error < 0.2
            } else if i - before < 2 || after - j < 2 {
                false // Nothing shows that it started or stopped.
            } else {
                // Clear signs in one respect make up for movement that blurs another.
                (straight && like < 0.5 && stops > 2.4)
                    || (stray < 0.11 && error < 0.52 && like < 0.35 && stops > 2.55 && change > 30.)
                    || (stray < 0.11 && like < 0.35 && stops > 3.5 && change > 30.)
                    || (stray < 0.065 && error < 0.4 && like < 0.1 && stops > 1.75)
            };
            if real {
                // Colors that drift can pause and look like a dissolve. Around a real one, a picture rests
                // before or after, and the shot that left does not come straight back.
                let wide = (1.5 * (at(j) - at(i)) + 0.5).min(2.);
                let share = |m: usize| mix(a, b, picture(m)).0;
                let rests = moved[0].min(moved[1]) < change * 0.15;
                let sure = side != Side::None || rests
                    && (j..=last).take_while(|m| at(*m) - at(j) <= wide).all(|m| share(m) > 0.5)
                    && (first..=i).rev().take_while(|m| at(i) - at(*m) <= wide).all(|m| share(m) < 0.5);
                found.push(Blend { start: at(i), end: at(j), change, side, sure });
            }
        }
    }
}

/// Merge everything that saw the same change, and put it in order.
fn join(cuts: Vec<(f64, Side)>, mut blends: Vec<Blend>) -> Vec<Boundary> {
    blends.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut groups: Vec<(f64, Vec<Blend>)> = Vec::new();
    for b in blends {
        match groups.last_mut().filter(|(end, g)| b.start < *end && g[0].side == b.side) {
            Some((end, group)) => {
                *end = end.max(b.end);
                group.push(b);
            }
            None => groups.push((b.end, vec![b])),
        }
    }
    let mut all: Vec<(Boundary, Side)> = cuts.into_iter().map(|(t, side)| (Boundary { kind: "cut", start: t, end: t, sure: true }, side)).collect();
    for (_, group) in groups {
        let most = group.iter().map(|g| g.change).fold(0., f64::max);
        // The shortest window that holds nearly the whole change.
        let long = |b: &Blend| b.end - b.start;
        let best = group.iter().filter(|g| g.change > most * 0.93).min_by(|a, b| long(a).total_cmp(&long(b))).unwrap();
        let kind = if best.side == Side::None { "dissolve" } else { "fade" };
        all.push((Boundary { kind, start: best.start, end: best.end, sure: best.sure }, best.side));
    }
    all.sort_by(|a, b| a.0.start.total_cmp(&b.0.start).then(a.0.end.total_cmp(&b.0.end)));
    let (mut dips, mut result): (Vec<_>, Vec<_>) = all.into_iter().partition(|m| m.1 != Side::None);
    // Out to black and back in is one change of shot, however quick each half is.
    dips.dedup_by(|next, last| {
        let quick = [&next.0, &last.0].iter().filter(|b| b.kind == "cut").count();
        let most = match (last.1, next.1, quick) {
            (Side::In, Side::Out, _) => 0., // A short shot lies between them.
            (_, _, 2) => 0.5,
            (a, b, 1) if a == b => 0.25,
            _ => 1.5,
        };
        let same = next.0.start - last.0.end < most;
        if same {
            (last.0.kind, last.0.end, last.1) = ("fade", last.0.end.max(next.0.end), next.1);
        }
        same
    });
    // Part of a long fade can also look like a dissolve. It is the same join.
    result.retain(|(r, _)| r.kind != "dissolve" || !dips.iter().any(|(f, _)| f.kind == "fade" && f.start < r.end && r.start < f.end));
    result.extend(dips);
    result.sort_by(|a, b| a.0.start.total_cmp(&b.0.start));
    result.into_iter().map(|m| m.0).collect()
}

fn times_of(v: &Value) -> Result<Vec<f64>> {
    match v {
        Value::Null => Ok(vec![]),
        Value::Array(a) => a.iter().map(|t| t.as_f64().filter(|t| *t >= 0.).ok_or("Corrections must be times in seconds".into())).collect(),
        _ => Err("Corrections must be lists of times".into()),
    }
}

pub fn run(_output: &Path, config: &Value) -> Result<Value> {
    let source = media_file(&config["file"])?;
    let originals = Originals::of([&source]);
    let (mut add, mut remove) = (times_of(&config["add"])?, times_of(&config["remove"])?);
    // A new pass keeps what a person already corrected.
    if !config["previous"].is_null() {
        let text = std::fs::read_to_string(media_file(&config["previous"])?).map_err(|e| e.to_string())?;
        let old: Value = serde_json::from_str(&text).map_err(|_| "The earlier result cannot be read")?;
        // The same file may be written with other slashes or capitals.
        let same = old["source"].as_str().is_some_and(|f| same_file::is_same_file(f, &source).unwrap_or(false));
        if old["preset"] != "shots" || !same {
            return Err("The earlier result is for a different file".into());
        }
        let near = |list: &[f64], t: f64| list.iter().any(|x| (x - t).abs() < 0.1);
        let old_add: Vec<f64> = times_of(&old["corrections"]["add"])?.into_iter().filter(|t| !near(&remove, *t) && !near(&add, *t)).collect();
        let old_remove: Vec<f64> = times_of(&old["corrections"]["remove"])?.into_iter().filter(|t| !near(&add, *t) && !near(&remove, *t)).collect();
        add.extend(old_add);
        remove.extend(old_remove);
    }
    for list in [&mut add, &mut remove] {
        list.sort_by(f64::total_cmp);
        list.dedup_by(|a, b| round(*a) == round(*b));
    }
    if ff::probe(&source)?.video.is_none() {
        return Err("This file has no picture to look for shots in".into());
    }
    let (mut detector, mut count, mut begin, mut last) = (Detector::new(20.), 0usize, 0., 0.);
    frames(&source, |frame, time| {
        if count == 0 {
            begin = time;
        }
        (count, last) = (count + 1, time);
        detector.push(frame, time);
    })?;
    if count == 0 {
        return Err("This video has no frames that can be read".into());
    }
    let length = last + if count > 1 { (last - begin) / (count - 1) as f64 } else { 0. };
    if add.iter().any(|t| *t >= length) {
        return Err("An added boundary is past the end of the video".into());
    }
    let mut marks: Vec<Value> = detector.finish().into_iter()
        .filter(|b| !remove.iter().chain(&add).any(|t| *t >= b.start - 0.1 && *t <= b.end + 0.1))
        .map(|b| json!({"time": round(b.time()), "type": b.kind, "start": round(b.start), "end": round(b.end), "by": "detector", "sure": b.sure}))
        .collect();
    marks.extend(add.iter().map(|t| json!({"time": round(*t), "type": "cut", "start": round(*t), "end": round(*t), "by": "person", "sure": true})));
    let at = |v: &Value| v["time"].as_f64().unwrap();
    marks.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let mut edges = vec![round(begin)];
    edges.extend(marks.iter().map(at));
    edges.push(round(length));
    let shots: Vec<Value> = edges.windows(2).filter(|w| w[1] > w[0]).map(|w| json!({"start": w[0], "end": w[1]})).collect();
    let mut result = json!({"preset": "shots", "source": source, "frames": count, "duration": round(length), "boundaries": marks,
        "shots": shots, "corrections": {"add": add, "remove": remove}, "review_required": true});
    originals.record(&mut result);
    Ok(result)
}
