//! One isolated Blender worker and one encoder run serially for each take.
use super::{
    checkpoint, command, direct, path, plain_file, read, run_child, safe_dir, save, Submission,
    Task, SOURCE, STORAGE, WORKER,
};
use crate::StudioResult as Result;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Instant;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

pub(super) fn ffmpeg(root: &Path) -> Option<PathBuf> {
    tool(root, "ffmpeg")
}
pub(super) fn tool(root: &Path, program: &str) -> Option<PathBuf> {
    let name = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    let bundled = [root.join("bin"), root.join("tools"), root.to_path_buf()];
    let env = std::env::var_os("PATH").unwrap_or_default();
    bundled
        .into_iter()
        .chain(std::env::split_paths(&env))
        .filter(|d| d.is_absolute())
        .map(|base| base.join(&name))
        .find(|file| file.is_file())
}
pub(super) fn output_name(v: &Value) -> &'static str {
    if v["transparent"] == true {
        "take.mov"
    } else {
        "take.mp4"
    }
}
pub(super) fn media(task: &Task) -> Result<Command> {
    let mut cmd = command(
        task.ffmpeg
            .as_ref()
            .ok_or("Install FFmpeg for background rendering.")?,
    );
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-n",
        "-threads",
        "2",
        "-filter_threads",
        "1",
        "-protocol_whitelist",
        "file,pipe",
    ]);
    Ok(cmd)
}

