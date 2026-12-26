//! Review video from the editor's canvas. Only bounded Annex B access units
//! enter this API. No paths, upload destination, FFmpeg options or artist
//! sources come from the caller. This mode never invokes Blender.
use super::{
    checkpoint, command, id, plain_file, read, recipe, render, rig, run_child, save, Submission,
    Task, ACTIVE, STORAGE,
};
use crate::StudioResult as Result;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const CHUNK: usize = 4 * 1024 * 1024;
const BATCH: usize = 6;
const TOTAL: usize = 128 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(120);
const LIMIT: &str = "Choose a shorter performance or a lower bitrate.";
const SHAPE: &str = "Send up to six complete H.264 frames in sequence.";
const MISSING: &str = "This preview expired or already finished. Start a new preview.";
const INVALID: &str = "The movie could not be verified. Try a smaller preview or a full render.";
const MEDIA: &str = "Install FFmpeg and FFprobe to save a playback preview.";
const PART: &str = "preview.part.mp4";
const RAW: &str = "frames.part.h264";
const PROBE: &str = "verify.part.json";
const COVER: &str = "poster.part.png";

static SESSION: Mutex<Option<Capture>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();
pub(super) fn capturing() -> bool {
    SESSION.lock().is_ok_and(|s| s.is_some())
}
fn fields(args: &Value, allow: &str) -> Result<()> {
    if !args.as_object().is_some_and(|m| {
        m.keys()
            .all(|k| allow.split_whitespace().any(|name| name == k))
    }) {
        return Err(SHAPE.into());
    }
    Ok(())
}

