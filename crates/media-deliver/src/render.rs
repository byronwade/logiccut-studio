//! A small, exact reference render: the right frame and sample of each clip, stacked and mixed. It exists to prove
//! that two copies of a project produce the same movie. Studio's own renderer does titles, grades and effects.
use crate::{
    audio,
    ff, number, only_keys, probe::{self, extension, listed, Media, Progress, Ratio, IMAGE},
    project::{Project, Source},
    round, threads, Result,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Stdio},
    rc::Rc,
    time::Instant,
};

/// FFmpeg reverses a clip by holding it in memory, so long ones are turned round in parts of this many bytes.
const REVERSED: u64 = 128 << 20;

pub struct Proof {
    pub video: String,
    pub audio: String,
    pub frames: u64,
    pub size: (u32, u32),
    pub left_out: BTreeSet<String>,
    pub file: PathBuf,
}

/// A decoder that is stopped as soon as nobody needs it.
struct Feed {
    child: Child,
    out: ChildStdout,
}
impl Drop for Feed {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Sink {
    child: Child,
    input: Option<ChildStdin>,
}
impl Sink {
    fn finish(mut self) -> Result<()> {
        self.input.take();
        let done = self.child.wait().map_err(|e| e.to_string())?;
        if done.success() { Ok(()) } else { Err("The render could not be saved".into()) }
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        self.input.take();
        let _ = self.child.wait();
    }
}

struct Item<'a> {
    clip: &'a Value,
    file: PathBuf,
    media: Option<Media>,
    at: u64,
    n: u64,
    src: f64,
    speed: f64,
    /// Plays backwards. A still looks the same either way.
    back: bool,
    gain: f64,
    seen: bool,
    heard: bool,
    lut: Option<String>,
}

fn gain(v: &Value) -> f64 {
    v["gain"].as_f64().unwrap_or(0.)
}
fn yes(v: &Value, key: &str) -> bool {
    v[key].as_bool().unwrap_or(false)
}

/// Fill the buffer, or say how much there was.
fn fill(from: &mut impl Read, buffer: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buffer.len() {
        match from.read(&mut buffer[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

struct Stage<'a> {
    folder: &'a Path,
    threads: usize,
    size: (u32, u32),
    rate: Ratio,
}

impl Stage<'_> {
    /// Start reading at the clip, or `skip` seconds of the file later.
    fn start(&self, item: &Item, media: &Media, skip: f64, build: impl FnOnce(&mut std::process::Command, f64)) -> Result<Feed> {
        // Absolute file times all the way, so the same moment is found however the file was cut.
        // A clip may run past the end of its file and hold the last frame, so that frame has to be read.
        let last = media.picture.as_ref().map_or(0., |p| p.end) - 1. - item.src;
        let seek = (item.src + skip.min(last.max(0.)) - 0.5).max(0.);
        let mut c = ff::command("ffmpeg");
        c.current_dir(self.folder).args(["-v", "error", "-nostdin", "-threads", &self.threads.to_string()]);
        if item.clip["kind"] == "image" {
            c.args(["-loop", "1", "-framerate", &self.rate.to_string()]);
        } else {
            c.args(["-copyts", "-noaccurate_seek", "-ss", &format!("{seek:.6}")]);
        }
        ff::input(&mut c, &item.file);
        build(&mut c, media.start + item.src);
        let mut child = c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
        let out = child.stdout.take().unwrap();
        Ok(Feed { child, out })
    }

    /// How many frames of a reversed clip one decoder gives.
    fn part(&self) -> u64 {
        (REVERSED / (self.size.0 as u64 * self.size.1 as u64 * 4)).max(1)
    }

    /// The frames of a clip as raw pictures. A reversed clip gives one part, starting at its frame `first`.
    fn pictures(&self, item: &Item, media: &Media, first: u64) -> Result<Feed> {
        let ((w, h), clip) = (self.size, item.clip);
        // Backwards, frame `first` is this far from the start of the clip.
        let end = item.n - first;
        let begin = if item.back { end.saturating_sub(self.part()) } else { 0 };
        // Exact flags, so one FFmpeg gives the same pixels on every PC.
        let scale = format!("scale={w}:{h}:flags=bicubic+accurate_rnd+bitexact+full_chroma_int");
        let shape = match clip["fit"].as_str().unwrap_or("contain") {
            "stretch" => scale,
            "fill" => format!("{scale}:force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h}"),
            _ => format!("{scale}:force_original_aspect_ratio=decrease:force_divisible_by=2"),
        };
        self.start(item, media, begin as f64 * item.speed / self.rate.value(), |c, from| {
            let mut f = String::new();
            if clip["kind"] != "image" {
                let us = (from * 1e6).round() as i64;
                if item.speed == 0. {
                    f += &format!("settb=AVTB,setpts=PTS-{us},fps=fps={}:start_time=0:round=up,trim=end_frame=1,", self.rate);
                } else {
                    // A twentieth of a frame of slack absorbs clocks that round to a millisecond.
                    let slack = (5e4 / self.rate.value()).round();
                    f += &format!("settb=AVTB,setpts='(PTS-{us})/{}-{slack}',fps=fps={}:start_time=0:round=up,", item.speed, self.rate);
                }
            }
            if item.back {
                f += &format!("tpad=stop_mode=clone:stop=-1,trim=start_frame={begin}:end_frame={end},");
            }
            f += &shape;
            if let Some(lut) = &item.lut {
                f += &format!(",format=gbrp,lut3d=file={lut}");
            }
            f += &format!(",setsar=1,format=rgba,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,");
            f += &if item.back { "reverse".to_owned() } else { format!("tpad=stop_mode=clone:stop=-1,trim=end_frame={end}") };
            c.args(["-map", "0:V:0", "-vf", &f, "-fps_mode", "passthrough", "-f", "rawvideo", "-"]);
        })
    }

    fn sound(&self, item: &Item, media: &Media, length: u64) -> Result<Feed> {
        let track = item.clip["audioTrack"].as_u64().unwrap_or(0) as usize;
        let a = media.sound.get(track).ok_or("A clip uses a sound track its file does not have")?;
        let need = (length as f64 * item.speed).ceil() as u64;
        self.start(item, media, 0., |c, from| {
            let first = (from * a.rate as f64 + 1e-6).round() as i64;
            let mut f = format!("atrim=start_pts={first},asetpts=PTS-{first},aresample=48000:async=1:first_pts=0,{},aformat=sample_fmts=flt,atrim=end_sample={need}", audio::stereo(a.channels as u64));
            if yes(item.clip, "reverse") {
                f += ",areverse";
            }
            let mut speed = item.speed;
            while speed > 2. {
                f += ",atempo=2";
                speed /= 2.;
            }
            while speed < 0.5 {
                f += ",atempo=0.5";
                speed *= 2.;
            }
            if (speed - 1.).abs() > 1e-9 {
                f += &format!(",atempo={speed}");
            }
            c.args(["-map", &format!("0:a:{track}"), "-af", &f, "-f", "f32le", "-"]);
        })
    }
}

/// Settings on a clip that this renderer understands or that do not change the result.
const KNOWN: &[&str] = &["id", "asset", "track", "kind", "name", "at", "n", "src", "speed", "reverse", "fit", "opacity", "gain", "mute",
    "hidden", "audioTrack", "lut", "color", "label", "link", "group", "locked"];

fn quiet(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.),
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.values().all(quiet),
    }
}

