//! Sends one known picture through the real engine, the way a screen goes, and
//! keeps what comes out at every step, to be compared with the original.
//!
//!     picture_check --verify-ui --verify-compositor PICTURE FOLDER [WIDTHxHEIGHT] [window=ID]
//!
//! It opens no camera, no microphone and no screen, and it streams nothing.
//! "window=" captures one window of the test itself instead of the picture.
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};
use studio_app::{Phase6, StudioState};
type Failure = Box<dyn std::error::Error + Send + Sync>;

fn fetch(url: &str) -> Result<Vec<u8>, Failure> {
    let address = url.strip_prefix("http://").and_then(|s| s.split('/').next()).ok_or("No monitor")?;
    let token = url.split_once("?token=").map_or("", |(_, s)| s.split('&').next().unwrap_or(""));
    let endpoint: std::net::SocketAddr = address.parse()?;
    if !endpoint.ip().is_loopback() {
        return Err("The test monitor must be local.".into());
    }
    let mut socket = TcpStream::connect_timeout(&endpoint, Duration::from_secs(3))?;
    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    write!(socket, "GET /frame.jpg HTTP/1.1\r\nHost: {address}\r\nX-Studio-Token: {token}\r\nConnection: close\r\n\r\n")?;
    let mut all = Vec::new();
    socket.read_to_end(&mut all)?;
    let at = all.windows(4).position(|w| w == b"\r\n\r\n").ok_or("No answer")? + 4;
    let headers = std::str::from_utf8(&all[..at])?;
    let code = headers.lines().next().and_then(|line| line.split_whitespace().nth(1));
    if code != Some("200") {
        return Err(format!("Monitor returned HTTP {}", code.unwrap_or("unknown")).into());
    }
    let expected = headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse::<usize>().ok())?
    });
    let frame = all.split_off(at);
    if expected != Some(frame.len()) || !frame.starts_with(&[0xff,0xd8]) || !frame.ends_with(&[0xff,0xd9]) {
        return Err("Monitor sent an incomplete JPEG.".into());
    }
    Ok(frame)
}
/// The newest picture, asked for until the engine had time to draw it. Says when
/// an answer took long, and asks again when none came: other work on the PC can
/// keep a thread waiting for seconds.
fn settle(url: &str) -> Result<Vec<u8>, Failure> {
    let mut last = Vec::new();
    let mut lost = 0;
    let mut n = 0;
    while n < 14 {
        let (at, load) = (Instant::now(), Load::now());
        let answer = fetch(url);
        if at.elapsed() > Duration::from_millis(400) {
            eprintln!("LC slow answer: {} ms, {} of the processor free, {}", millis(at), load.free(), answer.is_ok());
        }
        match answer {
            Ok(picture) => last = picture,
            Err(error) if lost >= 3 => {
                return Err(format!("Monitor request {} failed after four errors: {error}", n + 1).into());
            }
            Err(error) => {
                lost += 1;
                eprintln!("LC monitor request {} failed: {error}", n + 1);
                sleep(Duration::from_millis(100));
                continue;
            }
        }
        n += 1;
        sleep(Duration::from_millis(100));
    }
    Ok(last)
}
/// Looks at the running picture as the page does, until it ends.
fn look(url: &str) -> Option<std::thread::JoinHandle<()>> {
    let address = url.strip_prefix("http://")?.split('/').next()?.to_owned();
    let endpoint: std::net::SocketAddr = address.parse().ok()?;
    if !endpoint.ip().is_loopback() {
        return None;
    }
    let path = url.split_once(&address)?.1.to_owned();
    let mut socket = TcpStream::connect_timeout(&endpoint, Duration::from_secs(3)).ok()?;
    socket.set_read_timeout(Some(Duration::from_secs(20))).ok()?;
    write!(socket, "GET {path} HTTP/1.1\r\nHost: {address}\r\n\r\n").ok()?;
    Some(std::thread::spawn(move || {
        let mut some = vec![0; 1 << 18];
        while socket.read(&mut some).is_ok_and(|n| n > 0) {}
    }))
}
/// How busy the whole PC is.
struct Load([u64; 3]);
impl Load {
    #[cfg(windows)]
    fn now() -> Self {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetSystemTimes(idle: *mut u64, system: *mut u64, user: *mut u64) -> i32;
        }
        let mut t = [0u64; 3];
        let [a, b, c] = &mut t;
        unsafe { GetSystemTimes(a, b, c) };
        Self(t)
    }
    #[cfg(not(windows))]
    fn now() -> Self {
        Self([0; 3])
    }
    /// The free share of the processor since then.
    fn free(&self) -> f64 {
        let now = Self::now().0;
        let [idle, system, user] = [0, 1, 2].map(|n| (now[n] - self.0[n]) as f64);
        (idle / (system + user).max(1.) * 100.).round() / 100.
    }
}
/// Seconds of processor time this program has used so far.
#[cfg(windows)]
fn worked() -> f64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(of: isize, a: *mut u64, b: *mut u64, system: *mut u64, own: *mut u64) -> i32;
    }
    let mut t = [0u64; 4];
    let [a, b, c, d] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) };
    (t[2] + t[3]) as f64 / 1e7
}
#[cfg(not(windows))]
fn worked() -> f64 {
    0.
}
fn millis(from: Instant) -> f64 {
    (from.elapsed().as_secs_f64() * 10_000.).round() / 10.
}
fn record(app: &Phase6, to: &Path) -> Result<Value, Failure> {
    record_while(app, to, || {
        sleep(Duration::from_millis(3000));
        Ok(())
    })
}
fn record_while(
    app: &Phase6,
    to: &Path,
    during: impl FnOnce() -> Result<(), Failure>,
) -> Result<Value, Failure> {
    let folder = to.parent().ok_or("No folder")?.join("data/recordings");
    let begun = Instant::now();
    let started = app.tool("obs_start_recording", json!({}))?;
    let start_ms = millis(begun);
    let (at, before_work) = (Instant::now(), worked());
    let load = Load::now();
    let went = during();
    let cores = (worked() - before_work) / at.elapsed().as_secs_f64();
    let free = load.free();
    let took = (at.elapsed().as_secs_f64() * 10.).round() / 10.;
    let begun = Instant::now();
    let mut tries = 1;
    let done = loop {
        match app.tool("obs_stop_recording", json!({})) {
            Ok(done) => break done,
            Err(e) if tries < 4 && (e.contains("Retry Stop") || e.contains("still finalizing")) => {
                eprintln!("LC stop, try {tries}, {} ms: {e}", millis(begun));
                sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let message = format!("Stop failed on try {tries} after {} ms: {e}", millis(begun));
                eprintln!("LC {message}");
                return Err(message.into());
            }
        }
        tries += 1;
    };
    let stop_ms = millis(begun);
    went?;
    let (film, manifest, bytes) = finished_take(&folder, &started, &done)?;
    Ok(json!({"file":film,"manifest":manifest,"bytes":bytes,"cores":(cores*100.).round()/100.,"start_ms":start_ms,
        "seconds":took,"stop_ms":stop_ms,"stop_tries":tries,"free":free}))
}