fn dialogue(task: &Task, input: &Path, seconds: u64, name: &str) -> Result<()> {
    let mut cmd = media(task)?;
    cmd.args(["-t", &seconds.to_string(), "-i"])
        .arg(input)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
            "-t",
            &seconds.to_string(),
        ])
        .arg(task.dir.join(name));
    run_child(task, &mut cmd, 120, "Choose a clip with audible dialogue.")?;
    let file = plain_file(&task.dir, name)?;
    if fs::metadata(file).map_or(true, |m| m.len() < 112) {
        return Err("That clip has no dialogue samples.".into());
    }
    Ok(())
}
/// Write an editable, session-length isolated track plus its unmodified
/// source excerpt. Revisions always use the dry copy to avoid cumulative
/// delays, trims or gain changes.
fn performer(task: &Task, stem: &super::stems::Stem, seconds: u64, fps: u64) -> Result<()> {
    let mut cmd = media(task)?;
    let span = seconds.to_string();
    let length = seconds * 48_000;
    let shift = stem.offset * 48_000 / fps as i64;
    let skip = (-shift).max(0);
    let delay = shift.max(0);
    let filter=format!("aresample=48000,atrim=start_sample={skip},asetpts=PTS-STARTPTS,adelay={delay}S:all=1,volume={:.4}dB,apad=whole_len={length},atrim=end_sample={length}",stem.gain);
    let pcm = [
        "-map",
        "0:a:0",
        "-vn",
        "-ac",
        "1",
        "-ar",
        "48000",
        "-c:a",
        "pcm_s16le",
        "-map_metadata",
        "-1",
        "-t",
        &span,
    ];
    cmd.args(["-t", &span, "-i"])
        .arg(&stem.path)
        .args(pcm)
        .arg(task.dir.join(stem.dry()))
        .args(["-af", &filter])
        .args(pcm)
        .arg(task.dir.join(stem.file()));
    run_child(
        task,
        &mut cmd,
        120,
        "Check the selected actor's dialogue and timing.",
    )?;
    let clean = plain_file(&task.dir, &stem.dry())?;
    let aligned = plain_file(&task.dir, &stem.file())?;
    if fs::metadata(clean).map_or(true, |m| m.len() <= 112 + skip as u64 * 2)
        || fs::metadata(aligned).map_or(true, |m| m.len() < length * 2 + 44)
    {
        return Err("Choose a longer dialogue clip or reduce its trim.".into());
    }
    Ok(())
}
fn encode(task: &Task, v: &Value, tracks: &[String], timings: &mut Value) -> Result<()> {
    let voice = !tracks.is_empty();
    let start = Instant::now();
    let fps = v["fps"].as_u64().unwrap();
    let mut cmd = media(task)?;
    cmd.args(["-framerate", &fps.to_string(), "-start_number", "1", "-i"])
        .arg("frames/take-%05d.png");
    if voice {
        for track in tracks {
            cmd.arg("-i").arg(track);
        }
        if tracks.len() == 1 {
            cmd.args(["-map", "0:v:0", "-map", "1:a:0"]);
        } else {
            let sources: String = (1..=tracks.len()).map(|i| format!("[{i}:a:0]")).collect();
            let filter = format!(
                "{sources}amix=inputs={}:duration=longest:dropout_transition=0:normalize=1[mix]",
                tracks.len()
            );
            cmd.args([
                "-filter_complex_threads",
                "1",
                "-filter_complex",
                &filter,
                "-map",
                "0:v:0",
                "-map",
                "[mix]",
            ]);
        }
    } else {
        cmd.args(["-an"]);
    }
    cmd.args([
        "-vf",
        "scale=out_color_matrix=bt709:out_range=tv:flags=lanczos+accurate_rnd",
        "-threads",
        "3",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
    ]);
    if v["transparent"] == true {
        cmd.args([
            "-c:v",
            "prores_ks",
            "-profile:v",
            "4",
            "-alpha_bits",
            "16",
            "-pix_fmt",
            "yuva444p10le",
            "-vendor",
            "apl0",
        ]);
        if voice {
            cmd.args(["-c:a", "pcm_s16le", "-ar", "48000"]);
        }
    } else {
        cmd.args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "16",
            "-preset",
            "veryfast",
            "-movflags",
            "+faststart",
        ]);
        if voice {
            cmd.args(["-c:a", "aac", "-b:a", "128k", "-ar", "48000"]);
        }
    }
    cmd.arg(output_name(v));
    run_child(
        task,
        &mut cmd,
        600,
        "FFmpeg could not encode the shot. Check space and format support.",
    )?;
    let file = plain_file(&task.dir, output_name(v))?;
    if fs::metadata(&file).map_or(true, |m| m.len() < 256) {
        return Err("The animation file was empty.".into());
    }
    timings["encode"] = json!(start.elapsed().as_millis());
    let check_start = Instant::now();
    let mut check = media(task)?;
    check
        .arg("-i")
        .arg(file)
        .args(["-map", "0:v:0", "-an", "-threads", "1", "-f", "null", "-"]);
    run_child(
        task,
        &mut check,
        360,
        "The completed video could not be decoded. Your scene has not changed.",
    )?;
    timings["decode"] = json!(check_start.elapsed().as_millis());
    let poster_start = Instant::now();
    let mut image = media(task)?;
    let middle = (fps * v["seconds"].as_u64().unwrap() / 2).max(1);
    image
        .arg("-i")
        .arg(format!("frames/take-{middle:05}.png"))
        .args([
            "-vf",
            "scale=min(854\\,iw):-2",
            "-frames:v",
            "1",
            "-threads",
            "1",
            "poster.png",
        ]);
    run_child(
        task,
        &mut image,
        60,
        "Could not finish the animation preview.",
    )?;
    timings["poster"] = json!(poster_start.elapsed().as_millis());
    Ok(())
}
pub(super) fn poster(library: &Path, k: Uuid) -> Result<Value> {
    let dir = path(library, k)?;
    let p = plain_file(&dir, "poster.png")?;
    if fs::metadata(&p).map_err(|_| SOURCE)?.len() > 2 * 1024 * 1024 {
        return Err(SOURCE.into());
    }
    let data = fs::read(p).map_err(|_| SOURCE)?;
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(SOURCE.into());
    }
    Ok(json!(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(data)
    )))
}
fn storage_estimate(v: &Value, frames: u64) -> u64 {
    let width = v["width"].as_u64().unwrap();
    let bpp = if v["exr"] == true { 75 } else { 10 };
    1_000_000_000 + width * (width * 9 / 16) * frames * bpp
}
#[cfg(windows)]
fn capacity(dir: &Path, bytes: u64) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            path: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let path = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut available = 0u64;
    // SAFETY: The terminated path and output live across the synchronous call.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } != 0
        && available < bytes
    {
        return Err(format!(
            "Leave about {:.1} GB free or choose a smaller render.",
            bytes as f64 / 1e9
        ));
    }
    Ok(())
}
#[cfg(not(windows))]
fn capacity(_: &Path, _: u64) -> Result<()> {
    Ok(())
}

