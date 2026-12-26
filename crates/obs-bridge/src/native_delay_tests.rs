//! The delay from the drawn picture to the viewer's decoder. The program shows a clock, small servers on this
//! PC receive the streams and read the clock from the decoded pictures. What a viewer can know is what is
//! judged, not what the program says about itself.
//!
//! No camera, no sound device, no network apart from 127.0.0.1, and only the software renderer.
use super::*;
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::JoinHandle,
};

const W: usize = 640;
const H: usize = 360;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Look {
    Card,
    /// The clock that a viewer reads, in milliseconds.
    Clock(i64),
    Bad,
}

/// 48 squares: 32 bits of time, 8 to check them, 8 that say what this is.
fn squares(ms: u32) -> u64 {
    let check = ms.to_be_bytes().iter().fold(0x5A, |a, b| a ^ b);
    u64::from(ms) << 16 | u64::from(check) << 8 | 0xAA
}
fn paint(bits: u64, pixel: usize) -> Vec<u8> {
    let mut all = vec![96; W * H * pixel];
    for n in 0..48 {
        let on = if bits >> (47 - n) & 1 == 1 { 235 } else { 16 };
        for y in 0..40 {
            let from = ((n / 16 * 40 + y) * W + n % 16 * 40) * pixel;
            all[from..from + 40 * pixel].fill(on);
        }
    }
    if pixel == 4 {
        all.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    all
}
fn read(gray: &[u8]) -> Look {
    let bits = (0..48).fold(0u64, |all, n| all << 1 | u64::from(gray[(n / 16 * 40 + 20) * W + n % 16 * 40 + 20] > 128));
    match bits {
        0x0F => Look::Card,
        _ if squares((bits >> 16) as u32) == bits => Look::Clock((bits >> 16) as i64),
        _ => Look::Bad,
    }
}
/// The card as a picture file: 24 bits, from the bottom up.
fn card_file(path: &Path) -> std::io::Result<()> {
    let (size, picture) = ((W * H * 3) as u32, paint(0x0F, 3));
    let mut file = b"BM".to_vec();
    for v in [54 + size, 0, 54, 40, W as u32, H as u32, 1 | 24 << 16, 0, size, 0, 0, 0, 0] {
        file.extend(v.to_le_bytes());
    }
    picture.chunks(W * 3).rev().for_each(|row| file.extend(row));
    std::fs::write(path, file)
}

type Frames = Arc<Mutex<Vec<(i64, Look)>>>;
/// A viewer: receives one connection and decodes it at once.
pub(crate) struct Viewer {
    child: Child,
    frames: Frames,
    thread: Option<JoinHandle<()>>,
    log: PathBuf,
}
impl Viewer {
    fn new(dir: &Path, name: &str, port: u16, base: (Instant, i64)) -> Result<Self> {
        let log = dir.join(format!("{name}.log"));
        let program = std::env::var_os("LOGICCUT_TEST_FFMPEG").unwrap_or_else(|| "ffmpeg.exe".into());
        let mut child = Command::new(program)
            .args(["-hide_banner", "-loglevel", "warning", "-y", "-probesize", "200000", "-analyzeduration", "1000000"])
            .args(["-listen", "1", "-i", &format!("rtmp://127.0.0.1:{port}/live/test"), "-map", "0:v:0"])
            .args(["-fps_mode", "passthrough", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&log)?)
            .creation_flags(0x0800_4000) // no window, below normal
            .spawn()?;
        let frames = Frames::default();
        let (mut out, to) = (child.stdout.take().unwrap(), frames.clone());
        let thread = std::thread::spawn(move || {
            let mut gray = vec![0; W * H];
            while out.read_exact(&mut gray).is_ok() {
                let now = base.1 + base.0.elapsed().as_millis() as i64;
                to.lock().unwrap().push((now, read(&gray)));
            }
        });
        Ok(Self { child, frames, thread: Some(thread), log })
    }
    pub(crate) fn shown(&self) -> usize {
        clocks(&self.all()).len()
    }
    fn all(&self) -> Vec<(i64, Look)> {
        self.frames.lock().unwrap().clone()
    }
    /// The end of the stream is the end of the viewer. One that has to be killed says nothing useful then.
    pub(crate) fn close(mut self, kill: bool) -> Vec<(i64, Look)> {
        let until = Instant::now() + Duration::from_secs(6);
        while !kill && self.child.try_wait().unwrap().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.thread.take().unwrap().join().unwrap();
        let said = std::fs::read_to_string(&self.log).unwrap();
        let wrong = ["error", "conceal", "corrupt", "non-existing", "Invalid", "reference", "monoton", "missing"];
        let bad: Vec<_> = said.lines().filter(|l| wrong.iter().any(|w| l.contains(w)) && !l.contains("I/O error")).collect();
        assert!(kill || bad.is_empty(), "the decoder complains: {bad:?}");
        self.all()
    }
}
impl Drop for Viewer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A service that only hands out its address. The real module would look for news on the internet.
mod service {
    use super::*;
    use std::ffi::c_char;
    type Address = [CString; 2];
    unsafe extern "C" fn name(_: *mut c_void) -> *const c_char {
        c"Test".as_ptr()
    }
    unsafe extern "C" fn protocol(_: *mut c_void) -> *const c_char {
        c"RTMP".as_ptr()
    }
    unsafe extern "C" fn create(_: *mut ffi::obs_data_t, service: *mut ffi::obs_service_t) -> *mut c_void {
        let _ = service;
        let address = NEXT.lock().unwrap().clone();
        Box::into_raw(Box::new(address.map(|a| CString::new(a).unwrap()))).cast()
    }
    unsafe extern "C" fn destroy(data: *mut c_void) {
        drop(unsafe { Box::from_raw(data.cast::<Address>()) });
    }
    unsafe extern "C" fn info(data: *mut c_void, kind: u32) -> *const c_char {
        let address = unsafe { &*data.cast::<Address>() };
        match kind {
            0 => address[0].as_ptr(),
            2 => address[1].as_ptr(),
            _ => ptr::null(),
        }
    }
    unsafe extern "C" fn url(data: *mut c_void) -> *const c_char {
        unsafe { info(data, 0) }
    }
    unsafe extern "C" fn key(data: *mut c_void) -> *const c_char {
        unsafe { info(data, 2) }
    }
    unsafe extern "C" fn can(_: *mut c_void) -> bool {
        true
    }
    pub static NEXT: Mutex<[String; 2]> = Mutex::new([String::new(), String::new()]);
    pub fn register(lib: &ffi::ObsLibrary) -> Result<()> {
        let register = optional!(lib, obs_register_service_s);
        unsafe {
            let mut i: ffi::obs_service_info = std::mem::zeroed();
            i.id = c"rtmp_custom".as_ptr();
            i.get_name = Some(name);
            i.create = Some(create);
            i.destroy = Some(destroy);
            i.get_protocol = Some(protocol);
            i.get_connect_info = Some(info);
            i.get_url = Some(url);
            i.get_key = Some(key);
            i.can_try_to_connect = Some(can);
            register(&i, std::mem::size_of::<ffi::obs_service_info>());
        }
        Ok(())
    }
}

pub(crate) struct World {
    studio: ObsController<LibObsBackend>,
    clock: String,
    base: (Instant, i64),
    start: Instant,
    dir: tempfile::TempDir,
    drawn: i64,
}
impl World {
    pub(crate) fn new() -> Result<Self> {
        assert!(
            std::env::var("LOGICCUT_TEST_ADAPTER").is_ok(),
            "Say which adapter is the software renderer. This test never draws on a graphics card."
        );
        let mut paths = ffi::ObsRuntimePaths::discover()?;
        paths.plugins.retain(|p| matches!(p.name.as_str(), "obs-ffmpeg" | "obs-x264" | "image-source" | "obs-outputs"));
        let mut studio = ObsController::new(LibObsBackend::new(paths)?);
        let back = studio.backend_mut();
        service::register(&back.lib)?;
        let (w, h) = (W, H);
        back.feature(
            "configure_video",
            &json!({"base_width":w,"base_height":h,"output_width":w,"output_height":h,"fps_num":30,"fps_den":1,
                "color_format":"NV12","color_space":"709","color_range":"partial"}),
        )?;
        back.feature(
            "configure_encoder",
            &json!({"encoder_id":"obs_x264","rate_control":"CBR","bitrate_kbps":1500,"keyframe_seconds":2,"cqp":20,
                "preset":"veryfast","container":"mkv","auto_remux":false}),
        )?;
        let base = (Instant::now(), back.delay_clock()? / 1000);
        let scene = studio.create_scene("Clock")?;
        let clock = studio.add_source(&scene.id, "Clock", SourceKind::Custom(GRAPHIC_ID.into()), json!({}))?.source.id;
        Ok(Self { studio, clock, base, start: Instant::now(), dir: tempfile::tempdir()?, drawn: 0 })
    }
    fn now(&self) -> i64 {
        self.base.1 + self.base.0.elapsed().as_millis() as i64
    }
    pub(crate) fn say(&self, what: &str) {
        eprintln!("{:6.2} s  {what}", self.start.elapsed().as_secs_f64());
    }
    pub(crate) fn ask(&mut self, op: &str, args: Value) -> Result<Value> {
        self.studio.backend_mut().feature(op, &args)
    }
    fn draw(&mut self) {
        let now = self.now();
        if now - self.drawn >= 12 {
            self.drawn = now;
            let mut picture = paint(squares(now as u32), 4);
            self.studio.backend().push_graphic(&self.clock, W as u32, H as u32, &mut picture).unwrap();
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    pub(crate) fn run(&mut self, seconds: f64) {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < until {
            self.draw();
        }
    }
    pub(crate) fn until(&mut self, what: &str, seconds: u64, mut ready: impl FnMut(&mut Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(seconds);
        while !ready(self) {
            assert!(Instant::now() < until, "still waiting: {what}: {}", self.ask("delay_status", json!({})).unwrap());
            for _ in 0..5 {
                self.draw();
            }
        }
        self.say(what);
    }
    pub(crate) fn viewer(&mut self, name: &str, port: u16) -> Result<Viewer> {
        let viewer = Viewer::new(self.dir.path(), name, port, self.base)?;
        self.run(0.8);
        Ok(viewer)
    }
    /// Where the next service leads.
    pub(crate) fn next(&self, port: u16) -> String {
        let server = format!("rtmp://127.0.0.1:{port}/live");
        *service::NEXT.lock().unwrap() = [server.clone(), "test".into()];
        server
    }
    fn place(&mut self, id: &str, port: u16) -> Result<()> {
        let server = self.next(port);
        self.ask("phase6_start_destination", json!({"id":id,"server_url":server,"stream_key":"test"})).map(drop)
    }
    fn of(&mut self, id: &str) -> Value {
        self.ask("delay_status", json!({})).unwrap()["places"][format!("destination:{id}")].clone()
    }
}
pub(crate) fn port() -> u16 {
    loop {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        if port != 47823 {
            return port;
        }
    }
}
fn clocks(frames: &[(i64, Look)]) -> Vec<(i64, i64)> {
    frames.iter().filter_map(|(at, look)| if let Look::Clock(c) = look { Some((*at, *c)) } else { None }).collect()
}

#[test]
#[ignore = "Uses isolated libobs, x264 and the software renderer. Run alone in the native verification slot."]
fn viewers_never_see_a_picture_too_early() -> Result<()> {
    let mut w = World::new()?;
    let picture = w.dir.path().join("card.bmp");
    card_file(&picture)?;
    w.run(0.3);

    // Nothing starts with a delay before its card is there.
    assert!(w.ask("delay_begin", json!({"seconds":4})).is_err());
    w.ask("delay_card", json!({"file":picture}))?;
    assert!(w.ask("delay_begin", json!({"seconds":4})).is_err());
    w.until("the card is ready", 20, |w| w.ask("delay_status", json!({})).unwrap()["card"] == "ready");
    w.ask("delay_begin", json!({"seconds":4}))?;
    assert!(w.ask("start_stream", json!({})).is_err(), "the present next to a delay");
    assert!(w.ask("start_virtual_cam", json!({})).is_err(), "the present next to a delay");

    let (one, two) = (port(), port());
    let a = w.viewer("a", one)?;
    let live = w.now();
    w.place("a", one)?;
    w.say("the first place is live");
    w.run(5.0);
    let b = w.viewer("b", two)?;
    w.place("b", two)?;
    w.say("the second place is live");
    w.run(6.0);
    assert!(clocks(&a.all()).len() > 60 && clocks(&b.all()).len() > 10, "the show has not begun");

    let hid = w.ask("delay_hide_last", json!({"seconds":2}))?;
    let hidden = w.now();
    w.say(&format!("hide the last 2 s: {hid}"));
    assert_eq!(hid["missed_s"], 0.0);
    w.run(8.0);

    w.ask("delay_set", json!({"seconds":7}))?;
    w.until("the delay is 7 s now", 6, |w| ["a", "b"].iter().all(|p| w.of(p)["delay_s"].as_f64() >= Some(7.0)));
    let long = w.now();
    w.run(5.0);
    let short = w.now();
    w.ask("delay_set", json!({"seconds":4}))?;
    w.until("the delay is 4 s again", 6, |w| ["a", "b"].iter().all(|p| w.of(p)["delay_s"].as_f64() < Some(4.1)));
    w.run(1.5);

    w.ask("delay_hide_all", json!({}))?;
    let gone = w.now();
    w.say("hide everything");
    w.run(1.0);
    assert!(w.of("a")["card"] == true && w.of("b")["card"] == true);
    w.run(7.0);

    let first = a.close(true);
    w.say("the first place has lost its connection");
    w.run(2.0);
    let a = w.viewer("a2", one)?;
    w.until("the first place shows the program again", 25, |w| w.of("a")["connections"] == 2 && w.of("a")["card"] == false);
    w.run(2.0);

    w.ask("delay_finish", json!({}))?;
    let end = w.now();
    w.say("the end, viewers may see the rest");
    w.until("the rest has left", 8, |w| w.ask("delay_status", json!({})).unwrap()["rest_s"] == 0.0);
    let status = w.ask("delay_status", json!({}))?;
    eprintln!("          {status}");
    assert_eq!(status["faults"], 0);
    assert!(w.ask("delay_close", json!({})).is_err(), "the places still use it");
    let log = std::mem::take(&mut *w.studio.backend().features.delay.live.as_ref().unwrap().shared.log.lock().unwrap());
    w.ask("phase6_stop_destination", json!({"id":"a"}))?;
    w.ask("phase6_stop_destination", json!({"id":"b"}))?;
    w.ask("delay_close", json!({}))?;
    let seen = [("first", first), ("first again", a.close(false)), ("second", b.close(false))];

    // What the engine sent: never younger than promised, and never the present.
    let youngest = |video: bool| {
        log.iter().filter(|l| l.1 == video).filter_map(|l| l.3.map(|from| l.2 - from)).min().unwrap() as f64 / 1000.0
    };
    eprintln!("packets {}, youngest picture {} ms, youngest sound {} ms", log.len(), youngest(true), youngest(false));
    assert!(youngest(true) >= 3_983.0 && youngest(false) >= 3_989.0);

    // What viewers could read from their pictures.
    for (name, frames) in &seen {
        let show = clocks(frames);
        let age = |from: i64, to: i64| show.iter().filter(|f| f.0 >= from && f.0 < to).map(|f| f.0 - f.1).min();
        eprintln!(
            "{name}: {} pictures, {} of the show, the youngest {:?} ms old, {:?} ms with the longer delay",
            frames.len(), show.len(), age(0, i64::MAX), age(long + 300, short)
        );
        assert!(!frames.iter().any(|f| f.1 == Look::Bad), "a broken picture");
        assert_eq!(frames[0].1, Look::Card, "a connection begins with the card");
        assert!(show.len() > 40);
        assert!(age(0, i64::MAX) >= Some(4_000), "too early");
        assert!(age(long + 300, short).is_none_or(|age| age >= 7_000), "too early for the longer delay");
        assert!(show.windows(2).all(|p| p[1].1 >= p[0].1), "back in time");
        for (at, c) in &show {
            assert!(*c >= live - 3_000, "from before the stream");
            assert!(*c <= hidden - 2_000 || *c >= hidden, "a hidden moment was seen");
            assert!(*c <= gone - 3_900 || *c >= gone, "a moment was seen after everything was hidden");
            assert!(*c <= end, "a moment after the end was seen");
            assert!(*at < gone + 400 || *c >= gone, "the card came too late");
        }
    }
    let last = clocks(&seen[2].1).last().unwrap().1;
    assert!(end - last < 200, "the end is missing: {} ms", end - last);

    // The same card for the next stream, and then the delay itself breaks. Viewers must get the card.
    w.ask("delay_begin", json!({"seconds":2}))?;
    let c = w.viewer("c", one)?;
    w.place("c", one)?;
    w.until("the next stream shows the program", 12, |w| w.of("c")["card"] == false);
    w.run(2.0);
    let shared = w.studio.backend().features.delay.live.as_ref().unwrap().shared.clone();
    let broken = std::thread::spawn(move || {
        let _lock = shared.show.lock().unwrap();
        panic!("on purpose");
    });
    assert!(broken.join().is_err());
    let at = w.now();
    w.say("the delay is broken on purpose");
    w.run(3.0);
    let faults = w.ask("delay_status", json!({}))?["faults"].as_u64().unwrap();
    w.ask("phase6_stop_destination", json!({"id":"c"}))?;
    w.ask("delay_close", json!({}))?;
    let frames = c.close(false);
    let after: Vec<_> = frames.iter().filter(|f| f.0 > at + 400).collect();
    eprintln!("after the fault: {faults} packets replaced, {} pictures, all of them the card", after.len());
    assert!(faults > 100 && after.len() > 40 && after.iter().all(|f| f.1 == Look::Card));
    assert!(clocks(&frames).iter().all(|f| f.0 - f.1 >= 2_000));
    let late = unsafe { optional!(w.studio.backend().lib, obs_get_lagged_frames)() };
    eprintln!("pictures that the renderer drew too late: {late}");
    Ok(())
}