/// Only use the take returned by Stop. A different file in the same directory
/// might be a separate camera, a remux, or a partial file from a failed take.
fn finished_take(folder: &Path, started: &Value, done: &Value) -> Result<(PathBuf, PathBuf, u64), Failure> {
    if done["active"] != false || done["finalize_pending"] != false || !done["error"].is_null() {
        return Err("The recording has not finished successfully.".into());
    }
    let film = PathBuf::from(done["config"]["output_path"].as_str().ok_or("No recording path")?);
    let manifest = PathBuf::from(done["manifest_path"].as_str().ok_or("No recording details")?);
    let root = folder.canonicalize()?;
    for path in [&film, &manifest] {
        if path.canonicalize()?.parent() != Some(root.as_path()) || !path.is_file() {
            return Err("Unexpected recording location.".into());
        }
    }
    let bytes = film.metadata()?.len();
    if bytes == 0 || !matches!(film.extension().and_then(|s| s.to_str()), Some("mkv" | "mp4" | "mov")) {
        return Err("Empty or unsupported recording.".into());
    }
    let details: Value = serde_json::from_slice(&std::fs::read(&manifest)?)?;
    if done["duration_ms"].as_u64().is_none_or(|ms| ms == 0) {
        return Err("The recording duration is missing or empty.".into());
    }
    if started["config"]["output_path"] != done["config"]["output_path"]
        || details["recording"]["output_path"] != done["config"]["output_path"]
        || started["started_utc"].is_null()
        || started["started_utc"] != done["started_utc"]
        || details["started_utc"] != done["started_utc"]
        || details["duration_ms"] != done["duration_ms"]
    {
        return Err("Recording details belong to a different take.".into());
    }
    Ok((film, manifest, bytes))
}

