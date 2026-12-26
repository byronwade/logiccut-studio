//! How long a scene change takes, measured inside the program without a window.
//!
//!     cargo run --release --example scene_speed -- --verify-ui --verify-compositor
//!
//! With both flags it draws plain color scenes with the real engine. It opens
//! no camera, microphone or phone and records and streams nothing. Without
//! them set LOGICCUT_MOCK_OBS=1. It writes only to LOGICCUT_ARTIFACT_DIR.
use serde_json::{json, Value};
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    hash::{Hash, Hasher},
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{sleep, JoinHandle},
    time::{Duration, Instant},
};
use studio_app::{Phase6, StudioState};

const SCENES: usize = 12;
const LAYERS: usize = 6;
type Failure = Box<dyn std::error::Error + Send + Sync>;
/// Every picture the monitor was sent: when it arrived, and what was in it.
type Pictures = Arc<Mutex<Vec<(Instant, u64)>>>;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}
fn summary(mut v: Vec<f64>) -> Value {
    if v.is_empty() {
        return json!({"count":0});
    }
    v.sort_by(f64::total_cmp);
    let at = |p: f64| (v[((v.len() - 1) as f64 * p).round() as usize] * 100.).round() / 100.;
    json!({"count":v.len(),"median":at(0.5),"p95":at(0.95),"longest":at(1.)})
}

fn watch(url: &str, stop: Arc<AtomicBool>) -> Result<Pictures, Failure> {
    let address = url.strip_prefix("http://").and_then(|s| s.split('/').next()).ok_or("No monitor")?;
    let token = url.split_once("?token=").map_or("", |(_, s)| s.split('&').next().unwrap_or(""));
    let mut socket = TcpStream::connect(address)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    write!(socket, "GET /preview.mjpg HTTP/1.1\r\nHost: {address}\r\nX-Studio-Token: {token}\r\nConnection: close\r\n\r\n")?;
    let pictures = Pictures::default();
    let seen = pictures.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::with_capacity(65536, socket);
        let (mut line, mut jpeg, mut length) = (String::new(), Vec::new(), 0);
        while !stop.load(Ordering::Relaxed) {
            line.clear();
            if !reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length:") {
                length = n.trim().parse().unwrap_or(0);
            } else if line.trim().is_empty() && length > 0 {
                jpeg.resize(length, 0);
                length = 0;
                if reader.read_exact(&mut jpeg).is_err() {
                    break;
                }
                let mut hash = DefaultHasher::new();
                jpeg.hash(&mut hash);
                seen.lock().unwrap().push((Instant::now(), hash.finish()));
            }
        }
    });
    Ok(pictures)
}

/// Requests that keep the engine thread busy: while one runs, the others wait.
struct Asking(Arc<AtomicBool>, Vec<JoinHandle<()>>);
impl Asking {
    fn start(studio: &StudioState, at_once: usize) -> Self {
        let busy = Arc::new(AtomicBool::new(true));
        let threads = (0..at_once).map(|n| {
            let (studio, busy) = (studio.clone(), busy.clone());
            std::thread::spawn(move || {
                for turn in n.. {
                    if !busy.load(Ordering::Relaxed) {
                        break;
                    }
                    if turn % 2 == 0 {
                        let _ = studio.live_preview_frame();
                    } else {
                        let _ = studio.bootstrap();
                    }
                }
            })
        });
        let threads = threads.collect();
        Self(busy, threads)
    }
    fn end(self) -> Result<(), Failure> {
        self.0.store(false, Ordering::Relaxed);
        for thread in self.1 {
            thread.join().map_err(|_| "The page's requests stopped.")?;
        }
        Ok(())
    }
}