/// Finished renders of nested projects, so each is made once however often it is used.
type Nested = HashMap<*const Project, (PathBuf, BTreeSet<String>)>;

/// Render to a lossless file in `folder` and hash every frame and sample on the way.
pub fn render(project: &Project, folder: &Path, name: &str, height: u32, threads: usize, say: &mut dyn FnMut(f64)) -> Result<Proof> {
    let mut nested = Nested::new();
    let made = draw(project, folder, name, height, threads, &mut nested, say);
    for (file, _) in nested.into_values() {
        let _ = fs::remove_file(file);
    }
    made
}

fn draw(project: &Project, folder: &Path, name: &str, height: u32, threads: usize, nested: &mut Nested, say: &mut dyn FnMut(f64)) -> Result<Proof> {
    let m = &project.movie;
    let (w, h) = (m["width"].as_f64().unwrap_or(1920.), m["height"].as_f64().unwrap_or(1080.));
    if !(16. ..=16384.).contains(&w) || !(16. ..=16384.).contains(&h) {
        return Err("The movie has no usable frame size".into());
    }
    let size = (((w / h * height as f64 / 2.).round() * 2.).max(2.) as u32, height);
    let rate = project.rate()?;
    let mut left_out = BTreeSet::new();
    let (mut items, mut luts) = (Vec::new(), BTreeMap::new());
    let mut total = 0;
    let tracks = m["tracks"].as_array().unwrap();
    for (order, track) in tracks.iter().enumerate() {
        let mut row: Vec<&Value> = project.clips().iter().filter(|c| c["track"] == track["id"]).collect();
        row.sort_by_key(|c| c["at"].as_u64());
        for clip in row {
            let (Some(at), Some(n)) = (clip["at"].as_u64(), clip["n"].as_u64()) else { return Err("A clip has unusable timing".into()) };
            total = total.max(at + n);
            let kind = clip["kind"].as_str().unwrap_or("");
            if !matches!(kind, "video" | "audio" | "image") {
                left_out.insert(format!("{kind} clips"));
                continue;
            }
            for (k, v) in clip.as_object().unwrap() {
                if !KNOWN.contains(&k.as_str()) && !quiet(v) {
                    left_out.insert(k.clone());
                }
            }
            let id = clip["asset"].as_str().unwrap_or("");
            let file = match project.paths.get(id) {
                None => return Err(format!("{} is not connected to a file", clip["name"].as_str().unwrap_or(id))),
                Some(Source::File(f)) => f.clone(),
                Some(Source::Project(p)) => {
                    if !nested.contains_key(&Rc::as_ptr(p)) {
                        let made = draw(p, folder, &format!("{name}-{}", nested.len() + 1), height, threads, nested, &mut |_| {})?;
                        nested.insert(Rc::as_ptr(p), (made.file, made.left_out));
                    }
                    let (file, missed) = &nested[&Rc::as_ptr(p)];
                    left_out.extend(missed.iter().cloned());
                    file.clone()
                }
            };
            let lut = match clip["lut"].as_str() {
                None => None,
                Some(id) => {
                    let extra = project.extras.iter().find(|e| e.id == id).ok_or_else(|| format!("The LUT {id} is not in the project"))?;
                    if !luts.contains_key(id) {
                        // A plain name in our own folder keeps the filter free of anything that needs quoting.
                        let plain = format!("{name}-lut-{}.cube", luts.len() + 1);
                        fs::copy(&extra.path, folder.join(&plain)).map_err(|e| format!("Cannot read the LUT {}: {e}", extra.path.display()))?;
                        luts.insert(id.to_owned(), plain);
                    }
                    luts.get(id).cloned()
                }
            };
            items.push((order, Item {
                clip, file, media: None, at, n, lut,
                src: clip["src"].as_f64().unwrap_or(0.),
                speed: clip["speed"].as_f64().unwrap_or(1.),
                back: kind == "video" && yes(clip, "reverse") && clip["speed"].as_f64() != Some(0.),
                gain: 10f64.powf((gain(clip) + gain(track)) / 20.),
                seen: kind != "audio" && !yes(clip, "hidden") && !yes(track, "hidden"),
                heard: kind != "image" && !yes(clip, "mute") && !yes(track, "mute"),
            }));
        }
    }
    if total == 0 {
        return Err("The movie is empty".into());
    }
    let mut probed: BTreeMap<PathBuf, Media> = BTreeMap::new();
    for (_, i) in &mut items {
        if !probed.contains_key(&i.file) {
            let media = probe::read(&i.file).map_err(|e| format!("{}: {e}", i.file.display()))?;
            probed.insert(i.file.clone(), media);
        }
        let media = probed[&i.file].clone();
        i.seen &= media.picture.is_some();
        i.heard &= !media.sound.is_empty() && i.speed > 0. && !listed(&extension(&i.file), IMAGE);
        i.media = Some(media);
    }
    let stage = Stage { folder, threads, size, rate };
    let (picture_file, sound_file, file) = (folder.join(format!("{name}-v.nut")), folder.join(format!("{name}-a.raw")), folder.join(format!("{name}.nut")));

    // The picture. Decoders start when their clip does and stop with it, so long timelines stay cheap.
    let bytes = size.0 as usize * size.1 as usize * 4;
    let mut c = ff::command("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-n", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", size.0, size.1), "-r", &rate.to_string(), "-i", "pipe:0"]);
    c.args(["-c:v", "ffv1", "-level", "3", "-slices", "4", "-pix_fmt", "bgr0", "-threads", &threads.to_string()]).arg(&picture_file);
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(ff::missing)?;
    let mut sink = Sink { input: child.stdin.take(), child };
    let mut waiting: Vec<&(usize, Item)> = items.iter().filter(|i| i.1.seen).collect();
    waiting.sort_by_key(|i| std::cmp::Reverse(i.1.at));
    let mut live: Vec<(usize, &Item, Feed)> = Vec::new();
    let (mut hash, mut canvas, mut layer) = (Sha256::new(), vec![0u8; bytes], vec![0u8; bytes]);
    for frame in 0..total {
        live.retain(|(_, i, _)| i.at + i.n > frame);
        while waiting.last().is_some_and(|i| i.1.at <= frame) {
            let (order, item) = waiting.pop().unwrap();
            live.push((*order, item, stage.pictures(item, item.media.as_ref().unwrap(), 0)?));
        }
        live.sort_by_key(|l| l.0);
        canvas.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 0, 255]));
        for (_, item, feed) in &mut live {
            let shown = frame - item.at;
            if item.back && shown > 0 && shown % stage.part() == 0 {
                *feed = stage.pictures(item, item.media.as_ref().unwrap(), shown)?;
            }
            if fill(&mut feed.out, &mut layer) != bytes {
                let end = feed.child.wait().map_or_else(|e| e.to_string(), |s| s.to_string());
                return Err(format!("{} could not be shown at frame {frame}. FFmpeg stopped early ({end})", item.file.display()));
            }
            let strength = (item.clip["opacity"].as_f64().unwrap_or(1.).clamp(0., 1.) * 256.).round() as u32;
            for (under, over) in canvas.chunks_exact_mut(4).zip(layer.chunks_exact(4)) {
                match over[3] as u32 * strength / 255 {
                    256 => under[..3].copy_from_slice(&over[..3]),
                    0 => {}
                    a => (0..3).for_each(|k| under[k] = ((over[k] as u32 * a + under[k] as u32 * (256 - a)) >> 8) as u8),
                }
            }
        }
        hash.update(&canvas);
        sink.input.as_mut().unwrap().write_all(&canvas).map_err(|e| format!("The render could not be saved: {e}"))?;
        say(0.8 * frame as f64 / total as f64);
    }
    drop(live);
    sink.finish()?;
    let video = crate::disk::hex(hash);

    // The sound, mixed on its own sample clock.
    let sample = |frame: u64| (frame as u128 * 48000 * rate.1 as u128 * 2 + rate.0 as u128).div_euclid(rate.0 as u128 * 2) as u64;
    let end = sample(total);
    let mut raw = std::io::BufWriter::new(fs::File::create_new(&sound_file).map_err(|e| e.to_string())?);
    let mut waiting: Vec<&Item> = items.iter().map(|i| &i.1).filter(|i| i.heard).collect();
    waiting.sort_by_key(|i| std::cmp::Reverse(i.at));
    let mut live: Vec<(&Item, Feed)> = Vec::new();
    let mut hash = Sha256::new();
    const BLOCK: u64 = 24000;
    let mut at = 0;
    while at < end {
        let n = BLOCK.min(end - at);
        while waiting.last().is_some_and(|i| sample(i.at) < at + n) {
            let item = waiting.pop().unwrap();
            live.push((item, stage.sound(item, item.media.as_ref().unwrap(), sample(item.at + item.n) - sample(item.at))?));
        }
        let mut mix = vec![0f64; n as usize * 2];
        for (item, feed) in &mut live {
            let (from, to) = (sample(item.at).max(at), sample(item.at + item.n).min(at + n));
            if from >= to {
                continue;
            }
            // Sound that ends early leaves silence.
            let mut bytes = vec![0u8; (to - from) as usize * 8];
            fill(&mut feed.out, &mut bytes);
            for (slot, b) in mix[(from - at) as usize * 2..].iter_mut().zip(bytes.chunks_exact(4)) {
                *slot += f32::from_le_bytes(b.try_into().unwrap()) as f64 * item.gain;
            }
        }
        live.retain(|(i, _)| sample(i.at + i.n) > at + n);
        let out: Vec<u8> = mix.iter().flat_map(|v| ((v * 32767.).round().clamp(-32768., 32767.) as i16).to_le_bytes()).collect();
        hash.update(&out);
        raw.write_all(&out).map_err(|e| format!("The render could not be saved: {e}"))?;
        at += n;
        say(0.8 + 0.2 * at as f64 / end as f64);
    }
    raw.flush().map_err(|e| e.to_string())?;
    drop(raw);
    probe::ffmpeg(threads, |c| {
        ff::input(c, &picture_file);
        c.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"]).arg(&sound_file).args(["-map", "0:v", "-map", "1:a", "-c", "copy"]).arg(&file);
    }, |_| {})?;
    for used in [picture_file, sound_file].into_iter().chain(luts.into_values().map(|l| folder.join(l))) {
        let _ = fs::remove_file(used);
    }
    Ok(Proof { video, audio: crate::disk::hex(hash), frames: total, size, left_out, file })
}

impl Proof {
    pub fn describe(&self) -> Value {
        json!({"video_sha256": self.video, "audio_sha256": self.audio, "frames": self.frames, "width": self.size.0, "height": self.size.1, "not_included": self.left_out})
    }
}

pub fn run(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["project", "height", "threads"])?;
    let project = Project::load(&config["project"])?;
    let own = project.movie["height"].as_f64().unwrap_or(1080.).clamp(64., 4320.);
    let height = (number(config, "height", own, 64., 4320.)? / 2.) as u32 * 2;
    let (clock, mut progress) = (Instant::now(), Progress::new(output));
    let made = render(&project, output, "render", height, threads(config)?, &mut |at| progress.say(at, "Rendering"))?;
    progress.say(1., "Done");
    let seconds = made.frames as f64 / project.rate()?.value();
    let took = clock.elapsed().as_secs_f64();
    let mut v = made.describe();
    v["preset"] = json!("project-render");
    v["output"] = json!(made.file);
    v["duration"] = json!(round(seconds));
    v["seconds"] = json!(round(took));
    v["times_real_time"] = json!(round(seconds / took.max(0.001)));
    v["original_preserved"] = json!(true);
    Ok(v)
}