pub(super) struct Capture {
    pub(super) id: Uuid,
    pub(super) source_alpha: bool,
    data: Value,
    probe: PathBuf,
    count: usize,
    // Keep the upload in memory while the WebView is encoding. No partial
    // file exists for an interrupted, canceled or expired browser session.
    packets: Vec<Vec<u8>>,
    bytes: usize,
    updated: Instant,
    start: Instant,
}
impl Capture {
    fn new(mut recipe: Value, probe: PathBuf) -> Self {
        let count =
            (recipe["fps"].as_u64().unwrap() * recipe["seconds"].as_u64().unwrap()) as usize;
        let source_alpha = recipe["transparent"] == true;
        recipe["transparent"] = json!(false);
        let start = Instant::now();
        Self {
            id: Uuid::new_v4(),
            source_alpha,
            data: recipe,
            probe,
            count,
            packets: Vec::with_capacity(count),
            bytes: 0,
            updated: start,
            start,
        }
    }
    fn append_many(&mut self, index: u64, data: &[Value]) -> Result<Value> {
        if index != self.packets.len() as u64
            || !(1..=BATCH).contains(&data.len())
            || self.count - self.packets.len() < data.len()
        {
            return Err(SHAPE.into());
        }
        // Validate the whole batch before committing any packets, then
        // advance the session atomically from its previous frame.
        let mut size = 0;
        let mut pending = Vec::with_capacity(data.len());
        for (offset, value) in data.iter().enumerate() {
            let b64 = value.as_str().ok_or(SHAPE)?;
            if b64.len() > (CHUNK - size).div_ceil(3) * 4 {
                return Err(LIMIT.into());
            }
            let packet_bytes = STANDARD.decode(b64).map_err(|_| SHAPE)?;
            size += packet_bytes.len();
            if size > CHUNK || self.bytes + size > TOTAL {
                return Err(LIMIT.into());
            }
            if !packet(&packet_bytes, index == 0 && offset == 0) {
                return Err(SHAPE.into());
            }
            pending.push(packet_bytes);
        }
        self.packets.extend(pending);
        self.bytes += size;
        self.updated = Instant::now();
        Ok(json!({"frames":self.packets.len(),"bytes":self.bytes}))
    }
}
/// Validate the elementary stream envelope. Decode/count verification below
/// catches extra or missing pictures, wrong dimensions and malformed frames.
fn packet(data: &[u8], first: bool) -> bool {
    if !data.starts_with(&[0, 0, 1]) && !data.starts_with(&[0, 0, 0, 1]) {
        return false;
    }
    let (mut picture, mut key, mut sps, mut pps) = (false, false, false, false);
    let mut zeros = 0;
    let mut header = false;
    for &b in data {
        if header {
            if b & 128 != 0 {
                return false;
            }
            match b & 31 {
                1 => picture = true,
                5 => {
                    key = true;
                    picture = true;
                }
                7 => sps = true,
                8 => pps = true,
                6 | 9 | 12 => (),
                _ => return false,
            }
            header = false;
        }
        if b == 1 && zeros >= 2 {
            header = true
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    !header && picture && (!first || (key && sps && pps))
}
fn retire(id: Uuid) {
    let Ok(mut session) = SESSION.lock() else {
        return;
    };
    loop {
        let Some(current) = session.as_ref().filter(|s| s.id == id) else {
            return;
        };
        let Some(remaining) = IDLE.checked_sub(current.updated.elapsed()) else {
            *session = None;
            return;
        };
        let Ok((next, _)) = WAKE.wait_timeout(session, remaining) else {
            return;
        };
        session = next;
    }
}
pub(super) fn available(root: &Path) -> bool {
    render::ffmpeg(root).is_some() && render::tool(root, "ffprobe").is_some()
}
pub(super) fn begin(root: &Path, args: &Value) -> Result<Value> {
    fields(args, "recipe")?;
    let recipe = recipe::validate(args["recipe"].clone())?;
    let bin = render::tool(root, "ffprobe")
        .filter(|_| render::ffmpeg(root).is_some())
        .ok_or(MEDIA)?;
    let active = ACTIVE.lock().map_err(|_| STORAGE)?;
    let mut session = SESSION.lock().map_err(|_| STORAGE)?;
    if active.is_some() || session.is_some() || rig::scanning() {
        return Err("Finish or cancel the current animation first.".into());
    }
    let cap = Capture::new(recipe, bin);
    let id = cap.id;
    let width = cap.data["width"].as_u64().unwrap();
    let response = json!({"id":id,"frames":cap.count,"fps":cap.data["fps"],"width":width,"height":width*9/16,"maxChunkBytes":CHUNK,"maxBytes":TOTAL,"maxBatchFrames":BATCH,"maxBatchBytes":CHUNK});
    thread::Builder::new()
        .name("studio-review-expiry".into())
        .spawn(move || retire(id))
        .map_err(|_| STORAGE)?;
    *session = Some(cap);
    Ok(response)
}
pub(super) fn frame(args: &Value) -> Result<Value> {
    receive(args, false)
}
pub(super) fn frames(args: &Value) -> Result<Value> {
    receive(args, true)
}
fn receive(args: &Value, many: bool) -> Result<Value> {
    let k = id(&args["id"])?;
    let mut session = SESSION.lock().map_err(|_| STORAGE)?;
    let capture = session.as_mut().filter(|s| s.id == k).ok_or(MISSING)?;
    let result = (|| {
        fields(args, "id index data")?;
        let packets = if many {
            args["data"].as_array().ok_or(SHAPE)?.as_slice()
        } else {
            std::slice::from_ref(&args["data"])
        };
        capture.append_many(args["index"].as_u64().ok_or(SHAPE)?, packets)
    })();
    if result.is_err() {
        *session = None;
        WAKE.notify_all();
    }
    result
}
pub(super) fn abort(k: Uuid) -> bool {
    let Ok(mut session) = SESSION.lock() else {
        return false;
    };
    if session.as_ref().is_some_and(|s| s.id == k) {
        *session = None;
        WAKE.notify_all();
        return true;
    }
    false
}
pub(super) fn finish(args: &Value) -> Result<Submission> {
    let k = id(&args["id"])?;
    let mut session = SESSION.lock().map_err(|_| STORAGE)?;
    if session.as_ref().is_none_or(|s| s.id != k) {
        return Err(MISSING.into());
    }
    let capture = session.take().ok_or(MISSING)?;
    WAKE.notify_all();
    fields(args, "id")?;
    if capture.packets.len() != capture.count {
        return Err("The preview was interrupted before every frame arrived.".into());
    }
    Ok(Submission {
        recipe: capture.data.clone(),
        preview: Some(capture),
        parent: None,
        artist: None,
        retarget: None,
        voice: None,
        stems: Vec::new(),
        audible: false,
        resume: false,
        download: false,
    })
}

struct Parts<'a>(&'a Path);
impl Drop for Parts<'_> {
    fn drop(&mut self) {
        for n in [PART, RAW, PROBE, COVER] {
            if let Ok(f) = plain_file(self.0, n) {
                let _ = fs::remove_file(f);
            }
        }
    }
}
fn verify(s: &Value, cap: &Capture) -> Result<()> {
    let n = |key: &str| s[key].as_str().and_then(|v| v.parse::<usize>().ok());
    let fps = cap.data["fps"].as_u64().unwrap();
    let width = cap.data["width"].as_u64().unwrap();
    let rate = s["avg_frame_rate"]
        .as_str()
        .and_then(|v| v.split_once('/'))
        .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)));
    if s["codec_name"] != "h264"
        || s["codec_type"] != "video"
        || !matches!(s["pix_fmt"].as_str(), Some("yuv420p" | "yuvj420p"))
        || s["width"] != width
        || s["height"] != width * 9 / 16
        || n("nb_read_frames") != Some(cap.count)
        || n("nb_frames") != Some(cap.count)
        || !rate.is_some_and(|(n, d)| d > 0 && d.checked_mul(fps) == Some(n))
    {
        return Err(INVALID.into());
    }
    Ok(())
}
pub(super) fn mux(task: &Task, cap: &Capture) -> Result<Value> {
    let began = Instant::now();
    let _staging = Parts(&task.dir);
    let mut raw = File::create_new(task.dir.join(RAW)).map_err(|_| STORAGE)?;
    for bytes in &cap.packets {
        checkpoint(task)?;
        raw.write_all(bytes).map_err(|_| STORAGE)?;
    }
    raw.flush().map_err(|_| STORAGE)?;
    drop(raw);
    let fps = cap.data["fps"].as_u64().unwrap();
    let width = cap.data["width"].as_u64().unwrap();
    let mut cmd = render::media(task)?;
    // Annex B has no presentation timestamps. The raw H.264 demuxer uses a
    // 1/1,200,000 timebase. Every supported integer frame rate divides this
    // exactly. Rebuild PTS and DTS once, without transcoding the pictures.
    let ticks = 1_200_000 / fps;
    let timing = format!("setts=pts=N*{ticks}:dts=N*{ticks}:duration={ticks}:time_base=1/1200000");
    cmd.args([
        "-fflags",
        "+genpts",
        "-f",
        "h264",
        "-framerate",
        &fps.to_string(),
        "-i",
        RAW,
        "-map",
        "0:v:0",
        "-an",
        "-c:v",
        "copy",
        "-bsf:v",
        &timing,
        "-video_track_timescale",
        &(1_000 * fps).to_string(),
        "-movflags",
        "+faststart",
        PART,
    ]);
    run_child(task, &mut cmd, 75, INVALID)?;
    save(
        &task.dir,
        "progress.json",
        &json!({"stage":"Verifying preview","frame":cap.count,"frames":cap.count}),
    )?;
    let report = File::create_new(task.dir.join(PROBE)).map_err(|_| STORAGE)?;
    let mut probe = command(&cap.probe);
    probe.args(["-v","error","-threads","2","-protocol_whitelist","file,pipe","-err_detect","explode",
                "-max_pixels","8294400","-count_frames","-show_entries",
                "stream=codec_type,codec_name,pix_fmt,width,height,nb_read_frames,nb_frames,avg_frame_rate",
                "-of","json",PART]).stdout(Stdio::from(report));
    run_child(task, &mut probe, 180, INVALID)?;
    drop(probe);
    let check = read(&task.dir, PROBE)?;
    let streams = check["streams"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or(INVALID)?;
    verify(&streams[0], cap)?;
    let mut poster = render::media(task)?;
    let half = (cap.count as f64 / (2. * fps as f64)).to_string();
    poster.args([
        "-ss",
        &half,
        "-i",
        PART,
        "-vf",
        "scale=min(854\\,iw):-2",
        "-frames:v",
        "1",
        "-threads",
        "1",
        COVER,
    ]);
    run_child(task, &mut poster, 60, INVALID)?;
    checkpoint(task)?;
    let image = plain_file(&task.dir, COVER)?;
    let movie = plain_file(&task.dir, PART)?;
    if !image.is_file() || !movie.is_file() {
        return Err(INVALID.into());
    }
    let final_image = task.dir.join("poster.png");
    fs::rename(image, &final_image).map_err(|_| STORAGE)?;
    if fs::rename(movie, task.dir.join("take.mp4")).is_err() {
        let _ = fs::remove_file(final_image);
        return Err(STORAGE.into());
    }
    Ok(
        json!({"source":"standin","engine":"WebCodecs","frames":cap.count,"alpha":false,"fps":fps,
        "bytes":cap.bytes,"dimensions":[width,width*9/16],"cacheable":false,"reused":0,
        "timingsMs":{"capture":began.duration_since(cap.start).as_millis(),"verifyAndMux":began.elapsed().as_millis()}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_unordered_or_malformed_access_units() {
        let recipe = recipe::validate(json!({"seconds":1,"fps":12,"width":640})).unwrap();
        let mut cap = Capture::new(recipe, "ffprobe".into());
        let key = STANDARD.encode([0, 0, 0, 1, 103, 100, 0, 0, 1, 104, 1, 0, 0, 1, 101, 128]);
        let delta = STANDARD.encode([0, 0, 1, 65, 128]);
        assert!(cap.append_many(0, &[json!(delta)]).is_err());
        assert!(cap.append_many(0, &[json!("not base64")]).is_err());
        assert!(cap.append_many(0, &[json!(key)]).is_ok());
        assert!(cap.append_many(0, &[json!(key)]).is_err());
        assert!(cap.append_many(1, &[json!(delta)]).is_ok());
        assert!(!packet(&[0, 0, 1, 65, 128, 0, 0, 1], false));
        assert!(fields(&json!({"id":"x","file":"../media"}), "id").is_err());
    }
    #[test]
    fn receive_frame_batches_atomically_and_enforce_byte_limit() {
        let recipe = recipe::validate(json!({"seconds":1,"fps":12,"width":640})).unwrap();
        let mut cap = Capture::new(recipe, "ffprobe".into());
        let key =
            json!(STANDARD.encode([0, 0, 0, 1, 103, 100, 0, 0, 1, 104, 1, 0, 0, 1, 101, 128]));
        let delta = json!(STANDARD.encode([0, 0, 1, 65, 128]));
        assert!(cap.append_many(0, &[]).is_err());
        assert!(cap.append_many(0, &vec![key.clone(); BATCH + 1]).is_err());
        assert!(cap.append_many(0, std::slice::from_ref(&delta)).is_err());
        assert!(cap.append_many(0, &[key.clone(), Value::Null]).is_err());
        assert_eq!(cap.packets.len(), 0);
        assert_eq!(cap.bytes, 0);
        assert_eq!(
            cap.append_many(0, &[key, delta.clone()]).unwrap(),
            json!({"frames":2,"bytes":21})
        );
        assert!(cap.append_many(0, std::slice::from_ref(&delta)).is_err());
        let mut big = vec![0u8; CHUNK - 3];
        big[..5].copy_from_slice(&[0, 0, 1, 65, 128]);
        assert!(cap
            .append_many(2, &[delta.clone(), json!(STANDARD.encode(big))])
            .is_err());
        assert_eq!(cap.packets.len(), 2);
        assert_eq!(cap.bytes, 21);
        assert_eq!(
            cap.append_many(2, &vec![delta.clone(); 6]).unwrap()["frames"],
            8
        );
        assert!(cap.append_many(8, &vec![delta; 5]).is_err());
    }
    #[test]
    fn require_exact_probe_dimensions_rate_format_and_decoded_frames() {
        let recipe = recipe::validate(json!({"seconds":1,"fps":12,"width":640})).unwrap();
        let cap = Capture::new(recipe, "ffprobe".into());
        let mut data = json!({"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p","width":640,"height":360,
            "nb_read_frames":"12","nb_frames":"12","avg_frame_rate":"12/1"});
        assert!(verify(&data, &cap).is_ok());
        for key in [
            "nb_read_frames",
            "nb_frames",
            "width",
            "height",
            "avg_frame_rate",
            "codec_name",
            "pix_fmt",
        ] {
            let saved = data[key].take();
            assert!(verify(&data, &cap).is_err());
            data[key] = saved;
        }
    }
}
