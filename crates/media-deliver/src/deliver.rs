//! Turn one finished video into versioned files for each place it will be shown.
use crate::{
    audio, disk,
    encoder::{self, Bench, Job},
    ff, list, media_file, names, names::Template, only_keys, presets,
    presets::{Fit, Target},
    probe::{self, Media, Picture, Progress, Ratio},
    round, text, threads, Result,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

/// Marks the list left beside finished files, so a cleanup knows them.
pub const LIST: &str = "logiccut.delivery/1";
/// Damage longer than this, in seconds, means a delivery is not complete.
const DAMAGE: f64 = 0.5;
const TEMPLATE: &str = "{title}_{target}_{language}_v{version}";
/// Windows programs still trip over anything longer.
const LONGEST: usize = 240;

struct Look {
    filter: String,
    size: (u32, u32),
    rate: Ratio,
    frames: i64,
    color: [String; 3],
    notes: Vec<String>,
}

fn even(n: f64) -> u32 {
    ((n / 2.).round() * 2.).max(2.) as u32
}

/// The size a player shows, after rotation and pixel shape.
fn shown(p: &Picture) -> (f64, f64) {
    let (w, h) = (p.width as f64 * p.sar, p.height as f64);
    if p.rotation.rem_euclid(180) == 90 { (h, w) } else { (w, h) }
}

fn rgb(p: &Picture) -> bool {
    ["rgb", "bgr", "gbr", "0rgb", "0bgr", "argb", "abgr", "pal8", "x2"].iter().any(|k| p.pixels.starts_with(k))
}

/// Matrix, primaries, transfer and range, with a guess for whatever the file does not say.
fn color(p: &Picture) -> ([String; 3], &'static str, bool) {
    let old = p.height < 700 && p.width < 1200;
    let tv = if matches!(p.height, 576 | 288) { ("bt470bg", "bt470bg") } else { ("smpte170m", "smpte170m") };
    let guess = if old { tv } else { ("bt709", "bt709") };
    let or = |v: &str, d: &str| if v.is_empty() || v == "reserved" { d.to_owned() } else { v.to_owned() };
    // One known value says more about the others than the picture size does.
    let known = match (p.matrix.as_str(), p.primaries.as_str()) {
        ("bt709", _) | ("", "bt709") => ("bt709", "bt709"),
        ("smpte170m", _) | ("", "smpte170m") => ("smpte170m", "smpte170m"),
        ("bt470bg", _) | ("", "bt470bg") => ("bt470bg", "bt470bg"),
        ("bt2020nc" | "bt2020c", _) | ("", "bt2020") => ("bt2020nc", "bt2020"),
        _ => guess,
    };
    if rgb(p) {
        return (["gbr".into(), or(&p.primaries, "bt709"), "bt709".into()], "full", false);
    }
    let full = p.range == "pc" || p.pixels.starts_with("yuvj");
    let transfer = match p.transfer.as_str() { t @ ("smpte2084" | "arib-std-b67") => t, _ => "bt709" };
    ([or(&p.matrix, known.0).replace("gbr", "bt709"), or(&p.primaries, known.1), transfer.into()],
        if full { "full" } else { "limited" }, p.matrix.is_empty() || p.primaries.is_empty() && known.1 != "bt709")
}

fn look(media: &Media, p: &Picture, t: &Target) -> Result<Look> {
    let mut notes = Vec::new();
    let master = t.video == "prores";
    let own = if p.steady { p.rate } else { p.rate.usual().unwrap_or(p.rate) };
    let rate = t.rate.unwrap_or_else(|| {
        let mut r = own;
        while r.value() > t.max_rate + 0.01 {
            r = Ratio(r.0, r.1 * 2).reduced();
        }
        r
    });
    if !p.steady {
        notes.push(format!("The frames of the master are not evenly spaced. They are now a steady {:.3} a second.", rate.value()));
    } else if (rate.value() / own.value() - 1.).abs() > 0.0005 {
        notes.push(format!("The frame rate changed from {:.3} to {:.3}.", own.value(), rate.value()));
    }
    let end = if media.duration > p.end + 0.5 {
        notes.push("The sound is longer than the picture, so the last frame is held.".into());
        media.duration
    } else {
        p.end
    };
    let frames = ((end * rate.value()).round() as i64).max(1);

    let (dw, dh) = shown(p);
    // Video sizes are even, so an odd last row or column is left out instead of stretching the whole picture.
    let odd = (p.width | p.height) & 1 == 1;
    let own = if p.sar == 1. { ((dw as u32 & !1).max(2), (dh as u32 & !1).max(2)) } else { (even(dw), even(dh)) };
    let (w, h) = t.size.unwrap_or(own);
    if odd {
        notes.push("The picture has an odd size, so one line of pixels at its edge was left out.".into());
    }
    let (tw, th) = (w as f64, h as f64);
    // Rotation is applied before the filters, so work in upright stored pixels.
    let turned = p.rotation.rem_euclid(180) == 90;
    let (sw, sh) = if turned { (p.height as f64, p.width as f64) } else { (p.width as f64, p.height as f64) };
    let same_shape = (dw / dh - tw / th).abs() < 0.01 * tw / th;
    let fit = if same_shape { Fit::Fill } else { t.fit };
    let (cover, inside) = ((tw / dw).max(th / dh), (tw / dw).min(th / dh));
    let crop = |scale: f64| {
        let part = |stored: f64, shown: f64, target: f64, focus: f64| {
            let keep = even(stored * (target / scale / shown).min(1.)).min((stored as u32 & !1).max(1));
            (keep, ((((stored - keep as f64) * focus) / 2.).round() as u32 * 2).min((stored as u32 - keep) & !1))
        };
        let ((cw, x), (ch, y)) = (part(sw, dw, tw, t.focus.0), part(sh, dh, th, t.focus.1));
        (cw, ch, x, y)
    };
    if (if fit == Fit::Fill { cover } else { inside }) > 1.01 {
        notes.push("The picture was enlarged. It cannot be sharper than the master.".into());
    }

    let (from, range, guessed) = color(p);
    let hdr = matches!(from[2].as_str(), "smpte2084" | "arib-std-b67");
    let to: [String; 3] = if master { from.clone() } else { ["bt709"; 3].map(String::from) };
    // Pictures stored as RGB become ordinary video color.
    let to = if to[0] == "gbr" { ["bt709"; 3].map(String::from) } else { to };
    if guessed && !rgb(p) {
        notes.push(format!("The master does not name its colors, so {} was assumed.", if from[0] == "bt709" { "HD color (BT.709)" } else { "SD color (BT.601)" }));
    }
    if hdr && !master {
        notes.push("The master is HDR. It was converted to standard range. Check bright areas.".into());
    }
    if p.pixels.contains('a') && (rgb(p) && !p.pixels.starts_with("pal") || p.pixels.starts_with("yuva")) {
        notes.push("Transparency is not kept.".into());
    }
    let pixels = if master { "yuv422p10le" } else { "yuv420p" };
    let scale = |w: u32, h: u32| {
        let input = format!("matrixin={}:primariesin={}:transferin={}:rangein={range}", from[0], from[1], from[2]);
        let size = format!("w={w}:h={h}:filter=lanczos");
        if hdr && !master {
            // Paper white is 203 nits. Up to there tones stay close to the master, and highlights ease off up to 1000 nits.
            format!("zscale={size}:{input}:transfer=linear:npl=203,format=gbrpf32le,zscale=primaries=bt709,tonemap=mobius:peak=4.93:desat=0,\
                     zscale=transfer=bt709:matrix=bt709:range=limited:dither=ordered,format={pixels}")
        } else {
            format!("zscale={size}:{input}:matrix={}:primaries={}:transfer={}:range=limited:dither=ordered,format={pixels}", to[0], to[1], to[2])
        }
    };
    let mut head = String::new();
    if p.interlaced {
        head += "bwdif=mode=send_frame,";
        notes.push("The master is interlaced. It was converted to whole frames.".into());
    }
    head += &format!("fps=fps={rate}:start_time=0:round=near,tpad=stop_mode=clone:stop=-1,trim=end_frame={frames}");
    if rgb(p) {
        head += ",format=gbrp";
    }
    let (cw, ch, x, y) = crop(cover);
    let filled = format!("crop={cw}:{ch}:{x}:{y}:exact=1");
    let (iw, ih) = (even(dw * inside).min(w), even(dh * inside).min(h));
    let (px, py) = ((w - iw) / 4 * 2, (h - ih) / 4 * 2);
    let whole = if odd { format!("crop={}:{}:0:0:exact=1,", (sw as u32 & !1).max(1), (sh as u32 & !1).max(1)) } else { String::new() };
    let body = match fit {
        Fit::Fill => {
            if !same_shape {
                notes.push(format!("{:.0}% of the picture is cut off to fill the frame.", 100. * (1. - cw as f64 * ch as f64 / (sw * sh))));
            }
            format!("{head},{filled},{}", scale(w, h))
        }
        Fit::Fit => format!("{head},{whole}{},pad={w}:{h}:{px}:{py}:black", scale(iw, ih)),
        Fit::Blur => format!("{head},split[a][b];[a]{filled},{},gblur=sigma=12,lutyuv=y='16+(val-16)*0.6',scale={w}:{h}:flags=bicubic[back];\
                              [b]{whole}{}[front];[back][front]overlay={px}:{py}:format=auto,format={pixels}", scale(even(tw / 4.), even(th / 4.)), scale(iw, ih)),
    };
    let filter = format!("[0:{}]{body},setsar=1,setparams=range=tv:field_mode=prog:colorspace={}:color_primaries={}:color_trc={}[v]", p.index, to[0], to[1], to[2]);
    Ok(Look { filter, size: (w, h), rate, frames, color: to, notes })
}

struct Ready {
    target: Target,
    look: Option<Look>,
    around: (String, String),
    kind: &'static str,
}

struct Shared<'a> {
    source: &'a Path,
    media: &'a Media,
    folder: &'a Path,
    destination: &'a Path,
    title: &'a str,
    wanted: &'a str,
    threads: usize,
}