fn video(studio: &StudioState) -> Result<Value, Failure> {
    Ok(studio.live_preview_frame()?["studio"]["status"]["video"].clone())
}

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !["--verify-ui", "--verify-compositor"].iter().all(|w| args.iter().any(|a| a == w)) {
        return Err("Add --verify-ui --verify-compositor. Nothing was started.".into());
    }
    let rest: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let picture = rest.first().ok_or("Which picture?")?.to_string();
    let folder = PathBuf::from(rest.get(1).ok_or("Which folder?")?);
    let window = rest.iter().find_map(|a| a.strip_prefix("window=")).map(str::to_owned);
    let canvas = rest.iter().skip(2).find_map(|a| {
        let (w, h) = a.split_once('x')?;
        Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
    });
    std::env::set_var("LOGICCUT_ARTIFACT_DIR", folder.join("data"));
    std::fs::create_dir_all(folder.join("data"))?;
    let studio = StudioState::production()?;
    let app = Phase6::new(studio.clone(), folder.join("data"));
    let result = check(&studio, &app, &picture, &folder, canvas, window);
    // Report a measurement error even if cleanup has a separate problem.
    if let Err(error) = &result {
        eprintln!("LC measurement failed: {error}");
        let _ = std::fs::write(folder.join("error.txt"), error.to_string());
    }
    let shutdown = studio.shutdown();
    let out = result?;
    shutdown?;
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