struct Show {
    app: Phase6,
    ids: Vec<String>,
    names: Vec<String>,
    at: usize,
    pictures: Option<Pictures>,
    /// How each scene looks in the monitor, and how often it looked different.
    looks: HashMap<usize, u64>,
    wrong: usize,
}
impl Show {
    /// The monitor has to end on the scene that is on air, whatever came before.
    fn check(&mut self) {
        let Some(picture) = self.picture() else { return };
        if *self.looks.entry(self.at).or_insert(picture) != picture {
            self.wrong += 1;
        }
    }
    fn next(&self) -> usize {
        (self.at + 1) % self.ids.len()
    }
    fn cut(&mut self, extra: Value) -> Result<f64, Failure> {
        let to = self.next();
        let mut args = json!({"scene":self.ids[to],"action":"switch","expected_program":self.ids[self.at]});
        for (key, value) in extra.as_object().into_iter().flatten() {
            args[key] = value.clone();
        }
        let start = Instant::now();
        self.app.request("direct", args)?;
        let took = ms(start.elapsed());
        // Only now: after a refusal the scene on air is still the one before.
        self.at = to;
        Ok(took)
    }
    /// The way of a connected app and of the assistant.
    fn by_name(&mut self) -> Result<f64, Failure> {
        let to = self.next();
        let start = Instant::now();
        self.app.tool("obs_select_scene", json!({"name":self.names[to]}))?;
        let took = ms(start.elapsed());
        self.at = to;
        Ok(took)
    }
    fn picture(&self) -> Option<u64> {
        self.pictures.as_ref()?.lock().unwrap().last().map(|p| p.1)
    }
    /// From the press to the first different picture in the monitor.
    fn seen(&self, pressed: Instant, before: Option<u64>) -> Option<f64> {
        let pictures = self.pictures.as_ref()?;
        let end = pressed + Duration::from_millis(1500);
        while Instant::now() < end {
            let found = pictures.lock().unwrap().iter().find(|(at, hash)| *at > pressed && Some(*hash) != before).copied();
            if let Some((at, _)) = found {
                return Some(ms(at - pressed));
            }
            sleep(Duration::from_millis(1));
        }
        None
    }
    fn forget(&self) {
        if let Some(pictures) = &self.pictures {
            let mut pictures = pictures.lock().unwrap();
            let keep = pictures.len().saturating_sub(1);
            pictures.drain(..keep);
        }
    }
}