/// Decode a second at the start, middle and end. Broken files show here before a site rejects them.
fn plays(file: &Path, duration: f64, threads: usize) -> Result<()> {
    for at in [0., duration / 2. - 0.5, duration - 1.] {
        let log = probe::ffmpeg(threads, |c| {
            c.args(["-v", "error", "-ss", &format!("{:.3}", at.max(0.))]);
            ff::input(c, file);
            c.args(["-t", "1", "-f", "null", "-"]);
        }, |_| {})?;
        if !log.trim().is_empty() {
            return Err(format!("The finished file does not play cleanly near {:.0} seconds", at.max(0.)));
        }
    }
    Ok(())
}

fn build(s: &Shared, r: &Ready, name: &str, sounds: &mut Vec<(audio::Want, audio::Sound)>, bench: &mut Bench, say: &mut dyn FnMut(f64, &str)) -> Result<Value> {
    let clock = Instant::now();
    let t = &r.target;
    let file = s.destination.join(format!("{name}.{}", r.kind));
    let part = s.destination.join(format!("{name}.logiccut-part.{}", r.kind));
    let tracks: Vec<usize> = match t.track {
        Some(n) => vec![n],
        // A loudness target makes one finished mix.
        None if t.video == "prores" && t.lufs.is_none() => (0..s.media.sound.len()).collect(),
        None => s.media.sound.first().map(|_| 0).into_iter().collect(),
    };
    let mut notes = r.look.as_ref().map_or(vec![], |l| l.notes.clone());
    if tracks.is_empty() {
        notes.push("The master has no sound, so this file has none.".into());
    }
    if tracks.len() < s.media.sound.len() && t.track.is_none() {
        let more = if t.video == "prores" { " Leave the loudness target out to keep them all." } else { "" };
        notes.push(format!("The master has {} sound tracks. This file has only the first.{more}", s.media.sound.len()));
    }
    let seconds = match (&r.look, tracks.first()) {
        (Some(l), _) => l.frames as f64 / l.rate.value(),
        // Sound on its own lasts as long as its own track, not as long as the picture.
        (None, Some(n)) => match s.media.sound[*n].end {
            Some(end) => end,
            None => probe::ends(s.source, None)?.get(&s.media.sound[*n].index).map_or(s.media.duration, |e| e - s.media.start),
        },
        _ => s.media.duration,
    };
    let samples = r.look.as_ref().map(|_| (seconds * 48000.).round() as i64);
    // A master keeps every track as it is. Everything else gets one track, made once and reused.
    let sound = if t.video == "prores" && t.lufs.is_none() || tracks.is_empty() {
        None
    } else {
        let want = audio::Want {
            track: tracks[0], channels: s.media.sound[tracks[0]].channels as u64, codec: t.audio, kbps: t.audio_kbps, lufs: t.lufs, peak: t.peak, samples,
            title: s.title.into(), language: t.language.clone(),
        };
        let found = sounds.iter().position(|(w, _)| *w == want);
        let i = match found {
            Some(i) => i,
            None => {
                let share = if r.look.is_some() { 0.15 } else { 0.9 };
                let made = audio::make(s.source, s.folder, sounds.len(), &want, s.threads, |at| say(at / seconds * share, "Setting the loudness"))?;
                sounds.push((want, made));
                sounds.len() - 1
            }
        };
        Some(&sounds[i].1)
    };
    if let Some(note) = sound.and_then(|s| s.report["note"].as_str()) {
        notes.push(note.into());
    }

    let mut lost = sound.map_or(0., |s| s.lost);
    let mut used = Value::Null;
    let (mut hardware, mut tests) = (false, vec![]);
    let clean = |e: String| { let _ = fs::remove_file(&part); e };
    if let Some(l) = &r.look {
        let job = Job { codec: t.video, width: l.size.0, height: l.size.1, rate: l.rate, quality: t.quality, color: l.color.clone() };
        let choice = bench.choose(&job, s.wanted, s.folder, s.threads);
        tests = choice.report;
        let last = choice.order.len() - 1;
        for (i, name) in choice.order.iter().enumerate() {
            let done = probe::ffmpeg(s.threads, |c| {
                c.args(probe::COUNT);
                ff::input(c, s.source);
                if let Some(a) = sound {
                    ff::input(c, &a.file);
                }
                c.args(["-filter_complex", &l.filter, "-map", "[v]"]);
                if sound.is_some() {
                    c.args(["-map", "1:a:0", "-c:a", "copy"]);
                } else if !tracks.is_empty() {
                    for n in &tracks {
                        c.args(["-map", &format!("0:a:{n}")]);
                    }
                    c.args(["-af", &audio::timing(samples), "-ar", "48000"]).args(audio::encoder(t.audio, t.audio_kbps));
                }
                c.args(["-map_metadata", "-1", "-map_chapters", "-1", "-metadata", &format!("title={}", s.title)]);
                for (out, n) in tracks.iter().enumerate() {
                    if let Some(l) = t.language.as_ref().or(s.media.sound[*n].language.as_ref()) {
                        c.args([&format!("-metadata:s:a:{out}"), &format!("language={}", audio::iso(l))]);
                    }
                }
                let code = s.media.picture.as_ref().and_then(|p| p.timecode.as_deref().filter(|_| p.rate == l.rate));
                if let Some(code) = code.filter(|_| t.video == "prores") {
                    c.args(["-timecode", code]);
                }
                job.args(c, name, s.threads);
                c.args(["-movflags", "+faststart+write_colr"]).arg(&part);
            }, |at| say(0.15 + 0.8 * at / seconds, "Encoding"))
            .and_then(|log| match job.faults(&part, l.frames)? {
                w if w.is_empty() => plays(&part, seconds, s.threads).map(|_| lost = lost.max(probe::unreadable(&log))),
                w => Err(format!("The finished file was wrong: {}", w.join(", "))),
            });
            match done {
                Ok(()) => {
                    hardware = i < last;
                    used = json!(name);
                    break;
                }
                Err(e) if i == last => return Err(clean(e)),
                Err(e) => {
                    let _ = fs::remove_file(&part);
                    tests.push(json!({"encoder": name, "passed": false, "reason": format!("It failed on the real video: {}", e.chars().take(300).collect::<String>())}));
                    notes.push("The graphics card could not finish this file, so it was made again in software.".into());
                }
            }
        }
        if s.wanted != "auto" && s.wanted != "software" && t.video != "prores" && !hardware && notes.iter().all(|n| !n.starts_with("The graphics")) {
            notes.push("The encoder you chose does not work on this PC, so software was used.".into());
        }
    } else {
        let a = sound.ok_or("This master has no sound to deliver")?;
        disk::copy_new(&a.file, &part).map_err(|e| clean(format!("Cannot write the file: {e}")))?;
    }
    let damaged = lost * s.media.duration;
    if damaged > 0. {
        notes.push(format!("About {} of the master could not be read. The picture may freeze and the sound may drop out there, so watch this file before you send it.",
            if damaged < 1. { "a moment".to_owned() } else { format!("{damaged:.0} seconds") }));
    }
    say(0.96, "Checking");
    let check = || -> Result<Value> {
        let made = probe::read(&part)?;
        let late = (made.duration - seconds).abs();
        if late > 0.12 {
            return Err(format!("The finished file is {late:.2} seconds off in length"));
        }
        let want = if t.video == "prores" && sound.is_none() { tracks.len() } else { tracks.len().min(1) };
        let codec = match t.audio { "pcm" => "pcm_s24le", c => c };
        if made.sound.len() != want || made.sound.iter().any(|a| a.codec != codec || a.rate != 48000) {
            return Err("The finished file has the wrong sound tracks".into());
        }
        let fast = matches!(r.kind, "mp4" | "mov" | "m4a").then(|| probe::faststart(&part).unwrap_or(false));
        if fast == Some(false) {
            return Err("The finished file would not start playing until fully loaded".into());
        }
        if r.look.is_none() {
            plays(&part, seconds, s.threads)?;
        }
        let p = made.picture;
        Ok(json!({
            "duration": round(made.duration), "video_codec": p.as_ref().map(|p| &p.codec), "width": p.as_ref().map(|p| p.width),
            "height": p.as_ref().map(|p| p.height), "fps": p.as_ref().map(|p| p.rate.to_string()), "frames": r.look.as_ref().map(|l| l.frames),
            "pixel_format": p.as_ref().map(|p| &p.pixels), "color_matrix": p.as_ref().map(|p| &p.matrix),
            "color_primaries": p.as_ref().map(|p| &p.primaries), "color_transfer": p.as_ref().map(|p| &p.transfer), "color_range": p.as_ref().map(|p| &p.range),
            "audio_codec": made.sound.first().map(|a| &a.codec), "audio_tracks": made.sound.len(),
            "audio_channels": made.sound.first().map(|a| a.channels), "language": made.sound.first().and_then(|a| a.language.clone()), "faststart": fast,
        }))
    };
    let facts = check().map_err(clean)?;
    let bytes = fs::metadata(&part).map_err(|e| e.to_string())?.len();
    let hash = disk::hash_file(&part).map_err(|e| format!("Cannot read the finished file: {e}"))?;
    disk::rename_new(&part, &file).map_err(|_| clean("A file with this name appeared while exporting. It was not replaced.".into()))?;
    let took = clock.elapsed().as_secs_f64();
    Ok(json!({
        "target": t.name, "preset": t.preset, "file": file.file_name().unwrap().to_string_lossy(), "bytes": bytes, "sha256": hash, "language": t.language,
        "encoder": used, "hardware": hardware, "hardware_tests": tests, "loudness": sound.map(|s| &s.report),
        "loudness_on_target": sound.map(|s| s.on_target), "checked": facts, "damaged_seconds": round(damaged), "notes": notes,
        "seconds": round(took), "times_real_time": round(seconds / took.max(0.001)),
    }))
}

