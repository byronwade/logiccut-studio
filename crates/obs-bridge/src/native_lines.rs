//! One connection to a place: which line it uses, whether it stands, what it carries, and how it ends.
//!
//! The engine only connects, measures and lets go. When to try again and over which line is decided outside
//! (`keeper.rs` in the program), so the engine's own retries are off for these connections: two that decide
//! would undo each other's work.
use super::{native_features::required_str, *};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

type ReadData = unsafe extern "C" fn(*const ffi::calldata_t, *const std::ffi::c_char, *mut c_void, usize) -> bool;
type Connection =
    unsafe extern "C" fn(*mut ffi::signal_handler_t, *const std::ffi::c_char, ffi::signal_callback_t, *mut c_void);

const RUNNING: i64 = i64::MAX;

struct State {
    read: ReadData,
    up: AtomicBool,
    /// How it ended, or RUNNING.
    end: AtomicI64,
}
unsafe extern "C" fn started(data: *mut c_void, _: *mut ffi::calldata_t) {
    unsafe { &*data.cast::<State>() }.up.store(true, Ordering::Release);
}
unsafe extern "C" fn stopped(data: *mut c_void, params: *mut ffi::calldata_t) {
    let state = unsafe { &*data.cast::<State>() };
    let mut code: i64 = 0;
    let known = unsafe { (state.read)(params, c"code".as_ptr(), ptr::addr_of_mut!(code).cast(), size_of::<i64>()) };
    // The first end is the true one.
    let code = if known { code } else { i64::from(ffi::OBS_OUTPUT_ERROR) };
    let _ = state.end.compare_exchange(RUNNING, code, Ordering::AcqRel, Ordering::Acquire);
}

/// Lives in the output it belongs to. The output lets go of it before it goes itself.
pub(super) struct Link {
    signals: *mut ffi::signal_handler_t,
    disconnect: Connection,
    state: Box<State>,
    turn: u64,
    line: Value,
    kbps: Option<i64>,
}
impl Link {
    fn new(lib: &ffi::ObsLibrary, out: &Output, args: &Value) -> Result<Self> {
        let signals = unsafe { optional!(lib, obs_output_get_signal_handler)(out.raw) };
        let connect = optional!(lib, signal_handler_connect);
        let link = Self {
            signals,
            disconnect: optional!(lib, signal_handler_disconnect),
            state: Box::new(State {
                read: optional!(lib, calldata_get_data),
                up: AtomicBool::new(false),
                end: AtomicI64::new(RUNNING),
            }),
            turn: args["turn"].as_u64().unwrap_or(0),
            line: args["line"].clone(),
            kbps: kbps(lib, out),
        };
        unsafe {
            connect(signals, c"start".as_ptr(), Some(started), link.data());
            connect(signals, c"stop".as_ptr(), Some(stopped), link.data());
        }
        Ok(link)
    }
    fn data(&self) -> *mut c_void {
        ptr::from_ref(&*self.state).cast_mut().cast()
    }
    fn word(&self) -> &'static str {
        let end = self.state.end.load(Ordering::Acquire);
        if end == RUNNING {
            return if self.state.up.load(Ordering::Acquire) { "up" } else { "connecting" };
        }
        match end as i32 {
            // The place took the connection and did not want this stream.
            ffi::OBS_OUTPUT_INVALID_STREAM | ffi::OBS_OUTPUT_BAD_PATH | ffi::OBS_OUTPUT_UNSUPPORTED => "refused",
            _ => "down",
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        // The engine waits for a callback that is running before it takes one out.
        unsafe {
            (self.disconnect)(self.signals, c"start".as_ptr(), Some(started), self.data());
            (self.disconnect)(self.signals, c"stop".as_ptr(), Some(stopped), self.data());
        }
    }
}

/// The picture rate that the encoder works with now. The sender turns it down on a slow line.
fn kbps(lib: &ffi::ObsLibrary, out: &Output) -> Option<i64> {
    let (get, json) = (lib.optional.obs_encoder_get_settings?, lib.optional.obs_data_get_json?);
    let encoder = out.encoders.first().copied()?;
    unsafe {
        let data = get(encoder);
        if data.is_null() {
            return None;
        }
        let text = json(data);
        let settings = (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned());
        (lib.obs_data_release)(data);
        serde_json::from_str::<Value>(&settings?).ok()?["bitrate"].as_i64()
    }
}