fn check(
    studio: &StudioState,
    app: &Phase6,
    picture: &str,
    folder: &Path,
    canvas: Option<(u32, u32)>,
    window: Option<String>,
) -> Result<Value, Failure> {
    let mut out = json!({});
    // Preserve each completed step even if an unrelated later step fails.
    let save = |label: &str, value: &Value| -> Result<(), Failure> {
        std::fs::write(folder.join(format!("result-{label}.json")), serde_json::to_vec_pretty(value)?)?;
        Ok(())
    };
    if let Some((w, h)) = canvas {
        let mut config = video(studio)?;
        for key in ["base_width", "output_width"] {
            config[key] = json!(w);
        }
        for key in ["base_height", "output_height"] {
            config[key] = json!(h);
        }
        app.tool("obs_configure_video", json!({"config":config}))?;
    }
    studio.create_scene("Picture".into())?;
    studio.select_scene("Picture".into())?;
    let live = studio.live_preview_frame()?;
    let size = [live["width"].as_f64().unwrap_or(0.), live["height"].as_f64().unwrap_or(0.)];
    out["canvas"] = json!(size);
    out["engine"] = live["obs_mode"].clone();
    let (kind, settings) = match &window {
        Some(id) => ("window", json!({"window":id,"cursor":false,"method":2,"client_area":true})),
        None => ("image", json!({"file":picture})),
    };
    studio.add_source("Picture".into(), "Shown".into(), kind.into(), Some(settings))?;
    // As fit_camera places a screen: in the middle, as large as the canvas.
    studio.set_transform(
        "Picture".into(),
        "Shown".into(),
        json!({"pos":[size[0]/2.,size[1]/2.],"bounds":size,"bounds_type":"scale_inner"}),
    )?;
    let scenes = studio.list_scenes()?;
    let scene = scenes["scenes"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["name"] == "Picture"))
        .ok_or("No scene")?;
    let source = &scene["items"][0]["source"]["id"];
    app.tool(
        "obs_set_scene_item_state",
        json!({"scene":scene["id"],"source":source,"state":{"alignment":0}}),
    )?;
    sleep(Duration::from_millis(900));
    let live = studio.live_preview_frame()?;
    let mut url = live["preview_url"].as_str().ok_or("No monitor")?.to_owned();
    let bytes = settle(&url).map_err(|e| format!("Initial monitor: {e}"))?;
    std::fs::write(folder.join("monitor.jpg"), &bytes)?;
    studio.create_scene("Other".into())?;
    let live = studio.live_preview_frame()?;
    out["monitor"] = json!({"width":live["preview_width"],"height":live["preview_height"],"bytes":bytes.len(),"encode_ms":live["avg_encode_ms"]});
    // The page says how many dots of the screen the picture covers.
    for place in [[2560, 1440], [1280, 720], [960, 540]] {
        // How long the engine's own thread is busy with the new picture, and
        // what a scene change and other requests notice of closing the old one,
        // which somebody still looks at.
        let _viewer = look(&url).ok_or("Could not attach a test viewer to the monitor")?;
        sleep(Duration::from_millis(300));
        let at = Instant::now();
        let mut live = app.request("preview", json!({"place":place}))?;
        let made = millis(at);
        let at = Instant::now();
        studio.select_scene("Other".into())?;
        let cut = millis(at);
        let mut closed: f64 = 0.;
        for _ in 0..25 {
            let at = Instant::now();
            live = app.request("preview", json!({"place":place}))?;
            closed = closed.max(millis(at));
            sleep(Duration::from_millis(10));
        }
        let at = Instant::now();
        studio.select_scene("Picture".into())?;
        let plain = millis(at);
        url = live["preview_url"].as_str().ok_or("No monitor")?.to_owned();
        let frame = settle(&url).map_err(|e| format!("Monitor {place:?}: {e}"))?;
        std::fs::write(folder.join(format!("monitor-{}.jpg", place[0])), frame)?;
        sleep(Duration::from_millis(700));
        let live = studio.live_preview_frame()?;
        out["places"][place[0].to_string()] =
            json!([live["preview_width"], live["preview_height"], live["avg_encode_ms"], made, cut, closed, plain]);
    }
    save("monitor", &out)?;
    let boards = views(studio, app, picture, folder, size, &mut out)?;
    save("boards", &out)?;
    out["recording"] = record(app, &folder.join("recording"))?;
    save("recording", &out)?;
    if window.is_none() {
        // A window that does not exist stands for a screen that is not on show.
        // Nothing of the desktop is ever captured here.
        studio.create_scene("Screen".into())?;
        studio.add_source(
            "Screen".into(),
            "Nothing".into(),
            "window".into(),
            Some(json!({"window":"none:none:logiccut-picture-check-none.exe","cursor":false,"method":2})),
        )?;
        studio.select_scene("Picture".into())?;
        out["recording_auto"] = record(app, &folder.join("recording"))?;
        save("automatic", &out)?;
        // Never start another take or resize Video after a failed Stop. Otherwise a
        // later "Stop outputs" error hides the original problem and its timing.
        out["moves"] = moves(studio, app, folder, &boards)
            .map_err(|e| format!("Cuts and fades recording: {e}"))?;
        save("moves", &out)?;
        if let Ok(clip) = std::env::var("LC_FLASH") {
            out["sound"] = sound(studio, app, folder, &clip)
                .map_err(|e| format!("Sound alignment recording: {e}"))?;
            save("sound", &out)?;
        }
        studio.select_scene("Picture".into())?;
    }
    if canvas.is_none() {
        // What "Picture size: 1440p" on the Settings page does today.
        let mut config = video(studio)?;
        config["output_width"] = json!(2560);
        config["output_height"] = json!(1440);
        app.tool("obs_configure_video", json!({"config":config}))?;
        sleep(Duration::from_millis(900));
        out["recording_1440"] = record(app, &folder.join("recording"))?;
        save("1440", &out)?;
    }
    Ok(out)
}

/// Cuts and fades while a file is written. Every scene shows the same picture,
/// so a missing or black frame stands out at once.
fn moves(studio: &StudioState, app: &Phase6, folder: &Path, boards: &[Value]) -> Result<Value, Failure> {
    let wait = |ms| sleep(Duration::from_millis(ms));
    let go = |to: &Value, how: &str| {
        app.request("direct", json!({"scene":to["scene"],"action":"switch","transition":how,"duration":300}))
            .map(|_| ())
    };
    record_while(app, &folder.join("recording"), || {
        wait(700);
        for name in ["Board 1", "Board 2", "Picture", "Board 3"] {
            studio.select_scene(name.into())?;
            wait(280);
        }
        for (to, how) in [(1, "fade"), (2, "fade"), (3, "cut"), (4, "cut"), (5, "fade")] {
            go(&boards[to], how)?;
            wait(650);
        }
        for name in ["Board 1", "Picture"] {
            studio.select_scene(name.into())?;
            wait(280);
        }
        Ok(())
    })
}
/// A clip that flashes and beeps at the same moment. It is only recorded, never
/// played aloud.
fn sound(studio: &StudioState, app: &Phase6, folder: &Path, clip: &str) -> Result<Value, Failure> {
    studio.create_scene("Flash".into())?;
    studio.add_source(
        "Flash".into(),
        "Clip".into(),
        "media".into(),
        Some(json!({"local_file":clip,"is_local_file":true,"looping":true})),
    )?;
    studio.select_scene("Flash".into())?;
    sleep(Duration::from_millis(800));
    record_while(app, &folder.join("recording"), || {
        sleep(Duration::from_millis(5000));
        Ok(())
    })
}