pub fn options(folder: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["threads"])?;
    let (threads, mut bench) = (threads(config)?, Bench::default());
    let tests: Vec<Value> = ["h264", "hevc"].into_iter().map(|codec| {
        let job = Job { codec, width: 1920, height: 1080, rate: Ratio(30, 1), quality: 18., color: ["bt709"; 3].map(String::from) };
        let choice = bench.choose(&job, "auto", folder, threads);
        json!({"video_codec": codec, "will_use": choice.order[0], "hardware_tests": choice.report})
    }).collect();
    Ok(json!({"preset": "deliver-options", "targets": presets::describe(), "encoders": tests, "encoder_choices": encoder::CHOICES, "file_name": TEMPLATE}))
}

pub fn run(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["file", "destination", "title", "targets", "file_name", "version", "encoder", "threads"])?;
    let source = media_file(&config["file"])?;
    let destination = crate::local_path(&config["destination"])?;
    let destination = std::path::absolute(&destination).map_err(|e| e.to_string())?;
    let threads = threads(config)?;
    let wanted = text(config, "encoder")?.unwrap_or("auto");
    if !encoder::CHOICES.contains(&wanted) {
        return Err(format!("encoder must be {}", encoder::CHOICES.join(", ")));
    }
    let template = Template::new(text(config, "file_name")?.unwrap_or(TEMPLATE))?;
    let targets = list(config, "targets")?.iter().map(presets::target).collect::<Result<Vec<_>>>()?;
    if targets.is_empty() || targets.len() > 50 {
        return Err("Choose from 1 to 50 targets".into());
    }
    let own = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let title = text(config, "title")?.filter(|t| !t.trim().is_empty()).unwrap_or(&own).trim().to_owned();
    let mut media = probe::read(&source)?;
    let length = media.confirm(&source)?;
    let before = disk::stamp(&source).map_err(|e| e.to_string())?;

    // Everything that can be refused is refused before anything is made.
    let clean = names::safe(&title);
    let clean = if clean.is_empty() { "Untitled".to_owned() } else { clean };
    let room = LONGEST.checked_sub(destination.as_os_str().len() + 80).filter(|r| *r >= 10)
        .ok_or("The destination folder path is too long. Choose a shorter one.")?;
    let clean = names::shorten(&clean, room.min(100));
    let mut ready: Vec<Ready> = Vec::new();
    for target in targets {
        if let Some(n) = target.track.filter(|n| *n >= media.sound.len()) {
            return Err(format!("{}: the master has no audio track {n}. Tracks count from 0.", target.name));
        }
        let look = match (&media.picture, target.video) {
            (_, "") if media.sound.is_empty() => return Err(format!("{}: the master has no sound", target.name)),
            (_, "") => None,
            (None, _) => return Err(format!("{}: the master has no picture. Use the podcast target for sound.", target.name)),
            (Some(p), _) => Some(look(&media, p, &target)?),
        };
        let size = look.as_ref().map_or(String::new(), |l| format!("{}x{}", l.size.0, l.size.1));
        let name = names::safe(&target.name);
        let part = names::shorten(&name, 30);
        let mut around = template.around(clean, part, target.language.as_deref().unwrap_or(""), &size);
        let kind = presets::extension(target.video, target.audio);
        // Two targets may ask for the same name. Letter case does not tell files apart on Windows.
        let base = around.1.clone();
        let mut n = 2;
        while ready.iter().any(|r| names::numbered(&r.around, 0).to_lowercase() == names::numbered(&around, 0).to_lowercase()) {
            around.1 = format!("{base}-{n}");
            n += 1;
        }
        if destination.join(format!("{}.logiccut-part.{kind}", names::numbered(&around, 9999))).as_os_str().len() > 259 {
            return Err("The file names would be too long for Windows. Use a shorter title or folder.".into());
        }
        ready.push(Ready { target, look, around, kind });
    }
    fs::create_dir_all(&destination).map_err(|e| format!("Cannot create the destination: {e}"))?;
    // The delivery list is created first and holds the version, so two exports can never share one.
    let index = template.around(clean, "delivery", "", "");
    let all: Vec<_> = ready.iter().map(|r| r.around.clone()).chain([index.clone()]).collect();
    let fail = |e: std::io::Error| format!("Cannot write to the destination: {e}");
    let fixed = match config.get("version") {
        None | Some(Value::Null) => None,
        Some(_) => Some(crate::number(config, "version", 1., 1., names::LAST as f64)? as u32),
    };
    let started = json!({"format": LIST, "status": "started", "title": title}).to_string();
    let (version, listing) = loop {
        let latest = names::latest(&destination, &all).map_err(fail)?;
        let v = fixed.unwrap_or(latest + 1);
        if v > names::LAST {
            return Err("This title has used up its version numbers. Choose another title or folder.".into());
        }
        if let Some(v) = fixed {
            let taken = |n: &(String, String)| {
                let name = names::numbered(n, v).to_lowercase();
                fs::read_dir(&destination).is_ok_and(|d| d.flatten().any(|e| {
                    e.file_name().to_string_lossy().to_lowercase().strip_prefix(name.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('.'))
                }))
            };
            if all.iter().any(taken) {
                return Err(format!("Version {v} already exists. Nothing was replaced. Leave the version out to use the next free one."));
            }
        }
        let file = destination.join(format!("{}.json", names::numbered(&index, v)));
        match disk::write_new(&file, started.as_bytes()) {
            Ok(()) => break (v, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && fixed.is_none() => continue,
            Err(e) => return Err(fail(e)),
        }
    };

    let shared = Shared { source: &source, media: &media, folder: output, destination: &destination, title: &title, wanted, threads };
    let (mut files, mut failed) = (Vec::new(), Vec::new());
    let (mut sounds, mut bench, mut progress) = (Vec::new(), Bench::default(), Progress::new(output));
    let count = ready.len() as f64;
    for (i, r) in ready.iter().enumerate() {
        let name = names::numbered(&r.around, version);
        let label = r.target.name.clone();
        match build(&shared, r, &name, &mut sounds, &mut bench, &mut |at, phase| progress.say((i as f64 + at.min(0.99)) / count, &format!("{label}: {phase}"))) {
            Ok(mut v) => {
                if let Some(note) = &length {
                    v["notes"].as_array_mut().unwrap().push(json!(note));
                }
                files.push(v)
            }
            Err(e) => failed.push(json!({"target": label, "file": format!("{name}.{}", r.kind), "error": e})),
        }
    }
    for (_, s) in &sounds {
        let _ = fs::remove_file(&s.file);
    }
    progress.say(1., "Done");
    let same = disk::stamp(&source).is_ok_and(|s| s == before);
    let hash = disk::hash_file(&source).map_err(|e| format!("Cannot read the master: {e}"))?;
    if !same {
        failed.push(json!({"target": null, "error": "The master changed during the export. Export again."}));
    }
    let complete = failed.is_empty() && files.iter().all(|f| f["damaged_seconds"].as_f64().unwrap_or(0.) < DAMAGE);
    // Shared with the files, so it names the master without its folder.
    let record = json!({
        "format": LIST,
        "status": if complete { "complete" } else { "incomplete" }, "title": title, "version": version,
        "master": {"file": source.file_name().unwrap().to_string_lossy(), "bytes": before.bytes, "sha256": hash, "duration": round(media.duration)},
        "files": files, "failed": failed,
    });
    let pretty = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    fs::write(&listing, pretty).map_err(fail)?;
    for f in &mut files {
        f["path"] = json!(PathBuf::from(&destination).join(f["file"].as_str().unwrap()));
    }
    Ok(json!({"preset": "deliver", "complete": complete, "version": version, "destination": destination, "manifest": listing,
        "master": record["master"], "files": files, "failed": failed, "original_preserved": same, "review_required": true}))
}
