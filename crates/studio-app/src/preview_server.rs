//! Bounded loopback MJPEG. The OBS callback only samples/copies into a single
//! latest-frame slot; encoding and all socket IO run outside the video thread.
use libobs_sys as ffi;
use serde_json::{json, Value};
use std::{
    ffi::c_void,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Condvar, Mutex, Weak,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
const MAX_HTTP_CLIENTS: usize = 6;
const SHUTDOWN_GRACE: Duration = Duration::from_millis(75);
/// The largest monitor picture: a whole 2560 x 1440 screen, dot for dot.
const PW: usize = 2560;
const PH: usize = 1440;
/// The monitor picture as long as nobody said how large it is shown.
const USUAL: [u32; 2] = [1920, 1080];
/// The picture for a collaborator on another computer stays this small.
const SHARED: [u32; 2] = [960, 540];
/// `size` made to fit into `room`, which is given lying down and turned for
/// upright pictures. Never larger than `size` itself.
fn fit([w, h]: [u32; 2], [long, short]: [u32; 2]) -> [u32; 2] {
    let factor = (long as f64 / w.max(h).max(1) as f64)
        .min(short as f64 / w.min(h).max(1) as f64)
        .min(1.);
    even([w as f64 * factor, h as f64 * factor])
}
fn even([w, h]: [f64; 2]) -> [u32; 2] {
    // The engine wants rows of whole groups of four and an even height.
    [
        ((w / 4.).round() as u32 * 4).max(16),
        ((h / 2.).round() as u32 * 2).max(16),
    ]
}
/// What the engine draws for a monitor. A screen of the user is usually larger
/// than the scene it is in. Drawing the scene that much larger keeps every dot
/// of the screen, and the picture is made smaller only once, at the end.
fn drawn([w, h]: [u32; 2]) -> [u32; 2] {
    let factor = (PW as f64 / w.max(h).max(1) as f64)
        .min(PH as f64 / w.min(h).max(1) as f64)
        .max(1.);
    even([w as f64 * factor, h as f64 * factor])
}
/// A size that came from the page.
pub(super) fn place(value: &Value) -> Option<[u32; 2]> {
    let size: [u32; 2] = serde_json::from_value(value.clone()).ok()?;
    size.iter().all(|n| (16..=16384).contains(n)).then_some(size)
}
/// A collaborator gets a copy of the program picture. While one is there, the
/// picture is not made smaller than that copy.
pub(super) fn for_guest(place: [u32; 2]) -> [u32; 2] {
    place.map(|n| n.max(SHARED[0]))
}
/// The size of the finished picture: exactly the dots it covers on the screen.
fn shown(canvas: [u32; 2], place: Option<[u32; 2]>) -> [u32; 2] {
    let full = drawn(canvas);
    let most = fit(full, [PW as u32, PH as u32]);
    let Some([w, h]) = place else {
        return fit(canvas, USUAL);
    };
    if w >= most[0] && h >= most[1] {
        return most;
    }
    let (w, h) = (w.max(160) as f64, h.max(90) as f64);
    let factor = (w / full[0] as f64).min(h / full[1] as f64);
    let size = [full[0] as f64 * factor, full[1] as f64 * factor];
    // The page rounds to whole dots in its own way. Take its size when the
    // shape is the same, so that nothing is resized again in the page.
    let same = (size[0] - w).abs() <= 4. && (size[1] - h).abs() <= 2.;
    let size = even(if same { [w, h] } else { size });
    [size[0].min(most[0]), size[1].min(most[1])]
}
/// Smaller by averaging, for the picture that goes to a collaborator.
fn shrink(bgr: &[u8], [w, h]: [usize; 2], [tw, th]: [usize; 2], out: &mut Vec<u8>) -> bool {
    if tw == 0 || th == 0 || tw > w || th > h || w * h * 3 != bgr.len() {
        return false;
    }
    if tw * 2 == w && th * 2 == h {
        return ffi::downsample_preview(bgr, w, h, out);
    }
    out.clear();
    out.reserve(tw * th * 3);
    for y in 0..th {
        let rows = y * h / th..((y + 1) * h).div_ceil(th);
        for x in 0..tw {
            let columns = x * w / tw..((x + 1) * w).div_ceil(tw);
            let mut sum = [0usize; 3];
            for row in rows.clone() {
                for p in bgr[(row * w + columns.start) * 3..(row * w + columns.end) * 3].chunks_exact(3) {
                    for n in 0..3 {
                        sum[n] += p[n] as usize;
                    }
                }
            }
            let count = rows.len() * columns.len();
            out.extend(sum.map(|n| ((n + count / 2) / count) as u8));
        }
    }
    true
}
struct Frames {
    jpeg: Arc<Vec<u8>>,
    jpeg_seq: u64,
    repeated: u64,
    share: Option<(u64, Arc<Vec<u8>>)>,
    metadata: Value,
    encode_us: [u64; 120],
    encode_count: usize,
    encode_total: u64,
    encode_errors: u64,
    generation: u64,
    non_black: bool,
    timestamp_ns: u64,
}
impl Default for Frames {
    fn default() -> Self {
        Self {
            jpeg: Arc::new(vec![]),
            jpeg_seq: 0,
            repeated: 0,
            share: None,
            metadata: Value::Null,
            encode_us: [0; 120],
            encode_count: 0,
            encode_total: 0,
            encode_errors: 0,
            generation: 0,
            non_black: false,
            timestamp_ns: 0,
        }
    }
}
struct Staging {
    rgb: Vec<u8>,
    raw_seq: u64,
    generation: u64,
    non_black: bool,
    timestamp_ns: u64,
}
struct Client {
    socket: TcpStream,
    /// The worker is between frames, so it does not depend on this client. It
    /// only needs a turn on the CPU to finish; shutdown must not cut it off. A
    /// worker that is paused while it sends a frame looks stalled and is cut.
    parked: AtomicBool,
}
struct Shared {
    staging: Mutex<Staging>,
    raw_ready: Condvar,
    frames: Mutex<Frames>,
    jpeg_ready: Condvar,
    clients: Mutex<Vec<Weak<Client>>>,
    stop: AtomicBool,
    active_clients: AtomicUsize,
    http_clients: AtomicUsize,
    snapshot_at: AtomicU64,
    share_requested: AtomicBool,
    cadence_ms: u64,
    sampled_at: AtomicU64,
    raw_frames: AtomicU64,
    non_black: AtomicU64,
    last_frame: AtomicU64,
    last_non_black: AtomicU64,
    first_frame: AtomicU64,
    raw_layout: [AtomicU64; 5],
    callback_us: AtomicU64,
    callback_max_us: AtomicU64,
    generation: AtomicU64,
    hold_until: AtomicU64,
    arrival_ns: AtomicU64,
    intervals_ns: [AtomicU64; 120],
    rejected_frames: AtomicU64,
    overwritten_frames: AtomicU64,
    origin: Instant,
    width: usize,
    height: usize,
    token: String,
}
impl Shared {
    fn new(metadata: Value, width: usize, height: usize) -> Self {
        Self {
            token: uuid::Uuid::new_v4().to_string(),
            cadence_ms: metadata["monitor_cadence_ms"].as_u64().unwrap_or(0),
            sampled_at: AtomicU64::new(0),
            staging: Mutex::new(Staging {
                rgb: vec![0; width * height * 3],
                raw_seq: 0,
                generation: 0,
                non_black: false,
                timestamp_ns: 0,
            }),
            raw_ready: Condvar::new(),
            frames: Mutex::new(Frames {
                metadata,
                ..Default::default()
            }),
            jpeg_ready: Condvar::new(),
            clients: Mutex::new(Vec::with_capacity(MAX_HTTP_CLIENTS)),
            stop: AtomicBool::new(false),
            active_clients: AtomicUsize::new(0),
            http_clients: AtomicUsize::new(0),
            snapshot_at: AtomicU64::new(0),
            share_requested: AtomicBool::new(false),
            raw_frames: AtomicU64::new(0),
            non_black: AtomicU64::new(0),
            last_frame: AtomicU64::new(0),
            last_non_black: AtomicU64::new(0),
            first_frame: AtomicU64::new(0),
            raw_layout: std::array::from_fn(|_| AtomicU64::new(0)),
            callback_us: AtomicU64::new(0),
            callback_max_us: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            hold_until: AtomicU64::new(0),
            arrival_ns: AtomicU64::new(0),
            intervals_ns: std::array::from_fn(|_| AtomicU64::new(0)),
            rejected_frames: AtomicU64::new(0),
            overwritten_frames: AtomicU64::new(0),
            origin: Instant::now(),
            width,
            height,
        }
    }
    fn reconfigure(&self) {
        let mut f = self.frames.lock().unwrap_or_else(|p| p.into_inner());
        f.generation += 1;
        f.share = None;
        self.share_requested.store(false, Ordering::Release);
        self.generation.store(f.generation, Ordering::Relaxed);
        self.last_non_black.store(0, Ordering::Relaxed);
        self.last_frame.store(0, Ordering::Relaxed);
        // Retain the immutable last decoded frame while rejecting encodes from
        // the old generation. Freshness counters still reflect the new source.
        self.hold_until.store(self.now() + 600, Ordering::Relaxed);
    }
    fn now(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64 + 1
    }
    fn demand(&self) -> bool {
        let request = self.snapshot_at.load(Ordering::Relaxed);
        self.active_clients.load(Ordering::Relaxed) > 0
            || self.share_requested.load(Ordering::Acquire)
            || (request > 0 && self.now().saturating_sub(request) < 2000)
    }
    fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        // Synchronize the predicate change with both condvars to avoid lost wakeups.
        {
            let _g = self.staging.lock().unwrap_or_else(|p| p.into_inner());
            self.raw_ready.notify_all();
        }
        {
            let _g = self.frames.lock().unwrap_or_else(|p| p.into_inner());
            self.jpeg_ready.notify_all();
        }
        // Let responsive viewers receive the final multipart boundary and FIN.
        // Only stalled/unfinished clients need forced cancellation. Closing every
        // socket immediately can reset an otherwise healthy browser image load.
        let grace = Instant::now() + SHUTDOWN_GRACE;
        while self.http_clients.load(Ordering::Acquire) > 0 && Instant::now() < grace {
            thread::sleep(Duration::from_millis(2));
        }
        self.cancel_stalled();
    }
    /// Cut off every client that can hold its worker up. A parked worker is left
    /// alone: on a busy PC it can take longer than the grace period to get a
    /// turn, but then it ends the stream properly and leaves by itself.
    fn cancel_stalled(&self) {
        let clients = self.clients.lock().unwrap_or_else(|p| p.into_inner());
        for client in clients.iter().filter_map(Weak::upgrade) {
            if !client.parked.load(Ordering::Acquire) {
                let _ = client.socket.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}
struct CallbackTimer<'a> {
    shared: &'a Shared,
    start: Instant,
}
impl Drop for CallbackTimer<'_> {
    fn drop(&mut self) {
        let us = self.start.elapsed().as_micros() as u64;
        self.shared.callback_us.fetch_add(us, Ordering::Relaxed);
        self.shared.callback_max_us.fetch_max(us, Ordering::Relaxed);
    }
}
struct Capture {
    shared: Arc<Shared>,
    format: ffi::video_format,
    width: usize,
    height: usize,
}
unsafe extern "C" fn activate_mix(_: *mut c_void, _: *mut ffi::video_data) {}
unsafe extern "C" fn capture(param: *mut c_void, raw: *mut ffi::video_data) {
    if param.is_null() || raw.is_null() {
        return;
    }
    let c = &*param.cast::<Capture>();
    let s = &c.shared;
    let _timer = CallbackTimer {
        shared: s,
        start: Instant::now(),
    };
    if s.stop.load(Ordering::Relaxed) {
        return;
    }
    let now = s.now();
    let frame_index = s.raw_frames.fetch_add(1, Ordering::Relaxed);
    let arrival = s.origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    let previous = s.arrival_ns.swap(arrival, Ordering::Relaxed);
    if previous > 0 && arrival > previous {
        s.intervals_ns[frame_index as usize % 120].store(arrival - previous, Ordering::Relaxed);
    }
    if frame_index == 0 {
        for i in 0..4 {
            s.raw_layout[i].store((*raw).linesize[i] as u64, Ordering::Relaxed);
        }
        s.raw_layout[4].store(
            (0..8).fold(0, |mask, i| {
                mask | ((!(*raw).data[i].is_null()) as u64) << i
            }),
            Ordering::Relaxed,
        );
    }
    let _ = s
        .first_frame
        .compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
    s.last_frame.store(now, Ordering::Relaxed);
    let non_black = ffi::video_frame_non_black(&*raw, c.format, c.width, c.height);
    if non_black {
        s.non_black.fetch_add(1, Ordering::Relaxed);
        s.last_non_black.store(now, Ordering::Relaxed);
    }
    if !s.demand() {
        return;
    }
    // The thumbnail atlas shares one bounded sampler. Full-rate publishing
    // would burn CPU and network bandwidth between canvas redraws.
    if s.cadence_ms > 0 {
        let last = s.sampled_at.load(Ordering::Relaxed);
        if last > 0 && now.saturating_sub(last) < s.cadence_ms {
            return;
        }
        s.sampled_at.store(now, Ordering::Relaxed);
    }
    // A bounded grace window avoids publishing transient black frames during
    // source reconfiguration. Intentional black remains visible after 600 ms.
    if !non_black
        && (now < s.hold_until.load(Ordering::Relaxed) || {
            let last = s.last_non_black.load(Ordering::Relaxed);
            last > 0 && now.saturating_sub(last) < 150
        })
    {
        return;
    }
    // Never block behind the encoder. One slot, overwritten when unconsumed.
    let Ok(mut slot) = s.staging.try_lock() else {
        s.overwritten_frames.fetch_add(1, Ordering::Relaxed);
        return;
    };
    if !ffi::video_frame_to_bgr_into(
        &*raw,
        c.format,
        c.width,
        c.height,
        s.width,
        s.height,
        &mut slot.rgb,
    ) {
        s.rejected_frames.fetch_add(1, Ordering::Relaxed);
        return;
    }
    slot.raw_seq = slot.raw_seq.wrapping_add(1);
    slot.generation = s.generation.load(Ordering::Relaxed);
    slot.non_black = non_black;
    slot.timestamp_ns = s.origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    s.raw_ready.notify_one();
}
fn encode(s: Arc<Shared>) {
    let mut rgb = vec![0; s.width * s.height * 3];
    // JPEG is typically 40-120 KiB, not a full uncompressed RGB frame.
    let mut scratch = Vec::with_capacity(192 * 1024);
    let mut small = Vec::new();
    let mut cached_generation = None;
    let mut last_publish = 0;
    let mut last_share_frame = None;
    let mut previous = 0;
    loop {
        let mut slot = s.staging.lock().unwrap_or_else(|p| p.into_inner());
        while slot.raw_seq == previous && !s.stop.load(Ordering::Acquire) {
            slot = s.raw_ready.wait(slot).unwrap_or_else(|p| p.into_inner());
        }
        if s.stop.load(Ordering::Acquire) {
            break;
        }
        s.overwritten_frames.fetch_add(
            slot.raw_seq.saturating_sub(previous).saturating_sub(1),
            Ordering::Relaxed,
        );
        previous = slot.raw_seq;
        let generation = slot.generation;
        let non_black = slot.non_black;
        let timestamp_ns = slot.timestamp_ns;
        // Compare the entire frame before reusing a JPEG. Sampling a few
        // pixels misses edits like a blinking cursor, a timer or a tally light.
        let same = cached_generation == Some(generation) && rgb == slot.rgb;
        if !same {
            cached_generation = None;
            last_share_frame = None;
            std::mem::swap(&mut rgb, &mut slot.rgb);
        }
        drop(slot);
        if !s.demand() {
            continue;
        }
        if s.share_requested.swap(false, Ordering::AcqRel) {
            if last_share_frame.is_none() {
                let mut bytes = Vec::with_capacity(96 * 1024);
                let to = fit([s.width as u32, s.height as u32], SHARED);
                if shrink(
                    &rgb,
                    [s.width, s.height],
                    to.map(|n| n as usize),
                    &mut small,
                ) && ffi::encode_preview_bgr_jpeg_into(
                    &small,
                    to[0] as u16,
                    to[1] as u16,
                    &mut bytes,
                )
                    .is_ok()
                    && (16..=512 * 1024).contains(&bytes.len())
                {
                    last_share_frame = Some(Arc::new(bytes));
                }
            }
            let mut f = s.frames.lock().unwrap_or_else(|p| p.into_inner());
            if f.generation == generation {
                f.share = last_share_frame
                    .as_ref()
                    .map(|jpeg| (s.now(), Arc::clone(jpeg)));
            }
        }
        if same {
            let mut f = s.frames.lock().unwrap_or_else(|p| p.into_inner());
            if f.generation == generation {
                f.repeated += 1;
                f.timestamp_ns = timestamp_ns;
                // Keep MJPEG viewers responsive on still images without
                // repeatedly compressing or transferring identical pictures.
                if s.now().saturating_sub(last_publish) >= 600 {
                    last_publish = s.now();
                    f.jpeg_seq = f.jpeg_seq.wrapping_add(1);
                    s.jpeg_ready.notify_all();
                }
            }
            continue;
        }
        // A peer alone needs only its compact frame. Do not encode a second,
        // full-resolution picture until a local monitor requests one.
        if s.active_clients.load(Ordering::Relaxed) == 0 {
            let last = s.snapshot_at.load(Ordering::Relaxed);
            if last == 0 || s.now().saturating_sub(last) > 2000 {
                continue;
            }
        }
        let start = Instant::now();
        let result =
            ffi::encode_monitor_bgr_jpeg_into(&rgb, s.width as u16, s.height as u16, &mut scratch);
        let elapsed = start.elapsed().as_micros() as u64;
        let mut f = s.frames.lock().unwrap_or_else(|p| p.into_inner());
        if result.is_err() {
            f.encode_errors += 1;
            continue;
        }
        if generation != f.generation {
            continue;
        }
        let index = f.encode_count % 120;
        f.encode_total = f.encode_total.saturating_sub(f.encode_us[index]) + elapsed;
        f.encode_us[index] = elapsed;
        f.encode_count += 1;
        cached_generation = Some(generation);
        last_publish = s.now();
        // Publish an immutable snapshot. Reclaim its buffer when no HTTP worker
        // holds it; otherwise the scratch fallback remains bounded by six clients.
        let old = std::mem::replace(&mut f.jpeg, Arc::new(std::mem::take(&mut scratch)));
        scratch = Arc::try_unwrap(old).unwrap_or_else(|_| Vec::with_capacity(128 * 1024));
        f.non_black = non_black;
        f.timestamp_ns = timestamp_ns.max(f.timestamp_ns.saturating_add(1));
        f.jpeg_seq = f.jpeg_seq.wrapping_add(1);
        s.jpeg_ready.notify_all();
    }
}
fn health(s: &Shared, url: &str) -> Value {
    let f = s.frames.lock().unwrap_or_else(|p| p.into_inner());
    let mut v = f.metadata.clone();
    if !v.is_object() {
        v = json!({});
    }
    let frames = s.raw_frames.load(Ordering::Relaxed);
    let first = s.first_frame.load(Ordering::Relaxed);
    let last = s.last_frame.load(Ordering::Relaxed);
    let nb = s.last_non_black.load(Ordering::Relaxed);
    let now = s.now();
    let mut intervals: Vec<_> = s
        .intervals_ns
        .iter()
        .map(|v| v.load(Ordering::Relaxed))
        .filter(|v| *v > 0)
        .collect();
    intervals.sort_unstable();
    v["frame_time_p99_ms"] = intervals
        .get((intervals.len() * 99).div_ceil(100).saturating_sub(1))
        .map(|v| json!(*v as f64 / 1_000_000.0))
        .unwrap_or(Value::Null);
    v["preview_width"] = json!(s.width);
    v["preview_height"] = json!(s.height);
    v["preview_url"] = json!(url);
    v["frame_url"] = json!(url.replace("/preview.mjpg", "/frame.jpg"));
    v["frames_rendered"] = json!(frames);
    v["non_black_frames"] = json!(s.non_black.load(Ordering::Relaxed));
    v["fps"] = json!(
        if frames > 1 && last >= first && last > 0 && now.saturating_sub(last) < 1000 {
            (frames - 1) as f64 * 1000. / last.saturating_sub(first).max(1) as f64
        } else {
            0.
        }
    );
    v["frame_age_ms"] = if last > 0 {
        json!(now.saturating_sub(last))
    } else {
        Value::Null
    };
    v["has_non_black_frame"] = json!(
        nb > 0 && now.saturating_sub(nb) < 6000 && last > 0 && now.saturating_sub(last) < 6000
    );
    v["avg_callback_us"] =
        json!(s.callback_us.load(Ordering::Relaxed) as f64 / frames.max(1) as f64);
    v["max_callback_us"] = json!(s.callback_max_us.load(Ordering::Relaxed));
    v["raw_layout"] = json!(s
        .raw_layout
        .iter()
        .map(|a| a.load(Ordering::Relaxed))
        .collect::<Vec<_>>());
    v["jpeg_seq"] = json!(f.jpeg_seq);
    v["encoded_frames"] = json!(f.encode_count);
    v["skip_static"] = json!(f.repeated);
    v["avg_encode_ms"] = json!(f.encode_total as f64 / f.encode_count.clamp(1, 120) as f64 / 1000.);
    let mut samples = f.encode_us;
    let n = f.encode_count.min(120);
    samples[..n].sort_unstable();
    v["p95_encode_ms"] = json!(if n > 0 {
        samples[(n * 95).div_ceil(100) - 1] as f64 / 1000.
    } else {
        0.
    });
    v["encode_errors"] = json!(f.encode_errors);
    v["frame_timestamp_ns"] = json!(f.timestamp_ns);
    v["timestamp_clock"] = json!("monotonic session clock");
    v["p99_encode_ms"] = json!(if n > 0 {
        samples[(n * 99).div_ceil(100) - 1] as f64 / 1000.
    } else {
        0.
    });
    v["preview_overwritten_frames"] = json!(s.overwritten_frames.load(Ordering::Relaxed));
    v["rejected_frames"] = json!(s.rejected_frames.load(Ordering::Relaxed));
    v["holding_last_frame"] =
        json!(now < s.hold_until.load(Ordering::Relaxed) && !f.jpeg.is_empty());
    v["active_clients"] = json!(s.active_clients.load(Ordering::Relaxed));
    if v["independent_view"] != true {
        super::phase4::decorate_camera_status(&mut v);
    }
    v
}
/// Forward the public preview health contract without replacing camera state.
pub(crate) fn append_health(status: &mut Value, health: &Value) {
    for key in [
        "preview_url",
        "frames_rendered",
        "non_black_frames",
        "has_non_black_frame",
        "fps",
        "frame_age_ms",
        "jpeg_seq",
        "encoded_frames",
        "preview_width",
        "preview_height",
        "skip_static",
        "avg_encode_ms",
        "p95_encode_ms",
        "encode_errors",
        "active_clients",
        "avg_callback_us",
        "max_callback_us",
        "raw_layout",
        "raw_format",
        "raw_width",
        "raw_height",
        "frame_url",
        "frame_time_p99_ms",
        "frame_timestamp_ns",
        "timestamp_clock",
        "p99_encode_ms",
        "preview_overwritten_frames",
        "rejected_frames",
        "holding_last_frame",
    ] {
        status[key] = health[key].clone();
    }
}
struct CountGuard<'a>(&'a AtomicUsize);
impl Drop for CountGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
fn configure(stream: &TcpStream) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
}
fn serve(stream: TcpStream, s: Arc<Shared>, url: String) {
    let client = Arc::new(Client {
        socket: stream,
        parked: AtomicBool::new(false),
    });
    {
        let mut clients = s.clients.lock().unwrap_or_else(|p| p.into_inner());
        if s.stop.load(Ordering::Acquire) {
            return;
        }
        clients.retain(|client| client.strong_count() > 0);
        clients.push(Arc::downgrade(&client));
    }
    let mut stream = &client.socket;
    configure(stream);
    let mut request = [0; 4096];
    let mut n = 0;
    while n < request.len() && !s.stop.load(Ordering::Acquire) {
        match stream.read(&mut request[n..]) {
            Ok(0) | Err(_) => return,
            Ok(count) => n += count,
        }
        if request[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    if s.stop.load(Ordering::Acquire) {
        return;
    }
    let request = String::from_utf8_lossy(&request[..n]);
    let port = stream.local_addr().map(|a| a.port()).unwrap_or(0);
    if let Err(status) = crate::security::validate_headers(&request, port, true) {
        let reason = if status == 413 {
            "Payload Too Large"
        } else if status == 400 {
            "Bad Request"
        } else {
            "Forbidden"
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    }
    let supplied = crate::security::header(&request, "x-studio-token")
        .ok()
        .flatten()
        .or_else(|| {
            request
                .lines()
                .next()?
                .split_whitespace()
                .nth(1)?
                .split_once('?')?
                .1
                .split('&')
                .find_map(|s| s.strip_prefix("token="))
        });
    if !supplied.is_some_and(|v| crate::security::token_equal(v, &s.token)) {
        let _ = stream.write_all(
            b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    }
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let path = parts
        .next()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default();
    let headers="Cache-Control: no-store\r\nCross-Origin-Resource-Policy: cross-origin\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n";
    if method == "GET" && path == "/health" {
        let body = health(&s, &url).to_string();
        let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
    } else if method == "GET" && path == "/frame.jpg" {
        s.snapshot_at.store(s.now(), Ordering::Relaxed);
        let mut f = s.frames.lock().unwrap_or_else(|p| p.into_inner());
        if f.jpeg.is_empty() {
            let (next, _) = s
                .jpeg_ready
                .wait_timeout_while(f, Duration::from_secs(1), |f| {
                    f.jpeg.is_empty() && !s.stop.load(Ordering::Acquire)
                })
                .unwrap_or_else(|p| p.into_inner());
            f = next;
        }
        let jpeg = f.jpeg.clone();
        drop(f);
        if jpeg.is_empty() {
            let _=write!(stream,"HTTP/1.1 503 Service Unavailable\r\n{headers}Retry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        } else {
            let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",jpeg.len()).and_then(|_|stream.write_all(&jpeg));
        }
    } else if method == "GET" && path == "/preview.mjpg" {
        s.active_clients.fetch_add(1, Ordering::AcqRel);
        let _active = CountGuard(&s.active_clients);
        if write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=frame\r\n{headers}Connection: close\r\n\r\n").is_err(){return;}
        client.parked.store(true, Ordering::Release);
        let mut previous = 0;
        while !s.stop.load(Ordering::Acquire) {
            let f = s.frames.lock().unwrap_or_else(|p| p.into_inner());
            let (f, _) = s
                .jpeg_ready
                .wait_timeout_while(f, Duration::from_secs(1), |f| {
                    (f.jpeg_seq == previous || f.jpeg.is_empty()) && !s.stop.load(Ordering::Acquire)
                })
                .unwrap_or_else(|p| p.into_inner());
            if s.stop.load(Ordering::Acquire) {
                break;
            }
            if f.jpeg_seq == previous || f.jpeg.is_empty() {
                drop(f);
                // Detect a disconnected viewer even when OBS has stopped producing.
                let mut b = [0];
                let _ = stream.set_nonblocking(true);
                let closed = match stream.peek(&mut b) {
                    Ok(0) => true,
                    Err(e) => e.kind() != std::io::ErrorKind::WouldBlock,
                    _ => false,
                };
                let _ = stream.set_nonblocking(false);
                if closed {
                    break;
                }
                continue;
            }
            previous = f.jpeg_seq;
            let jpeg = f.jpeg.clone();
            let non_black = f.non_black;
            // Still under the lock that shutdown takes after it sets `stop`: it
            // sees this worker leave its wait, or the check above saw `stop`.
            client.parked.store(false, Ordering::Release);
            drop(f);
            if write!(stream,"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nX-Frame-Seq: {previous}\r\nX-Non-Black: {non_black}\r\n\r\n",jpeg.len()).and_then(|_|stream.write_all(&jpeg)).and_then(|_|stream.write_all(b"\r\n")).is_err(){break;}
            client.parked.store(true, Ordering::Release);
        }
        // Nobody cuts off a parked worker, so it bounds its own last write.
        let _ = stream.set_write_timeout(Some(SHUTDOWN_GRACE));
        let _ = stream.write_all(b"--frame--\r\n");
        let _ = stream.shutdown(std::net::Shutdown::Write);
    } else {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
}
fn accept(listener: TcpListener, s: Arc<Shared>, url: String) {
    let mut clients: Vec<JoinHandle<()>> = vec![];
    while !s.stop.load(Ordering::Acquire) {
        let mut i = 0;
        while i < clients.len() {
            if clients[i].is_finished() {
                let _ = clients.swap_remove(i).join();
            } else {
                i += 1;
            }
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                configure(&stream);
                if s.http_clients.load(Ordering::Acquire) >= MAX_HTTP_CLIENTS {
                    let _=stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                s.http_clients.fetch_add(1, Ordering::AcqRel);
                let shared = s.clone();
                let url = url.clone();
                let worker = thread::Builder::new()
                    .name("preview-http".into())
                    .spawn(move || {
                        let _count = CountGuard(&shared.http_clients);
                        serve(stream, shared.clone(), url);
                    });
                match worker {
                    Ok(w) => clients.push(w),
                    Err(_) => {
                        // Failed spawn never leaves an occupied client slot.
                        s.http_clients.fetch_sub(1, Ordering::AcqRel);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(_) => break,
        }
    }
    for worker in clients {
        let _ = worker.join();
    }
}

pub struct PreviewServer {
    lib: Arc<ffi::ObsLibrary>,
    video: *mut ffi::video_t,
    capture: Box<Capture>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    encoder: Option<JoinHandle<()>>,
    mix_active: bool,
    connected: bool,
    pub url: String,
}
impl PreviewServer {
    fn start_video(
        lib: Arc<ffi::ObsLibrary>,
        metadata: Value,
        video: *mut ffi::video_t,
        program: bool,
    ) -> Result<Self, String> {
        if video.is_null() {
            return Err("Capture video is unavailable".into());
        }
        let info = unsafe {
            (lib.optional
                .video_output_get_info
                .ok_or("video info unavailable")?)(video)
        };
        if info.is_null() {
            return Err("Capture video info unavailable".into());
        }
        let connect = lib
            .optional
            .video_output_connect
            .ok_or("video_output_connect unavailable")?;
        let add = lib
            .optional
            .obs_add_raw_video_callback
            .ok_or("obs_add_raw_video_callback unavailable")?;
        // Resolve cleanup symbols before registering callbacks.
        lib.optional
            .video_output_disconnect
            .ok_or("video_output_disconnect unavailable")?;
        lib.optional
            .obs_remove_raw_video_callback
            .ok_or("obs_remove_raw_video_callback unavailable")?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let url = format!(
            "http://127.0.0.1:{}/preview.mjpg",
            listener.local_addr().map_err(|e| e.to_string())?.port()
        );
        let (w, h, format) = unsafe {
            (
                (*info).width as usize,
                (*info).height as usize,
                (*info).format,
            )
        };
        let scale = w.max(h).div_ceil(PW).max(w.min(h).div_ceil(PH)).max(1);
        let (dw, dh) = ((w / scale).max(1), (h / scale).max(1));
        // HDR/P010/I444 are valid program formats. For those formats only, ask
        // OBS for a bounded BGRA preview instead of silently producing no JPEG.
        let native = matches!(
            format,
            ffi::VIDEO_FORMAT_NV12
                | ffi::VIDEO_FORMAT_I420
                | ffi::VIDEO_FORMAT_BGRA
                | ffi::VIDEO_FORMAT_RGBA
                | ffi::VIDEO_FORMAT_YUY2
                | ffi::VIDEO_FORMAT_UYVY
        );
        let conversion = ffi::video_scale_info {
            format: ffi::VIDEO_FORMAT_BGRA,
            width: dw as u32,
            height: dh as u32,
            range: ffi::VIDEO_RANGE_FULL,
            colorspace: ffi::VIDEO_CS_709,
        };
        let mut metadata = metadata;
        metadata["raw_format"] = json!(format);
        metadata["raw_width"] = json!(w);
        metadata["raw_height"] = json!(h);
        let shared = Arc::new(Shared::new(metadata, dw, dh));
        let url = format!("{url}?token={}", shared.token);
        let mut server = Self {
            lib,
            video,
            capture: Box::new(Capture {
                shared: shared.clone(),
                format: if native {
                    format
                } else {
                    ffi::VIDEO_FORMAT_BGRA
                },
                width: if native { w } else { dw },
                height: if native { h } else { dh },
            }),
            shared: shared.clone(),
            worker: None,
            encoder: None,
            mix_active: false,
            connected: false,
            url: url.clone(),
        };
        let param = (&mut *server.capture as *mut Capture).cast();
        let s = shared.clone();
        server.encoder = Some(
            thread::Builder::new()
                .name("preview-jpeg".into())
                .spawn(move || encode(s))
                .map_err(|e| e.to_string())?,
        );
        // Subscribe in native format: OBS needs no extra BGRA scaler/converter.
        if !unsafe {
            connect(
                video,
                if native {
                    std::ptr::null()
                } else {
                    &conversion
                },
                Some(capture),
                param,
            )
        } {
            return Err("Capture video callback rejected".into());
        }
        server.connected = true;
        if program {
            unsafe {
                add(std::ptr::null(), Some(activate_mix), param);
            }
            server.mix_active = true;
        }
        server.worker = Some(
            thread::Builder::new()
                .name("preview-listener".into())
                .spawn(move || accept(listener, shared, url))
                .map_err(|e| e.to_string())?,
        );
        Ok(server)
    }
    pub fn status(&self) -> Value {
        health(&self.shared, &self.url)
    }
    /// Share only a recent low-bandwidth picture of the current generation.
    /// The next callback fulfills the request. The Studio owner never blocks.
    pub(super) fn program_snapshot(&self) -> Option<Arc<Vec<u8>>> {
        self.shared.share_requested.store(true, Ordering::Release);
        if self
            .frame_age()
            .is_none_or(|age| age > Duration::from_millis(1200))
        {
            return None;
        }
        let frame = self.shared.frames.try_lock().ok()?;
        let (when, jpeg) = frame.share.as_ref()?;
        (self.shared.now().saturating_sub(*when) <= 800).then(|| jpeg.clone())
    }
    pub fn frame_age(&self) -> Option<Duration> {
        let t = self.shared.last_frame.load(Ordering::Relaxed);
        (t > 0).then(|| Duration::from_millis(self.shared.now().saturating_sub(t)))
    }
    pub fn update(&self, metadata: Value) {
        self.shared
            .frames
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .metadata = metadata;
    }
    pub fn reset_camera(&self) {
        self.shared.reconfigure();
    }
    pub fn hold_frame(&self) {
        self.shared
            .hold_until
            .store(self.shared.now() + 600, Ordering::Relaxed);
    }
}

pub struct ProgramPreview {
    inner: ScenePreview,
    source: usize,
}
impl ProgramPreview {
    /// `place` is the number of dots the picture covers on the user's screen.
    pub fn start(
        lib: Arc<ffi::ObsLibrary>,
        metadata: Value,
        place: Option<[u32; 2]>,
    ) -> Result<Self, String> {
        let source = GridSource::program(&lib)?;
        let get_name = lib.optional.obs_source_get_name.ok_or("Program name unavailable")?;
        let name = unsafe { get_name(source.raw) };
        if name.is_null() {
            return Err("Program name unavailable".into());
        }
        let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned();
        drop(source);
        let inner = ScenePreview::start(lib, &name, place)?;
        let mut program = Self { inner, source: 0 };
        program.update(metadata);
        program.sync_output()?;
        Ok(program)
    }
    pub fn sync_output(&mut self) -> Result<(), String> {
        let source = GridSource::program(&self.inner.lib)?;
        if source.raw as usize != self.source {
            self.inner.select_source(source.raw)?;
            self.source = source.raw as usize;
            self.reset_camera();
        }
        Ok(())
    }
}
impl ProgramPreview {
    pub fn fits(&self, place: Option<[u32; 2]>) -> bool {
        self.inner.fits(place)
    }
}
impl std::ops::Deref for ProgramPreview {
    type Target = PreviewServer;
    fn deref(&self) -> &Self::Target {
        self.inner
            .server
            .as_ref()
            .expect("Initialized Program view")
    }
}

// A single, GPU-composited view for a whole page of cameras. Keep an
// independent reference for dimension checks even if a scene changes.
pub(super) struct CameraFeed {
    pub device: String,
    pub existing: Option<String>,
}
struct GridSource {
    raw: *mut ffi::obs_source_t,
    release: unsafe extern "C" fn(*mut ffi::obs_source_t),
}
impl GridSource {
    fn program(lib: &ffi::ObsLibrary) -> Result<Self, String> {
        let get = lib.optional.obs_get_output_source.ok_or("Program source unavailable")?;
        let raw = unsafe { get(0) };
        if raw.is_null() {
            return Err("Program source unavailable".into());
        }
        Ok(Self { raw, release: lib.obs_source_release })
    }
}
impl Drop for GridSource {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { (self.release)(self.raw) };
        }
    }
}
fn coordinates(x: f32, y: f32) -> ffi::vec2 {
    let mut value: ffi::vec2 = unsafe { std::mem::zeroed() };
    // The ABI tests guarantee this C union contains exactly two floats.
    unsafe {
        std::ptr::copy_nonoverlapping(
            [x, y].as_ptr(),
            (&mut value as *mut ffi::vec2).cast::<f32>(),
            2,
        )
    };
    value
}
/// One picture of a grid, exactly as large as it is shown when that is known.
fn tile_size(cols: u32, rows: u32, place: Option<[u32; 2]>) -> (u32, u32) {
    let Some(place) = place else {
        let unit = (120 / cols).min(120 / rows) & !1;
        return (16 * unit, 9 * unit);
    };
    let [w, h] = place.map(f64::from);
    let least = (64. / w).max(64. / h).max(1.);
    let [w, h] = [w * least, h * least];
    let factor = (PW as f64 / cols as f64 / w)
        .min(PH as f64 / rows as f64 / h)
        .min(1.);
    let size = even([w * factor, h * factor]);
    (
        size[0].min((PW as u32 / cols) & !3),
        size[1].min((PH as u32 / rows) & !1),
    )
}
fn grid_size(n: usize) -> (u32, u32) {
    match n {
        0 | 1 => (1, 1),
        2 => (2, 1),
        3 | 4 => (2, 2),
        5 | 6 => (3, 2),
        7..=9 => (3, 3),
        10..=12 => (4, 3),
        _ => (4, 4),
    }
}

/// A view that something newer has replaced. Its viewers get their proper end on
/// a thread of their own, so that a scene change does not wait for them. The
/// view itself is closed by the owner thread, as every other one.
pub struct Retired {
    _view: ScenePreview,
    goodbye: Option<JoinHandle<()>>,
}
impl Retired {
    /// Nobody looks any more, so closing takes only a moment.
    pub fn ready(&self) -> bool {
        let Some(goodbye) = &self.goodbye else {
            // If a thread could not be started, fall back to normal cleanup.
            return true;
        };
        goodbye.is_finished() && self._view.server.as_ref().is_none_or(|server| {
            server.encoder.as_ref().is_none_or(JoinHandle::is_finished)
                && server.worker.as_ref().is_none_or(JoinHandle::is_finished)
        })
    }
}
impl ProgramPreview {
    pub fn retire(self) -> Retired {
        self.inner.retire()
    }
}

/// An independent Capture view, retained and destroyed on the Capture owner thread.
pub struct ScenePreview {
    activation: *mut ffi::obs_output_t,
    server: Option<PreviewServer>,
    lib: Arc<ffi::ObsLibrary>,
    view: *mut ffi::obs_view_t,
    name: String,
    added: bool,
    scaled_scene: *mut ffi::obs_scene_t,
    // Only compared for identity. The private scene owns the reference.
    scaled_source: *mut ffi::obs_source_t,
    /// Draws a scene straight into the monitor. The same one stays for every
    /// cut: a new one knows its size only after the next frame.
    direct: Option<GridSource>,
    grid: Vec<GridSource>,
    scale: [f32; 2],
    canvas: [u32; 2],
    size: [u32; 2],
}
impl ScenePreview {
    pub fn retire(self) -> Retired {
        let goodbye = self.server.as_ref().and_then(|server| {
            let shared = server.shared.clone();
            thread::Builder::new()
                .name("preview-goodbye".into())
                .spawn(move || shared.shutdown())
                .ok()
        });
        Retired { _view: self, goodbye }
    }
    /// Whether the picture already has the right size for this place.
    pub fn fits(&self, place: Option<[u32; 2]>) -> bool {
        shown(self.canvas, place) == self.size
    }
    pub fn hold_frame(&self) {
        if let Some(server) = &self.server {
            server.hold_frame();
        }
    }
    pub fn start(
        lib: Arc<ffi::ObsLibrary>,
        name: &str,
        place: Option<[u32; 2]>,
    ) -> Result<Self, String> {
        Self::build(lib, name, &[], place)
    }
    pub(super) fn start_grid(
        lib: Arc<ffi::ObsLibrary>,
        feeds: &[CameraFeed],
    ) -> Result<Self, String> {
        if !(1..=9).contains(&feeds.len()) {
            return Err("Choose one to nine cameras for a page.".into());
        }
        Self::build(lib, "Camera multiview", feeds, None)
    }
    pub(super) fn start_board(
        lib: Arc<ffi::ObsLibrary>,
        names: Vec<String>,
        tile: Option<[u32; 2]>,
    ) -> Result<Self, String> {
        if !(1..=16).contains(&names.len()) {
            return Err("One to sixteen preview tiles are supported.".into());
        }
        let feeds = names
            .into_iter()
            .map(|existing| CameraFeed {
                device: String::new(),
                existing: Some(existing),
            })
            .collect::<Vec<_>>();
        Self::build(lib, "Scene canvas", &feeds, tile)
    }
    /// `place` is the size of one picture on the screen, in its real dots.
    fn build(
        lib: Arc<ffi::ObsLibrary>,
        name: &str,
        feeds: &[CameraFeed],
        place: Option<[u32; 2]>,
    ) -> Result<Self, String> {
        let create = lib
            .optional
            .obs_view_create
            .ok_or("Capture views unavailable")?;
        lib.optional
            .obs_view_destroy
            .ok_or("Capture view cleanup unavailable")?;
        lib.optional
            .obs_view_remove
            .ok_or("Capture view cleanup unavailable")?;
        let mut preview = Self {
            activation: std::ptr::null_mut(),
            server: None,
            view: unsafe { create() },
            lib,
            name: String::new(),
            added: false,
            scaled_scene: std::ptr::null_mut(),
            scaled_source: std::ptr::null_mut(),
            direct: None,
            grid: Vec::new(),
            scale: [1., 1.],
            canvas: [0; 2],
            size: [0; 2],
        };
        if preview.view.is_null() {
            return Err("Capture preview view allocation failed".into());
        }
        // Scale on the GPU before readback. The program itself stays as it
        // is; only monitor views use this bounded mix.
        let mut info: ffi::obs_video_info = unsafe { std::mem::zeroed() };
        if !unsafe {
            (preview
                .lib
                .optional
                .obs_get_video_info
                .ok_or("Video configuration unavailable")?)(&mut info)
        } {
            return Err("Video configuration unavailable".into());
        }
        // Match the full frame up to the monitor budget, including portrait
        // and ultrawide productions. Do not change the main OBS output.
        preview.canvas = [info.base_width, info.base_height];
        let [width, height] = drawn(preview.canvas);
        preview.size = shown(preview.canvas, place);
        info.output_format = ffi::VIDEO_FORMAT_BGRA;
        info.gpu_conversion = false;
        info.colorspace = ffi::VIDEO_CS_709;
        info.range = ffi::VIDEO_RANGE_FULL;
        preview.scale = [
            width as f32 / info.base_width as f32,
            height as f32 / info.base_height as f32,
        ];
        info.base_width = width;
        info.base_height = height;
        info.output_width = preview.size[0];
        info.output_height = preview.size[1];
        // Every dot counts when the picture gets smaller. The usual filter
        // skips some, and small letters fall apart. Under half of the size the
        // engine takes a filter of its own that averages, too.
        info.scale_type = ffi::OBS_SCALE_AREA;
        if feeds.is_empty() {
            preview.select(name)?;
        } else {
            let (cols, rows) = grid_size(feeds.len());
            let tile = tile_size(cols, rows, place);
            info.base_width = cols * tile.0;
            info.base_height = rows * tile.1;
            info.output_width = info.base_width;
            info.output_height = info.base_height;
            preview.name = name.into();
            preview.add_grid(feeds, cols, tile)?;
        }
        let video = unsafe {
            (preview
                .lib
                .optional
                .obs_view_add2
                .ok_or("Scaled Capture views unavailable")?)(preview.view, &mut info)
        };
        if video.is_null() {
            return Err("Capture preview video unavailable".into());
        }
        preview.added = true;
        // video_output_connect alone does not activate an OBS mix. A private
        // raw-only output asks OBS to render this view without encoding or IO.
        register_view_output(preview.lib.clone())?;
        preview.activation = unsafe {
            (preview.lib.obs_output_create)(
                c"logiccut_preview_raw".as_ptr(),
                c"LogicCut preview activation".as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if preview.activation.is_null() {
            return Err("Preview activation allocation failed".into());
        }
        unsafe {
            (preview
                .lib
                .optional
                .obs_output_set_media
                .ok_or("Preview media binding unavailable")?)(
                preview.activation,
                video,
                std::ptr::null_mut(),
            );
        }
        if !unsafe { (preview.lib.obs_output_start)(preview.activation) } {
            return Err("Preview mix activation failed".into());
        }
        preview.server = Some(PreviewServer::start_video(
            preview.lib.clone(),
            json!({"scene":name,"independent_view":true,"monitor_cadence_ms":if !feeds.is_empty() && name=="Scene canvas"{75}else{0}}),
            video,
            false,
        )?);
        Ok(preview)
    }
    fn add_grid(
        &mut self,
        feeds: &[CameraFeed],
        cols: u32,
        tile: (u32, u32),
    ) -> Result<(), String> {
        let lib = &self.lib;
        let create = lib
            .optional
            .obs_scene_create_private
            .ok_or("Multiview unavailable")?;
        let new = lib
            .optional
            .obs_source_create_private
            .ok_or("Camera previews unavailable")?;
        let get = lib
            .optional
            .obs_get_source_by_name
            .ok_or("Camera lookup unavailable")?;
        let show = lib
            .optional
            .obs_view_set_source
            .ok_or("Multiview output unavailable")?;
        let align = lib
            .optional
            .obs_sceneitem_set_alignment
            .ok_or("Camera layout unavailable")?;
        self.scaled_scene = unsafe { create(c"LogicCut camera grid".as_ptr()) };
        if self.scaled_scene.is_null() {
            return Err("Could not open multiview".into());
        }
        for (slot, feed) in feeds.iter().enumerate() {
            // Reuse scene cameras. Opening two DirectShow handles to the
            // same webcam can make both feeds black with exclusive drivers.
            let raw = if let Some(name) = &feed.existing {
                let key =
                    std::ffi::CString::new(name.as_str()).map_err(|_| "Invalid camera name")?;
                unsafe { get(key.as_ptr()) }
            } else {
                let settings=std::ffi::CString::new(json!({"video_device_id":feed.device,
                    "res_type":0,"deactivate_when_not_showing":true,"use_custom_audio_device":false}).to_string()).unwrap();
                let data = unsafe { (lib.obs_data_create_from_json)(settings.as_ptr()) };
                if data.is_null() {
                    return Err("Could not prepare this camera".into());
                }
                let source = unsafe {
                    new(
                        c"dshow_input".as_ptr(),
                        c"LogicCut camera preview".as_ptr(),
                        data,
                    )
                };
                unsafe { (lib.obs_data_release)(data) };
                if !source.is_null() {
                    unsafe { (lib.obs_source_set_audio_mixers)(source, 0) };
                }
                source
            };
            self.grid.push(GridSource {
                raw,
                release: lib.obs_source_release,
            });
            if raw.is_null() {
                continue;
            }
            let item = unsafe { (lib.obs_scene_add)(self.scaled_scene, raw) };
            if item.is_null() {
                return Err("Could not attach camera preview".into());
            }
            let (width, height) = (tile.0 as f32, tile.1 as f32);
            let x = (slot as u32 % cols) as f32 + 0.5;
            let y = (slot as u32 / cols) as f32 + 0.5;
            unsafe {
                align(item, 0);
                if let Some(filter) = lib.optional.obs_sceneitem_set_scale_filter {
                    filter(item, ffi::OBS_SCALE_AREA);
                }
                (lib.obs_sceneitem_set_bounds_type)(
                    item,
                    ffi::OBS_BOUNDS_SCALE_INNER as ffi::obs_bounds_type,
                );
                (lib.obs_sceneitem_set_bounds)(item, &coordinates(width, height));
                (lib.obs_sceneitem_set_pos)(item, &coordinates(x * width, y * height));
            }
        }
        unsafe { show(self.view, 0, (lib.obs_scene_get_source)(self.scaled_scene)) };
        Ok(())
    }
    pub(super) fn grid_status(&self) -> Value {
        let (cols, rows) = grid_size(self.grid.len());
        let sources = self
            .grid
            .iter()
            .map(|s| {
                if s.raw.is_null() {
                    return json!({"error":"Cannot open device"});
                }
                let width = self
                    .lib
                    .optional
                    .obs_source_get_width
                    .map(|f| unsafe { f(s.raw) })
                    .unwrap_or(0);
                let height = self
                    .lib
                    .optional
                    .obs_source_get_height
                    .map(|f| unsafe { f(s.raw) })
                    .unwrap_or(0);
                json!({"width":width,"height":height})
            })
            .collect::<Vec<_>>();
        let status = self.status();
        json!({"columns":cols,"rows":rows,"slots":sources,"preview_url":status["preview_url"]})
    }
    pub fn select(&mut self, name: &str) -> Result<(), String> {
        if self.name == name {
            return Ok(());
        }
        let get = self
            .lib
            .optional
            .obs_get_source_by_name
            .ok_or("Capture scene lookup unavailable")?;
        let name_c = std::ffi::CString::new(name).map_err(|_| "Invalid preview scene")?;
        let source = unsafe { get(name_c.as_ptr()) };
        if source.is_null() {
            return Err("Preview scene is unavailable".into());
        }
        let result = self.select_source(source);
        unsafe {
            (self.lib.obs_source_release)(source);
        }
        result?;
        self.name = name.into();
        if let Some(server) = &self.server {
            server.reset_camera();
        }
        Ok(())
    }
    /// Puts a scene behind the private transition. False when it is not a
    /// scene, or when the engine has no transitions.
    fn through(&mut self, source: *mut ffi::obs_source_t) -> bool {
        let (Some(new), Some(set), Some(active)) = (
            self.lib.optional.obs_source_create_private,
            self.lib.optional.obs_transition_set,
            self.lib.optional.obs_transition_get_active_source,
        ) else {
            return false;
        };
        let id = unsafe { (self.lib.obs_source_get_id)(source) };
        if id.is_null() || unsafe { std::ffi::CStr::from_ptr(id) } != c"scene" {
            return false;
        }
        let release = self.lib.obs_source_release;
        let direct = self.direct.get_or_insert_with(|| GridSource {
            raw: unsafe {
                new(
                    c"cut_transition".as_ptr(),
                    c"LogicCut monitor".as_ptr(),
                    std::ptr::null_mut(),
                )
            },
            release,
        });
        if direct.raw.is_null() {
            return false;
        }
        unsafe { set(direct.raw, source) };
        let held = GridSource {
            raw: unsafe { active(direct.raw) },
            release,
        };
        held.raw == source
    }
    fn select_source(&mut self, source: *mut ffi::obs_source_t) -> Result<(), String> {
        let create = self
            .lib
            .optional
            .obs_scene_create_private
            .ok_or("Private preview scenes unavailable")?;
        let set = self
            .lib
            .optional
            .obs_view_set_source
            .ok_or("Preview selection unavailable")?;
        // A scene inside a scene is first drawn at its own size and only then
        // enlarged. Behind a transition it is drawn at full size.
        let through = self.through(source);
        let shown = match &self.direct {
            Some(direct) if through => direct.raw,
            _ => source,
        };
        if shown == self.scaled_source {
            return Ok(());
        }
        // Build the replacement off screen. If either allocation fails, the
        // old, complete picture remains visible and a retry is still possible.
        unsafe {
            let next = create(c"LogicCut monitor canvas".as_ptr());
            if next.is_null() {
                return Err("Monitor canvas allocation failed".into());
            }
            let item = (self.lib.obs_scene_add)(next, shown);
            if item.is_null() {
                (self.lib.obs_scene_release)(next);
                return Err("Monitor source unavailable".into());
            }
            let mut scale: ffi::vec2 = std::mem::zeroed();
            std::ptr::copy_nonoverlapping(
                self.scale.as_ptr(),
                (&mut scale as *mut ffi::vec2).cast::<f32>(),
                2,
            );
            (self.lib.obs_sceneitem_set_scale)(item, &scale);
            set(self.view, 0, (self.lib.obs_scene_get_source)(next));
            let before = std::mem::replace(&mut self.scaled_scene, next);
            self.scaled_source = shown;
            if !before.is_null() {
                (self.lib.obs_scene_release)(before);
            }
        }
        if !through {
            self.direct = None;
        }
        Ok(())
    }
    pub fn status(&self) -> Value {
        let mut value = self
            .server
            .as_ref()
            .map(|s| s.status())
            .unwrap_or(json!({}));
        value["scene"] = json!(self.name);
        value["independent_view"] = json!(true);
        value
    }
}
impl Drop for ScenePreview {
    fn drop(&mut self) {
        self.server.take();
        unsafe {
            if !self.activation.is_null() {
                (self.lib.obs_output_force_stop)(self.activation);
                (self.lib.obs_output_release)(self.activation);
                (self.lib.obs_wait_for_destroy_queue)();
            }
            if self.added {
                if let Some(remove) = self.lib.optional.obs_view_remove {
                    remove(self.view);
                }
            }
            if !self.view.is_null() {
                if let Some(destroy) = self.lib.optional.obs_view_destroy {
                    destroy(self.view);
                }
            }
            if !self.scaled_scene.is_null() {
                (self.lib.obs_scene_release)(self.scaled_scene);
                self.direct = None;
                self.grid.clear();
                (self.lib.obs_wait_for_destroy_queue)();
            }
        }
    }
}

static VIEW_LIBRARY: Mutex<Weak<ffi::ObsLibrary>> = Mutex::new(Weak::new());
struct ViewOutput {
    lib: Arc<ffi::ObsLibrary>,
    output: *mut ffi::obs_output_t,
}
unsafe extern "C" fn view_name(_: *mut c_void) -> *const std::ffi::c_char {
    c"LogicCut private raw preview".as_ptr()
}
unsafe extern "C" fn view_create(
    _: *mut ffi::obs_data_t,
    output: *mut ffi::obs_output_t,
) -> *mut c_void {
    match VIEW_LIBRARY.lock().ok().and_then(|v| v.upgrade()) {
        Some(lib) => Box::into_raw(Box::new(ViewOutput { lib, output })).cast(),
        None => std::ptr::null_mut(),
    }
}
unsafe extern "C" fn view_destroy(data: *mut c_void) {
    if !data.is_null() {
        drop(Box::from_raw(data.cast::<ViewOutput>()));
    }
}
unsafe extern "C" fn view_start(data: *mut c_void) -> bool {
    let view = &*data.cast::<ViewOutput>();
    (view.lib.optional.obs_output_begin_data_capture.unwrap())(view.output, 0)
}
unsafe extern "C" fn view_stop(data: *mut c_void, _: u64) {
    let view = &*data.cast::<ViewOutput>();
    (view.lib.optional.obs_output_end_data_capture.unwrap())(view.output);
}
fn register_view_output(lib: Arc<ffi::ObsLibrary>) -> Result<(), String> {
    lib.optional
        .obs_output_begin_data_capture
        .ok_or("Raw output capture unavailable")?;
    lib.optional
        .obs_output_end_data_capture
        .ok_or("Raw output cleanup unavailable")?;
    *VIEW_LIBRARY
        .lock()
        .map_err(|_| "Preview registry unavailable")? = Arc::downgrade(&lib);
    let enumerate = lib
        .optional
        .obs_enum_output_types
        .ok_or("Output inventory unavailable")?;
    let mut index = 0;
    loop {
        let mut id = std::ptr::null();
        if !unsafe { enumerate(index, &mut id) } {
            break;
        }
        if !id.is_null()
            && unsafe { std::ffi::CStr::from_ptr(id) }.to_bytes() == b"logiccut_preview_raw"
        {
            return Ok(());
        }
        index += 1;
    }
    let mut info: ffi::obs_output_info = unsafe { std::mem::zeroed() };
    info.id = c"logiccut_preview_raw".as_ptr();
    info.flags = ffi::OBS_OUTPUT_VIDEO;
    info.get_name = Some(view_name);
    info.create = Some(view_create);
    info.destroy = Some(view_destroy);
    info.start = Some(view_start);
    info.stop = Some(view_stop);
    info.raw_video = Some(activate_mix);
    unsafe {
        (lib.optional
            .obs_register_output_s
            .ok_or("Output registration unavailable")?)(&info, std::mem::size_of_val(&info));
    }
    Ok(())
}
impl Drop for PreviewServer {
    fn drop(&mut self) {
        self.shared.shutdown();
        let param = (&mut *self.capture as *mut Capture).cast();
        if self.mix_active {
            if let Some(remove) = self.lib.optional.obs_remove_raw_video_callback {
                unsafe {
                    remove(Some(activate_mix), param);
                }
            }
        }
        if self.connected {
            if let Some(disconnect) = self.lib.optional.video_output_disconnect {
                unsafe {
                    disconnect(self.video, Some(capture), param);
                }
            }
        }
        if let Some(w) = self.encoder.take() {
            let _ = w.join();
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    thread_local! {static ALLOCS:Cell<Option<usize>>=const{Cell::new(None)};}
    struct CountingAllocator;
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            ALLOCS.with(|c| {
                if let Some(n) = c.get() {
                    c.set(Some(n + 1));
                }
            });
            System.alloc(l)
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            System.dealloc(p, l)
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            ALLOCS.with(|c| {
                if let Some(n) = c.get() {
                    c.set(Some(n + 1));
                }
            });
            System.realloc(p, l, n)
        }
    }
    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    /// Only a real hang lasts this long. A busy PC can keep a thread waiting for
    /// seconds, so these tests wait for what must happen, not for how soon.
    const HANG: Duration = Duration::from_secs(60);
    fn wait_until(problem: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < HANG, "{problem}");
            thread::sleep(Duration::from_millis(5));
        }
    }
    fn finish(worker: JoinHandle<()>, problem: &str) {
        wait_until(problem, || worker.is_finished());
        worker.join().unwrap();
    }
    /// Connect and send a whole request. Do this before the server accepts: it
    /// drops a request that takes over a second, and on a busy PC a test can be
    /// paused for longer than that between connecting and sending.
    fn open(address: std::net::SocketAddr, target: &str, headers: &str) -> TcpStream {
        let mut client = TcpStream::connect(address).unwrap();
        client.set_read_timeout(Some(HANG)).unwrap();
        client
            .write_all(
                format!("GET {target} HTTP/1.1\r\nHost: {address}\r\n{headers}\r\n").as_bytes(),
            )
            .unwrap();
        client
    }
    fn read_through(client: &mut TcpStream, end: &[u8]) -> Vec<u8> {
        let mut received = Vec::new();
        while !received.ends_with(end) {
            let mut byte = [0];
            client.read_exact(&mut byte).unwrap();
            received.push(byte[0]);
        }
        received
    }
    fn parked(s: &Shared) -> usize {
        let clients = s.clients.lock().unwrap();
        clients
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|client| client.parked.load(Ordering::Acquire))
            .count()
    }
    fn publish(s: &Shared, jpeg: Vec<u8>) {
        let mut frame = s.frames.lock().unwrap();
        frame.jpeg = Arc::new(jpeg);
        frame.jpeg_seq += 1;
        s.jpeg_ready.notify_all();
    }
    /// A running server with one viewer that has read the reply header.
    fn one_viewer() -> (Arc<Shared>, TcpStream, JoinHandle<()>) {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let mut viewer = open(address, &format!("/preview.mjpg?token={}", s.token), "");
        let shared = s.clone();
        let server = thread::spawn(move || accept(listener, shared, "unused".into()));
        read_through(&mut viewer, b"\r\n\r\n");
        (s, viewer, server)
    }
    /// Sends one letter at a time and never finishes. Ends when it is cut off.
    fn drip(address: std::net::SocketAddr) -> JoinHandle<()> {
        let mut client = TcpStream::connect(address).unwrap();
        thread::spawn(move || {
            while client.write_all(b"G").is_ok() {
                thread::sleep(Duration::from_millis(20));
            }
        })
    }
    #[test]
    fn the_monitor_picture_has_exactly_the_dots_it_is_shown_on() {
        let hd = [1920, 1080];
        // A whole screen of the user is drawn dot for dot.
        assert_eq!(drawn(hd), [2560, 1440]);
        assert_eq!(drawn([1080, 1920]), [1440, 2560]);
        assert_eq!(drawn([3840, 2160]), [3840, 2160]);
        for place in [[1500, 844], [1640, 922], [2048, 1152], [800, 450], [2560, 1440]] {
            assert_eq!(shown(hd, Some(place)), place);
        }
        assert_eq!(shown([1080, 1920], Some([608, 1080])), [608, 1080]);
        // A place of another shape holds the whole picture.
        assert_eq!(shown(hd, Some([1500, 1200])), [1500, 844]);
        assert_eq!(shown(hd, Some([1600, 1500])), [1600, 900]);
        assert_eq!(shown(hd, Some([3000, 900])), [1600, 900]);
        assert_eq!(shown(hd, Some([2562, 1439])), [2560, 1440]);
        // A guest never gets less than before, however small the owner's own
        // picture is. A larger one stays as it is.
        assert_eq!(shown(hd, Some(for_guest([400, 225]))), [960, 540]);
        assert_eq!(shown([1080, 1920], Some(for_guest([126, 224]))), [540, 960]);
        for place in [[1500, 844], [2560, 1440]] {
            assert_eq!(shown(hd, Some(for_guest(place))), place);
        }
        // Never larger than what is drawn, never too small to read back.
        assert_eq!(shown(hd, Some([5120, 2880])), [2560, 1440]);
        assert_eq!(shown([3840, 2160], Some([3840, 2160])), [2560, 1440]);
        assert!(shown(hd, Some([1, 1]))[1] >= 88);
        // Nobody said how large: as before.
        assert_eq!(shown(hd, None), [1920, 1080]);
        assert_eq!(shown([1080, 1920], None), [1080, 1920]);
        assert_eq!(shown([1280, 720], None), [1280, 720]);
        assert_eq!(place(&json!([1500, 844])), Some([1500, 844]));
        for wrong in [json!(null), json!([1500]), json!([0, 0]), json!([-4, 90]), json!([99999, 9])] {
            assert_eq!(place(&wrong), None);
        }
        assert_eq!(tile_size(2, 2, None), (960, 540));
        assert_eq!(tile_size(4, 4, None), (480, 270));
        assert_eq!(tile_size(2, 2, Some([704, 396])), (704, 396));
        assert_eq!(tile_size(2, 2, Some([1900, 1068])), (1280, 720));
        // A very small tile grows on both sides, so that it keeps its shape.
        assert_eq!(tile_size(4, 4, Some([100, 56])), (116, 64));
        assert_eq!(tile_size(4, 4, Some([40, 22])), (116, 64));
    }
    #[test]
    fn a_collaborators_picture_is_averaged_to_its_small_size() {
        assert_eq!(fit([1920, 1080], SHARED), [960, 540]);
        assert_eq!(fit([1080, 1920], SHARED), [540, 960]);
        assert_eq!(fit([640, 360], SHARED), [640, 360]);
        let mut out = Vec::new();
        // Stripes of one dot become an even gray, not one of the two colors.
        let stripes: Vec<u8> = (0..30 * 20).flat_map(|n| [if n % 30 % 2 == 0 { 0 } else { 200 }; 3]).collect();
        assert!(shrink(&stripes, [30, 20], [15, 10], &mut out));
        assert!(out.len() == 15 * 10 * 3 && out.iter().all(|&v| v == 100));
        assert!(shrink(&stripes, [30, 20], [10, 7], &mut out));
        assert!(out.len() == 10 * 7 * 3 && out.iter().all(|v| (60..=140).contains(v)));
        assert!(!shrink(&stripes, [30, 20], [31, 20], &mut out));
        assert!(!shrink(&stripes, [31, 20], [10, 10], &mut out));
    }
    #[test]
    fn source_reconfiguration_retains_picture_but_resets_freshness() {
        let s = Shared::new(json!({"independent_view":true}), 16, 16);
        let jpeg = Arc::new(vec![255, 216, 255, 217]);
        s.frames.lock().unwrap().jpeg = jpeg.clone();
        s.last_non_black.store(1, Ordering::Relaxed);
        s.reconfigure();
        assert!(Arc::ptr_eq(&s.frames.lock().unwrap().jpeg, &jpeg));
        assert_eq!(s.generation.load(Ordering::Relaxed), 1);
        assert_eq!(s.last_non_black.load(Ordering::Relaxed), 0);
        assert!(s.hold_until.load(Ordering::Relaxed) > 600);
        s.hold_until.store(u64::MAX, Ordering::Relaxed);
        let result = health(&s, "http://127.0.0.1:1/preview.mjpg");
        assert_eq!(result["has_non_black_frame"], false);
        assert_eq!(result["holding_last_frame"], true);
    }

    #[test]
    fn public_state_forwards_measured_pacing_and_pressure_metrics() {
        let s = Shared::new(json!({"independent_view":true}), 16, 16);
        {
            let mut frames = s.frames.lock().unwrap();
            frames.encode_us.fill(5000);
            frames.encode_count = 120;
            frames.encode_total = 600000;
            frames.timestamp_ns = 42;
        }
        s.intervals_ns[0].store(33_000_000, Ordering::Relaxed);
        s.overwritten_frames.store(7, Ordering::Relaxed);
        s.rejected_frames.store(3, Ordering::Relaxed);
        let mut status = json!({"active_camera":{"name":"retained"}});
        append_health(&mut status, &health(&s, "http://127.0.0.1:1/preview.mjpg"));
        assert_eq!(status["frame_time_p99_ms"], 33.0);
        assert_eq!(status["p99_encode_ms"], 5.0);
        assert_eq!(status["frame_timestamp_ns"], 42);
        assert_eq!(status["timestamp_clock"], "monotonic session clock");
        assert_eq!(status["preview_overwritten_frames"], 7);
        assert_eq!(status["rejected_frames"], 3);
        assert_eq!(status["holding_last_frame"], false);
        assert_eq!(status["active_camera"]["name"], "retained");
    }

    #[test]
    fn reset_frame_counters_do_not_report_a_false_fps_spike() {
        let s = Shared::new(json!({"independent_view":true}), 16, 16);
        s.raw_frames.store(300, Ordering::Relaxed);
        s.first_frame.store(1, Ordering::Relaxed);
        s.last_frame.store(0, Ordering::Relaxed);
        assert_eq!(health(&s, "http://127.0.0.1:1/preview.mjpg")["fps"], 0.0);
    }

    #[test]
    fn independent_scene_health_does_not_require_a_camera_source() {
        let s = Shared::new(json!({"independent_view":true}), 16, 16);
        s.raw_frames.store(10, Ordering::Relaxed);
        s.last_frame.store(u64::MAX, Ordering::Relaxed);
        s.last_non_black.store(u64::MAX, Ordering::Relaxed);
        let result = health(&s, "http://127.0.0.1:1/preview.mjpg");
        assert_eq!(result["has_non_black_frame"], true);
    }
    #[test]
    fn callback_is_idle_without_allocating_and_latest_slot_overwrites() {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        let mut c = Capture {
            shared: s.clone(),
            format: ffi::VIDEO_FORMAT_BGRA,
            width: 32,
            height: 32,
        };
        let mut data = vec![180; 32 * 32 * 4];
        let mut raw: ffi::video_data = unsafe { std::mem::zeroed() };
        raw.data[0] = data.as_mut_ptr();
        raw.linesize[0] = 128;
        let param = (&mut c as *mut Capture).cast();
        let p = s.staging.lock().unwrap().rgb.as_ptr();
        ALLOCS.with(|c| c.set(Some(0)));
        for _ in 0..10 {
            unsafe {
                capture(param, &mut raw);
            }
        }
        let idle_allocs = ALLOCS.with(|c| c.replace(None).unwrap());
        assert_eq!(idle_allocs, 0);
        assert_eq!(s.raw_frames.load(Ordering::Relaxed), 10);
        assert_eq!(s.staging.lock().unwrap().raw_seq, 0);
        s.active_clients.store(1, Ordering::Relaxed);
        ALLOCS.with(|c| c.set(Some(0)));
        for _ in 0..5 {
            unsafe {
                capture(param, &mut raw);
            }
        }
        let active_allocs = ALLOCS.with(|c| c.replace(None).unwrap());
        assert_eq!(active_allocs, 0);
        let slot = s.staging.lock().unwrap();
        assert_eq!(slot.raw_seq, 5);
        assert_eq!(slot.rgb.as_ptr(), p);
        // Held staging mutex must never stall the OBS callback. A busy PC can
        // slow some calls down; a callback that waits is slow every time.
        let mut skipped = 0;
        wait_until("The callback waited for the staging slot", || {
            let start = Instant::now();
            unsafe {
                capture(param, &mut raw);
            }
            skipped += 1;
            assert_eq!(s.overwritten_frames.load(Ordering::Relaxed), skipped);
            start.elapsed() < Duration::from_millis(10)
        });
        assert_eq!(slot.raw_seq, 5);
        drop(slot);
    }
    #[test]
    fn encoder_wakes_once_publishes_latest_and_joins_on_shutdown() {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        s.active_clients.store(1, Ordering::Relaxed);
        {
            let mut slot = s.staging.lock().unwrap();
            slot.rgb.fill(160);
            slot.raw_seq = 8;
        }
        let shared = s.clone();
        let w = thread::spawn(move || encode(shared));
        let f = s.frames.lock().unwrap();
        let (f, timeout) = s
            .jpeg_ready
            .wait_timeout_while(f, HANG, |f| f.jpeg_seq == 0)
            .unwrap();
        assert!(!timeout.timed_out());
        assert_eq!(f.jpeg_seq, 1);
        assert!(f.jpeg.starts_with(&[255, 216]));
        drop(f);
        s.shutdown();
        w.join().unwrap();
        assert_eq!(s.frames.lock().unwrap().encode_count, 1);
    }
    #[test]
    fn unchanged_pictures_reuse_bytes_but_one_pixel_and_generation_changes_reencode() {
        let s = Arc::new(Shared::new(json!({}), 32, 18));
        s.active_clients.store(1, Ordering::Relaxed);
        let shared = s.clone();
        let worker = thread::spawn(move || encode(shared));
        let push = |value: u8| {
            let mut slot = s.staging.lock().unwrap();
            slot.rgb.fill(64);
            slot.rgb[107] = value;
            slot.raw_seq += 1;
            slot.generation = s.generation.load(Ordering::Relaxed);
            s.raw_ready.notify_one();
        };
        let check = |encodes: usize, repeats: u64| {
            let start = Instant::now();
            loop {
                let f = s.frames.lock().unwrap();
                if f.encode_count == encodes && f.repeated == repeats {
                    break;
                }
                assert!(
                    start.elapsed() < HANG,
                    "got {} encodes, {} reused",
                    f.encode_count,
                    f.repeated
                );
                drop(f);
                thread::sleep(Duration::from_millis(5));
            }
        };
        push(64);
        check(1, 0);
        s.share_requested.store(true, Ordering::Release);
        push(64);
        check(1, 1);
        assert!(s.frames.lock().unwrap().share.is_some());
        push(65);
        check(2, 1);
        s.reconfigure();
        assert!(s.frames.lock().unwrap().share.is_none());
        push(65);
        check(3, 1);
        s.shutdown();
        worker.join().unwrap();
    }

    #[test]
    fn snapshot_headers_query_routing_and_disconnect_cleanup() {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        let jpeg = ffi::encode_preview_jpeg(&vec![180; 768], 16, 16).unwrap();
        s.frames.lock().unwrap().jpeg = Arc::new(jpeg.clone());
        for (path, status) in [
            ("/frame.jpg?t=123", "200 OK"),
            ("/frame.jpg-extra", "404 Not Found"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut client = open(
                listener.local_addr().unwrap(),
                path,
                &format!("X-Studio-Token: {}\r\n", s.token),
            );
            let shared = s.clone();
            let w = thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                serve(stream, shared, "http://localhost/preview.mjpg".into());
            });
            let mut response = vec![];
            client.read_to_end(&mut response).unwrap();
            w.join().unwrap();
            assert!(response.starts_with(format!("HTTP/1.1 {status}").as_bytes()));
            if status == "200 OK" {
                assert!(response.ends_with(&jpeg));
            }
        }
    }
    #[test]
    fn http_limit_and_shutdown_release_every_client() {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let token = format!("X-Studio-Token: {}\r\n", s.token);
        let mut clients: Vec<_> = (0..MAX_HTTP_CLIENTS)
            .map(|_| open(addr, "/preview.mjpg", &token))
            .collect();
        let shared = s.clone();
        let w =
            thread::spawn(move || accept(listener, shared, "http://localhost/preview.mjpg".into()));
        for c in &mut clients {
            let mut b = [0; 17];
            c.read_exact(&mut b).unwrap();
            assert_eq!(&b, b"HTTP/1.1 200 OK\r\n");
        }
        let mut excess = TcpStream::connect(addr).unwrap();
        excess.set_read_timeout(Some(HANG)).unwrap();
        let mut response = String::new();
        excess.read_to_string(&mut response).unwrap();
        assert!(response.contains("503"));
        assert_eq!(s.active_clients.load(Ordering::Relaxed), MAX_HTTP_CLIENTS);
        s.shutdown();
        finish(w, "A viewer kept the preview server alive");
        assert_eq!(s.http_clients.load(Ordering::Relaxed), 0);
        assert_eq!(s.active_clients.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn idle_mjpeg_worker_exits_after_the_viewer_disconnects() {
        // A viewer that leaves with unread bytes resets the connection.
        for reads_the_reply in [true, false] {
            let s = Arc::new(Shared::new(json!({}), 16, 16));
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut viewer = open(
                listener.local_addr().unwrap(),
                "/preview.mjpg",
                &format!("X-Studio-Token: {}\r\n", s.token),
            );
            let shared = s.clone();
            let worker = thread::spawn(move || {
                let (socket, _) = listener.accept().unwrap();
                serve(socket, shared, "http://localhost/preview.mjpg".into());
            });
            if reads_the_reply {
                read_through(&mut viewer, b"\r\n\r\n");
            }
            // Before that, a failed write would end the worker, not the check
            // for a viewer that has left.
            wait_until("The worker never became idle", || parked(&s) == 1);
            drop(viewer);
            finish(worker, "Disconnected viewer leaked an idle HTTP worker");
            assert_eq!(s.active_clients.load(Ordering::Relaxed), 0);
        }
    }
    #[test]
    fn responsive_mjpeg_viewer_receives_a_complete_end_instead_of_reset() {
        let (s, mut viewer, server) = one_viewer();
        publish(&s, vec![255, 216, 255, 217]);
        read_through(&mut viewer, &[255, 216, 255, 217, 13, 10]);
        wait_until("The worker never finished its frame", || parked(&s) == 1);
        s.shutdown();
        let mut end = Vec::new();
        viewer
            .read_to_end(&mut end)
            .expect("Graceful FIN, not a connection reset");
        finish(server, "A viewer kept the preview server alive");
        assert_eq!(end, b"--frame--\r\n");
        assert_eq!(s.http_clients.load(Ordering::Acquire), 0);
    }
    #[test]
    fn a_slow_shutdown_cuts_off_unfinished_requests_but_not_an_idle_viewer() {
        let (s, mut viewer, server) = one_viewer();
        let dripping = drip(viewer.peer_addr().unwrap());
        wait_until("The server never served both clients", || {
            parked(&s) == 1 && s.clients.lock().unwrap().len() == 2
        });
        // What a busy PC does: the grace period is over and no worker had a turn.
        s.cancel_stalled();
        finish(dripping, "The server never cut off the unfinished request");
        wait_until("An unfinished request kept its worker", || {
            s.http_clients.load(Ordering::Acquire) == 1
        });
        publish(&s, vec![255, 216, 255, 217]);
        read_through(&mut viewer, &[255, 216, 255, 217, 13, 10]);
        s.shutdown();
        finish(server, "A viewer kept the preview server alive");
    }
    #[test]
    fn shutdown_wakes_idle_workers() {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        let asleep = Arc::new(AtomicBool::new(false));
        let (shared, waiting) = (s.clone(), asleep.clone());
        // Waits as an idle worker does, but never looks up by itself.
        let idle = thread::spawn(move || {
            let f = shared.frames.lock().unwrap();
            waiting.store(true, Ordering::Release);
            drop(
                shared
                    .jpeg_ready
                    .wait_while(f, |_| !shared.stop.load(Ordering::Acquire))
                    .unwrap(),
            );
        });
        wait_until("The worker never started", || {
            asleep.load(Ordering::Acquire)
        });
        s.shutdown();
        finish(idle, "Shutdown left an idle worker asleep");
    }
    #[test]
    fn shutdown_gives_viewers_time_to_finish_a_frame() {
        let s = Shared::new(json!({}), 16, 16);
        s.http_clients.store(1, Ordering::Release);
        let start = Instant::now();
        s.shutdown();
        assert!(start.elapsed() >= SHUTDOWN_GRACE);
    }
    #[test]
    fn shutdown_cuts_off_a_viewer_that_stopped_reading() {
        let (s, _viewer, server) = one_viewer();
        // Kept here, so its state stays visible after its worker has given up.
        let client = s.clients.lock().unwrap()[0].upgrade().unwrap();
        let parked = || client.parked.load(Ordering::Acquire);
        wait_until("The worker never became idle", parked);
        publish(&s, vec![7; 12 << 20]);
        wait_until("A viewer in the middle of a frame counted as idle", || {
            !parked()
        });
        s.shutdown();
        let end = client.socket.peek(&mut [0]);
        assert!(matches!(end, Ok(0)), "The viewer was not cut off: {end:?}");
        finish(server, "A stalled viewer kept the preview server alive");
    }
    #[test]
    fn shutdown_cancels_a_client_that_drips_an_unfinished_request() {
        let s = Arc::new(Shared::new(json!({}), 16, 16));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let shared = s.clone();
        let server =
            thread::spawn(move || accept(listener, shared, "http://localhost/preview.mjpg".into()));
        let dripping = drip(address);
        // The list keeps the client even if its worker has already left.
        wait_until("The server never took the client", || {
            !s.clients.lock().unwrap().is_empty()
        });
        s.shutdown();
        // The client never stops by itself, so only the server can end this.
        finish(
            server,
            "A partial-request client kept the preview server alive",
        );
        finish(dripping, "The server never cut off the client");
        assert_eq!(s.http_clients.load(Ordering::Acquire), 0);
    }
}