/// Connections that have ended for the person, while a dead line still holds them.
#[derive(Default)]
pub(super) struct Leaving(Vec<std::thread::JoinHandle<Moved>>);
struct Moved(Output);
// SAFETY: only one thread at a time knows this output, and libobs lets any thread stop one.
unsafe impl Send for Moved {}
impl Moved {
    /// Waits until the engine is done with it. It is released by the thread that made it: two threads that
    /// wait for the engine's list of things to destroy could wait for ever.
    fn end(self, gently: bool) -> Self {
        let out = &self.0;
        let wait = |long| {
            let until = Instant::now() + Duration::from_secs(long);
            while unsafe { (out.lib.obs_output_active)(out.raw) } && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        if gently {
            unsafe { (out.lib.obs_output_stop)(out.raw) };
            wait(5);
        }
        unsafe { (out.lib.obs_output_force_stop)(out.raw) };
        wait(60);
        self
    }
}
impl Leaving {
    fn count(&mut self) -> usize {
        for n in (0..self.0.len()).rev() {
            if self.0[n].is_finished() {
                drop(self.0.swap_remove(n).join());
            }
        }
        self.0.len()
    }
    /// A sender in a dead line can hold on for many seconds. Nobody waits for that but this thread.
    fn take(&mut self, out: Output, gently: bool) {
        self.count();
        let moved = Moved(out);
        // Without a thread the closure is dropped here, and the output stops and goes at once.
        if let Ok(thread) = std::thread::Builder::new().name("leaving".into()).spawn(move || moved.end(gently)) {
            self.0.push(thread);
        }
    }
    /// Before the encoders and the engine itself go.
    pub(super) fn wait(&mut self) {
        for thread in self.0.drain(..) {
            drop(thread.join());
        }
    }
}
impl LibObsBackend {
    /// Connects one place, and lets go of its earlier connection. Returns at once: whether it stands is
    /// told by `line_state`.
    fn line_connect(&mut self, args: &Value) -> Result<Value> {
        let name = format!("destination:{}", required_str(args, "id")?);
        let server = required_str(args, "server_url")?;
        let key = required_str(args, "stream_key")?;
        if let Some(line) = args["bind_ip"].as_str() {
            line.parse::<std::net::IpAddr>().map_err(|_| Error::Invalid("This internet line has no address.".into()))?;
        }
        self.line_let_go(&name, false);
        let places = self.features.outputs.keys().filter(|n| n.starts_with("destination:")).count();
        if places >= 8 {
            return Err(Error::State("Maximum 8 destinations".into()));
        }
        self.feature(
            "configure_stream",
            &json!({"service":"Custom RTMP","protocol":"rtmp","server_url":server,"stream_key":key}),
        )?;
        let mut out = if self.features.delay.on() {
            self.delay_place(args)?
        } else {
            // The keeper owns retries. Never change the recording's encoder or bitrate.
            let mut options = super::native_places::OutputOptions::for_place(args);
            options.no_own_retry = true;
            self.make_output("rtmp_output", json!({}), true, options)?
        };
        unsafe {
            out.service = optional!(self.lib, obs_service_get_ref)(self.features.service);
            optional!(self.lib, obs_output_set_service)(out.raw, out.service);
            if let Some(configure) = self.lib.optional.obs_output_set_reconnect_settings {
                configure(out.raw, 0, 0);
            }
        }
        out.link = Some(Link::new(&self.lib, &out, args)?);
        self.start_feature_output(&name, out)
    }
    fn line_let_go(&mut self, name: &str, gently: bool) -> bool {
        self.features.stats_samples.remove(name);
        let out = self.features.outputs.remove(name);
        let found = out.is_some();
        if let Some(out) = out {
            let healthy = out.link.as_ref().is_none_or(|l| l.word() == "up");
            self.features.leaving.take(out, gently && healthy);
        }
        found
    }
    fn line_state(&mut self) -> Result<Value> {
        let bytes = optional!(self.lib, obs_output_get_total_bytes);
        let mut places = serde_json::Map::new();
        for (name, out) in &self.features.outputs {
            let (Some(id), Some(link)) = (name.strip_prefix("destination:"), &out.link) else { continue };
            let now = kbps(&self.lib, out);
            let full = self.lib.optional.obs_output_get_congestion.is_some_and(|get| unsafe { get(out.raw) } > 0.1);
            let softer = link.kbps.zip(now).is_some_and(|(set, now)| now * 10 < set * 9);
            let mut place = json!({"turn":link.turn,"line":link.line,"link":link.word(),"bytes":unsafe { bytes(out.raw) },
                "held_back":full || softer,"softer":softer,"kbps":now,"kbps_set":link.kbps});
            if out.delay.is_some() {
                place["delay"] = self.delay_of(out);
            }
            places.insert(id.into(), place);
        }
        let drawn = self.lib.optional.obs_get_total_frames.map(|get| unsafe { get() });
        let late = self.lib.optional.obs_get_lagged_frames.map(|get| unsafe { get() });
        Ok(json!({"places":places,"drawn":drawn,"late":late,"leaving":self.features.leaving.count()}))
    }
    pub(super) fn line_operation(&mut self, op: &str, args: &Value) -> Result<Value> {
        match op {
            "line_connect" => self.line_connect(args),
            // The person ended it, so what is on its way still arrives. A place that rests just stops.
            "line_end" => {
                let name = format!("destination:{}", required_str(args, "id")?);
                Ok(json!({"was_there":self.line_let_go(&name, args["gently"] != false)}))
            }
            "line_state" => self.line_state(),
            _ => Err(Error::Native(format!("Unknown native operation {op}"))),
        }
    }
}

#[cfg(test)]
#[path = "native_lines_tests.rs"]
mod tests;