pub(super) fn blender(task: &Task, quality: &str, artist: bool) -> Result<()> {
    let mut cmd = command(task.blender.as_ref().ok_or(super::OFFLINE)?);
    let user = safe_dir(&task.dir, "sandbox")?;
    cmd.env("BLENDER_USER_RESOURCES", &user)
        .env("BLENDER_USER_CONFIG", user.join("config"))
        .env("BLENDER_USER_SCRIPTS", user.join("scripts"))
        .env("BLENDER_USER_EXTENSIONS", user.join("extensions"))
        .env("TMP", &user)
        .env("TEMP", &user)
        .env("TMPDIR", &user);
    cmd.args([
        "--background",
        "--factory-startup",
        "--disable-autoexec",
        "--offline-mode",
        "-noaudio",
        "--threads",
        "3",
        "--python-exit-code",
        "8",
        "--python",
    ])
    .arg(task.dir.join("worker.py"))
    .arg("--")
    .arg(if quality == "fixture" {
        task.dir.join("source")
    } else {
        task.dir.clone()
    });
    let error = if quality == "exchange" {
        "Blender could not export this GLB. Save a Blender scene or check its built-in glTF exporter."
    } else if matches!(quality, "probe" | "fixture") {
        "Could not read the character. Open a local, trusted Blender file."
    } else if artist {
        "Could not render this Blender project. Check its camera and packed assets in Blender."
    } else if matches!(quality, "cpu" | "film") {
        "Blender could not finish the CPU render. Check available space or try a shorter take."
    } else {
        "Blender stopped rendering. Check Blender 5, or switch to CPU in Render."
    };
    run_child(
        task,
        &mut cmd,
        if quality == "exchange" {
            300
        } else if matches!(quality, "probe" | "fixture") {
            90
        } else if matches!(quality, "film" | "cpu") {
            7200
        } else {
            2700
        },
        error,
    )
    .map_err(|msg| {
        if artist {
            super::rig::issue(&task.dir).unwrap_or(msg)
        } else {
            msg
        }
    })
}
fn png_valid(file: &Path, width: u64) -> bool {
    let mut prefix = [0u8; 24];
    let mut suffix = [0u8; 12];
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = File::open(file) else {
        return false;
    };
    if f.metadata()
        .map_or(true, |m| m.len() > width * width * 4 || m.len() < 64)
    {
        return false;
    }
    f.read_exact(&mut prefix).is_ok()
        && prefix.starts_with(b"\x89PNG\r\n\x1a\n")
        && u32::from_be_bytes(prefix[16..20].try_into().unwrap()) as u64 == width
        && u32::from_be_bytes(prefix[20..24].try_into().unwrap()) as u64 == width * 9 / 16
        && f.seek(SeekFrom::End(-12)).is_ok()
        && f.read_exact(&mut suffix).is_ok()
        && suffix == *b"\0\0\0\0IEND\xaeB\x60\x82"
}

pub(super) fn motion_inputs(task: &Task, v: &Value) -> Result<()> {
    if v["sequence"].as_array().is_some_and(|c| !c.is_empty()) {
        let frames = super::motion::table(v);
        let data = serde_json::to_vec(&frames).map_err(|_| STORAGE)?;
        File::create_new(task.dir.join("poses.json"))
            .and_then(|mut f| f.write_all(&data))
            .map_err(|_| STORAGE)?;
    }

    if v["actors"].as_array().is_some_and(|a| !a.is_empty()) {
        let cast = super::motion::actor_tables(v);
        let data = serde_json::to_vec(&cast).map_err(|_| STORAGE)?;
        File::create_new(task.dir.join("cast.json"))
            .and_then(|mut f| f.write_all(&data))
            .map_err(|_| STORAGE)?;
    }
    Ok(())
}