/// The other places that show a picture: a scene that is not on air, and the
/// board with one, four, nine and sixteen scenes.
fn views(
    studio: &StudioState,
    app: &Phase6,
    picture: &str,
    folder: &Path,
    size: [f64; 2],
    out: &mut Value,
) -> Result<Vec<Value>, Failure> {
    let mut entries = Vec::new();
    for n in 1..=16 {
        let name = format!("Board {n}");
        studio.create_scene(name.clone())?;
        studio.add_source(name.clone(), format!("Shown {n}"), "image".into(), Some(json!({"file":picture})))?;
        studio.set_transform(
            name.clone(),
            format!("Shown {n}"),
            json!({"pos":[size[0]/2.,size[1]/2.],"bounds":size,"bounds_type":"scale_inner"}),
        )?;
        let scenes = studio.list_scenes()?;
        let scene = scenes["scenes"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["name"] == name.as_str()))
            .ok_or("No scene")?;
        let source = &scene["items"][0]["source"]["id"];
        app.tool(
            "obs_set_scene_item_state",
            json!({"scene":scene["id"],"source":source,"state":{"alignment":0}}),
        )?;
        entries.push(json!({"scene":scene["id"]}));
    }
    studio.select_scene("Picture".into())?;
    let view = app.request("design_view", json!({"scene":entries[0]["scene"],"place":[2560, 1440]}))?;
    let url = view["preview_url"].as_str().ok_or("No scene view")?.to_owned();
    let frame = settle(&url).map_err(|e| format!("Off-air scene: {e}"))?;
    std::fs::write(folder.join("scene.jpg"), frame)?;
    for (count, tile) in [(1usize, [1280, 720]), (4, [640, 360]), (9, [424, 238]), (16, [320, 180])] {
        let view = app.request("design_board", json!({"entries":&entries[..count],"tile":tile}))?;
        let url = view["preview_url"].as_str().ok_or("No board")?.to_owned();
        let frame = settle(&url).map_err(|e| format!("Board with {count} scenes: {e}"))?;
        std::fs::write(folder.join(format!("board-{count}.jpg")), frame)?;
        out["board"][count.to_string()] = json!([view["columns"], view["rows"]]);
    }
    app.request("design_close", json!({}))?;
    Ok(entries)
}

#[cfg(test)]
mod frame_checks {
    use super::*;
    use std::net::TcpListener;

    fn read(answer: &'static [u8]) -> Result<Vec<u8>, Failure> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let url = format!("http://{}/preview.mjpg?token=test", listener.local_addr()?);
        let writer = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8];
            while request.len() < 2048 && !request.ends_with(b"\r\n\r\n") {
                peer.read_exact(&mut byte).unwrap();
                request.extend(byte);
            }
            peer.write_all(answer).unwrap();
            peer.shutdown(std::net::Shutdown::Write).unwrap();
        });
        let result = fetch(&url);
        writer.join().unwrap();
        result
    }

    #[test]
    fn a_real_response_delivers_the_exact_frame_bytes() {
        let frame = read(b"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 6\r\n\r\n\xff\xd8xx\xff\xd9").unwrap();
        assert_eq!(frame, b"\xff\xd8xx\xff\xd9");
    }
    #[test]
    fn a_monitor_still_starting_is_not_an_empty_success() {
        assert!(read(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n").is_err());
    }
    #[test]
    fn a_truncated_answer_is_not_a_frame() {
        assert!(read(b"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 8\r\n\r\n\xff\xd8xx\xff\xd9").is_err());
        assert!(read(b"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 6\r\n\r\n\xff\xd8xxxx").is_err());
    }
}