fn main() -> Result<(), Failure> {
    let wanted = ["--verify-ui", "--verify-compositor"];
    let mock = std::env::var("LOGICCUT_MOCK_OBS").as_deref() == Ok("1");
    if !mock && !wanted.iter().all(|w| std::env::args().any(|a| a == *w)) {
        return Err("Add --verify-ui --verify-compositor, or set LOGICCUT_MOCK_OBS=1. Nothing was started.".into());
    }
    let folder = std::env::var_os("LOGICCUT_ARTIFACT_DIR").ok_or("Set LOGICCUT_ARTIFACT_DIR to a folder for this test.")?;
    let studio = StudioState::production()?;
    let app = Phase6::new(studio.clone(), std::path::PathBuf::from(folder));
    let begin = Instant::now();
    let result = measure(&studio, app);
    studio.shutdown()?;
    let mut report = result?;
    report["seconds"] = json!(ms(begin.elapsed()).round() / 1000.);
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn measure(studio: &StudioState, app: Phase6) -> Result<Value, Failure> {
    let (mut ids, mut names) = (vec![], vec![]);
    for n in 0..SCENES {
        let name = format!("Speed {n}");
        let scene = studio.create_scene(name.clone())?;
        ids.push(scene["id"].as_str().ok_or("No scene")?.to_owned());
        for layer in 0..LAYERS {
            let shade = (n * 19 + layer * 7) as u32 & 0xff;
            let color = 0xff00_0000 | shade << 16 | (255 - shade) << 8 | (40 + n as u32 * 17);
            let size = if layer == 0 { (1920, 1080) } else { (200 + n * 40, 100 + layer * 90) };
            studio.add_source(
                name.clone(),
                format!("Color {n}-{layer}"),
                "color".into(),
                Some(json!({"color":color,"width":size.0,"height":size.1})),
            )?;
        }
        names.push(name);
    }
    studio.select_scene(names[0].clone())?;
    let live = studio.live_preview_frame()?;
    let stop = Arc::new(AtomicBool::new(false));
    let pictures = live["preview_url"].as_str().map(|url| watch(url, stop.clone())).transpose()?;
    let mut show = Show { app, ids, names, at: 0, pictures, looks: HashMap::new(), wrong: 0 };
    sleep(Duration::from_millis(700));
    let mut out = json!({"engine":live["obs_mode"],"scenes":SCENES,"layers_each":LAYERS});

    // What one request of the page costs the engine thread.
    for op in ["preview", "bootstrap"] {
        let mut times = vec![];
        for _ in 0..15 {
            let start = Instant::now();
            if op == "preview" {
                studio.live_preview_frame()?;
            } else {
                studio.bootstrap()?;
            }
            times.push(ms(start.elapsed()));
        }
        out["requests_ms"][op] = summary(times);
    }

    let mut times = vec![];
    for _ in 0..30 {
        times.push(show.cut(json!({}))?);
        sleep(Duration::from_millis(45));
    }
    out["cut_ms"]["alone"] = summary(times);

    // One page asks without a pause. Then a page, a second window and a connected app do.
    for (by, name, at_once) in [
        ("cut_ms", "while_one_asks", 1),
        ("cut_ms", "while_three_ask", 3),
        ("by_name_ms", "alone", 0),
        ("by_name_ms", "while_three_ask", 3),
    ] {
        let asking = Asking::start(studio, at_once);
        let mut times = vec![];
        for n in 0..40 {
            sleep(Duration::from_millis(27 + n % 11));
            times.push(if by == "cut_ms" { show.cut(json!({}))? } else { show.by_name()? });
        }
        asking.end()?;
        out[by][name] = summary(times);
    }

    if show.pictures.is_some() {
        for (name, at_once) in [("alone", 0), ("while_three_ask", 3)] {
            let asking = Asking::start(studio, at_once);
            let (mut times, mut missing) = (vec![], 0);
            for _ in 0..20 {
                sleep(Duration::from_millis(90));
                show.check();
                show.forget();
                let before = show.picture();
                let pressed = Instant::now();
                show.cut(json!({}))?;
                match show.seen(pressed, before) {
                    Some(t) => times.push(t),
                    None => missing += 1,
                }
            }
            asking.end()?;
            out["monitor_ms"][name] = summary(times);
            out["monitor_ms"][name]["never_seen"] = json!(missing);
        }
    }

    let (mut times, mut seen, mut missing) = (vec![], vec![], 0);
    for _ in 0..12 {
        show.forget();
        let before = show.picture();
        let pressed = Instant::now();
        times.push(show.cut(json!({"transition":"fade","duration":120}))?);
        if show.pictures.is_some() {
            match show.seen(pressed, before) {
                Some(t) => seen.push(t),
                None => missing += 1,
            }
        }
        sleep(Duration::from_millis(260));
        show.check();
    }
    // Someone who changes their mind: a fade in the middle of a fade, then a cut.
    let mut refused = 0;
    for _ in 0..4 {
        let _ = show.cut(json!({"transition":"fade","duration":150}))?;
        sleep(Duration::from_millis(50));
        for change in [json!({"transition":"fade","duration":150}), json!({})] {
            if show.cut(change).is_err() {
                refused += 1;
            }
            sleep(Duration::from_millis(50));
        }
        sleep(Duration::from_millis(250));
        show.check();
    }
    out["changed_mind"] = json!({"refused":refused});
    out["fade_ms"]["first"] = json!((times[0] * 100.).round() / 100.);
    out["fade_ms"]["later"] = summary(times.split_off(1));
    if show.pictures.is_some() {
        out["monitor_ms"]["fade"] = summary(seen);
        out["monitor_ms"]["fade"]["never_seen"] = json!(missing);
    }
    // After a fade the engine keeps its transition. A cut now goes through it.
    let mut times = vec![];
    for _ in 0..15 {
        times.push(show.cut(json!({}))?);
        sleep(Duration::from_millis(45));
    }
    out["cut_ms"]["after_a_fade"] = summary(times);
    if show.pictures.is_some() {
        out["wrong_pictures"] = json!(show.wrong);
    }
    stop.store(true, Ordering::Relaxed);
    Ok(out)
}