pub(super) fn run(task: &Task, input: &Submission) -> Result<Value> {
    let start = Instant::now();
    let v = &input.recipe;
    let fps = v["fps"].as_u64().unwrap();
    let seconds = v["seconds"].as_u64().unwrap();
    let count = fps * seconds;
    capacity(&task.dir, storage_estimate(v, count))?;
    let frame_dir = safe_dir(&task.dir, "frames")?;
    let models = if input.artist.is_none() {
        super::geometry::stage(task, v)?
    } else {
        Value::Null
    };
    let mut soundtrack = Vec::new();
    if let Some(voice) = &input.voice {
        dialogue(task, voice, seconds, "dialogue.wav")?;
        if input.audible {
            soundtrack.push(String::from("dialogue.wav"));
        }
    }
    for t in &input.stems {
        checkpoint(task)?;
        performer(task, t, seconds, fps)?;
        if t.audible {
            soundtrack.push(t.file());
        }
    }
    if let Some(project) = &input.artist {
        super::artist::copy_project(project, &task.dir.join("artist.blend"))?;
        super::artist::check_fixture_scope(&task.dir.join("artist.blend"))?;
    }
    let version = format!(
        "{:x}",
        Sha256::new()
            .chain_update(WORKER.as_bytes())
            .chain_update(include_str!("motion.rs").as_bytes())
            .finalize()
    );
    motion_inputs(task, v)?;
    let mut req = json!({
        "recipe":v,"worker":version,"artist":input.artist.is_some(),"retarget":input.retarget,
        "audible":input.audible,"threads":3,"cache":super::cache::eligible(input),"prior":super::cache::parent(input)
    });
    req["stems"] = super::stems::summary(&input.stems);
    save(&task.dir, "request.json", &req)?;
    let mut script = File::create_new(task.dir.join("worker.py")).map_err(|_| STORAGE)?;
    if input.artist.is_some() {
        writeln!(script, "{}", super::rig::SOURCE).map_err(|_| STORAGE)?;
    }
    script.write_all(WORKER.as_bytes()).map_err(|_| STORAGE)?;
    drop(script);
    let quality = v["quality"].as_str().unwrap();
    let mut fallback = false;
    let mut timings = json!({"prepare":start.elapsed().as_millis()});
    let worker = Instant::now();
    if let Err(reason) = blender(task, quality, input.artist.is_some()) {
        checkpoint(task)?;
        if input.artist.is_some()
            || !matches!(quality, "preview" | "high")
            || input.resume
            || task.dir.join("frames/take-00001.png").exists()
        {
            return Err(reason);
        }
        // GPU initialization failed before the first frame. Try a bounded
        // software render. Never mix CPU and GPU frames in the same take.
        if count > 120 || v["width"].as_u64().unwrap() > 1280 {
            return Err(reason);
        }
        fallback = true;
        req["recipe"]["quality"] = json!("cpu");
        save(&task.dir, "request.json", &req)?;
        save(
            &task.dir,
            "progress.json",
            &json!({"stage":"Switching to CPU","frame":0,"frames":count}),
        )?;
        blender(task, "cpu", false)?;
    }
    checkpoint(task)?;
    timings["blender"] = json!(worker.elapsed().as_millis());
    let validate = Instant::now();
    let mut info = read(&task.dir, "scene.json")?;
    if !info.is_object() || info["frames"] != count {
        return Err("Blender did not finish this shot.".into());
    }
    if input.retarget.is_some()
        && (!info["retarget"].is_object() || plain_file(&task.dir, "shot.blend").is_err())
    {
        return Err("Blender could not apply this performance. Check the named joints.".into());
    }
    let width = v["width"].as_u64().unwrap();
    let passes = task.dir.join("passes");
    for f in 1..=count {
        checkpoint(task)?;
        let png = plain_file(&frame_dir, &format!("take-{f:05}.png"))?;
        if !png_valid(&png, width) {
            return Err(format!(
                "Frame {f} was incomplete. Resume to render it again."
            ));
        }
        if v["exr"] == true {
            if !direct(&task.dir, &passes, true) {
                return Err(SOURCE.into());
            }
            let exr = plain_file(&passes, &format!("take-{f:05}.exr"))?;
            let mut magic = [0; 4];
            if File::open(exr)
                .and_then(|mut f| f.read_exact(&mut magic))
                .is_err()
                || magic != [118, 47, 49, 1]
            {
                return Err(format!("The EXR passes for frame {f} are incomplete."));
            }
        }
    }
    save(
        &task.dir,
        "progress.json",
        &json!({"stage":"Encoding","frame":count,"frames":count}),
    )?;
    timings["validate"] = json!(validate.elapsed().as_millis());
    encode(task, v, &soundtrack, &mut timings)?;
    let cache = Instant::now();
    info["fallback"] = json!(fallback);
    if info["cacheable"] == true {
        save(
            &task.dir,
            "progress.json",
            &json!({"stage":"Caching","frame":count,"frames":count}),
        )?;
        info["cacheBytes"] = json!(super::cache::seal(task, count).unwrap_or(0));
        checkpoint(task)?;
    }
    timings["cache"] = json!(cache.elapsed().as_millis());
    let cleanup = Instant::now();
    info["dialogue"] = json!(input.voice.is_some() || !input.stems.is_empty());
    info["actorGuides"] = json!(input.stems.len());
    let exchange = input.artist.is_none()
        && info["portable"] == true
        && super::exchange::seal(task, v, &models, &req["stems"]).is_ok();
    info["exchange"] = json!(exchange);
    info["glb"] = json!(exchange && info["glb"] == true);
    info["audibleTracks"] = json!(soundtrack.len());
    // Retain the full source, optional EXRs and movie. Discard only the
    // redundant PNG cache rendered by this worker, after a complete decode.
    let _ = super::cache::discard_frames(task, count);
    checkpoint(task)?;
    timings["cleanup"] = json!(cleanup.elapsed().as_millis());
    timings["total"] = json!(start.elapsed().as_millis());
    info["timingsMs"] = timings;
    Ok(info)
}
