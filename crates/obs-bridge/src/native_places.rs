//! Each place a stream goes to is its own output with its own encoders. One can
//! start, fail and end while the others go on.
//!
//! libobs waits inside `obs_output_stop`, `obs_output_force_stop` and
//! `obs_output_release` until a running connect ends, which takes long with a
//! server that never answers. So ends are asked for on a thread of their own, and
//! an output is released only after its stop signal and after that thread.
use super::*;
use crate::places::Road;
use std::thread::JoinHandle;

/// Places the person let go of that the engine may still hold at one time.
const LETTING_GO: usize = 16;

/// What a place may have for itself. Nothing given keeps what the person chose
/// for recording.
#[derive(Default)]
pub(super) struct OutputOptions {
    /// Leave through the network connection with this address.
    pub(super) bind_ip: Option<String>,
    pub(super) video_kbps: Option<u32>,
    pub(super) audio_kbps: Option<u32>,
    /// Laid over the settings of the video encoder.
    pub(super) encoder: Option<Value>,
    /// What every streaming service asks for: H.264, a constant bitrate and a
    /// keyframe every 2 seconds.
    pub(super) for_viewers: bool,
    /// The caller will open a fresh connection for each attempt.
    /// Other callers retain OBS's normal reconnection schedule.
    pub(super) no_own_retry: bool,
    /// A video and a sound encoder that exist already. The output takes its own
    /// share in them, so whoever made them can let go.
    pub(super) pair: Option<[*mut ffi::obs_encoder_t; 2]>,
}
impl OutputOptions {
    pub(super) fn reconnect_settings(&self) -> (i32, i32) {
        if self.no_own_retry { (0, 0) } else { (20, 2) }
    }
    pub(super) fn for_place(args: &Value) -> Self {
        let number = |key: &str| args[key].as_u64().and_then(|v| u32::try_from(v).ok());
        Self {
            bind_ip: args["bind_ip"].as_str().filter(|v| !v.is_empty()).map(Into::into),
            video_kbps: number("video_kbps").filter(|v| *v > 0),
            audio_kbps: Some(number("audio_kbps").filter(|v| *v > 0).unwrap_or(160)),
            encoder: args["encoder"].is_object().then(|| args["encoder"].clone()),
            for_viewers: true,
            no_own_retry: args["no_own_retry"].as_bool().unwrap_or(false),
            pair: None,
        }
    }
    /// The encoder and its settings, from what the person chose for recording.
    pub(super) fn video(&self, own: &EncoderConfig) -> (String, Value) {
        let id = match own.encoder_id.as_str() {
            "amd_amf_hevc" if self.for_viewers => "amd_amf_h264",
            id => id,
        };
        let rate = match own.rate_control.as_str() {
            _ if self.for_viewers => "CBR",
            "CQP" if id == "obs_x264" => "CRF",
            rate => rate,
        };
        let mut settings = json!({"rate_control":rate,"bitrate":self.video_kbps.unwrap_or(own.bitrate_kbps),"cqp":own.cqp,"cq":own.cqp,"crf":own.cqp,"preset":own.preset,"keyint_sec":if self.for_viewers {2} else {own.keyframe_seconds}});
        if let Some(extra) = self.encoder.as_ref().and_then(Value::as_object) {
            for (key, value) in extra {
                settings[key] = value.clone();
            }
        }
        (id.into(), settings)
    }
}

/// Only for the one engine call a helper makes. The output outlives the helper,
/// because it is not released before the helper has ended.
struct Held(*mut ffi::obs_output_t);
unsafe impl Send for Held {}

/// What is known of one place. Its output is with all others in `outputs`, and
/// is gone once the place has ended.
pub(super) struct Place {
    road: Road,
    helpers: Vec<JoinHandle<()>>,
    /// Kept for whoever started the place, and given back unread.
    extra: Value,
}
/// An output nobody waits for any more.
pub(super) struct LettingGo {
    output: Output,
    helpers: Vec<JoinHandle<()>>,
}

fn name(id: &str) -> String {
    format!("destination:{id}")
}
fn done(helpers: &mut Vec<JoinHandle<()>>) -> bool {
    helpers.retain(|helper| !helper.is_finished());
    helpers.is_empty()
}

impl Output {
    /// The engine has said its last word, and nothing runs for this output.
    fn finished(&self) -> bool {
        self.watch
            .as_ref()
            .is_none_or(|watch| watch.road().over())
            && !unsafe { (self.lib.obs_output_active)(self.raw) }
    }
    /// Asks for the end without waiting for it.
    fn end(&self, force: bool) -> Result<JoinHandle<()>> {
        let (lib, held) = (self.lib.clone(), Held(self.raw));
        std::thread::Builder::new()
            .name("place-end".into())
            .spawn(move || {
                let held = held;
                unsafe {
                    if force {
                        (lib.obs_output_force_stop)(held.0)
                    } else {
                        (lib.obs_output_stop)(held.0)
                    }
                }
            })
            .map_err(Error::Io)
    }
}

impl LibObsBackend {
    /// Makes the output of a place without starting it, so that a caller can
    /// still attach to it.
    pub(super) fn make_place(&mut self, id: &str, args: &Value) -> Result<Output> {
        self.features.settle_places();
        if self.features.outputs.contains_key(&name(id)) {
            return Err(Error::State("Destination is already active".into()));
        }
        let live = |key: &&String| key.starts_with("destination:");
        if self.features.outputs.keys().filter(live).count() >= 8 {
            return Err(Error::State("Maximum 8 destinations".into()));
        }
        if self.features.letting_go.len() >= LETTING_GO {
            return Err(Error::State(
                "Earlier tries are still ending. Wait a moment and try again.".into(),
            ));
        }
        let server = args["server_url"]
            .as_str()
            .ok_or_else(|| Error::Invalid("Missing server_url".into()))?;
        let key = args["stream_key"]
            .as_str()
            .ok_or_else(|| Error::Invalid("Missing stream_key".into()))?;
        // This makes a new service every time. The other places keep theirs.
        self.feature("configure_stream",&json!({"service":"Custom RTMP","protocol":"rtmp","server_url":server,"stream_key":key}))?;
        let mut out =
            self.make_output("rtmp_output", json!({}), true, OutputOptions::for_place(args))?;
        unsafe {
            out.service = (optional!(self.lib, obs_service_get_ref))(self.features.service);
            (optional!(self.lib, obs_output_set_service))(out.raw, out.service);
        }
        // Before the start: a place can be over when the start returns.
        let mut watch = native_recording::Watch::connect(&self.lib, out.raw)?;
        watch.follow(&self.lib)?;
        out.watch = Some(watch);
        Ok(out)
    }
}

impl NativeFeatures {
    /// The answer comes before anything has reached the place. How it goes on is
    /// in `place_states`.
    pub(super) fn start_place(&mut self, id: &str, out: Output, extra: Value) -> Result<Value> {
        let started = unsafe { (out.lib.obs_output_start)(out.raw) };
        if !started {
            let text = unsafe { (out.lib.obs_output_get_last_error)(out.raw) };
            let text = if text.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
            };
            self.no_place(id, &text, extra);
            return Err(Error::Native(
                "Output start failed; check endpoint, credentials, drivers and capability catalog"
                    .into(),
            ));
        }
        let place = Place {
            road: Road::new(Instant::now()),
            helpers: vec![],
            extra,
        };
        self.outputs.insert(name(id), out);
        self.places.insert(id.into(), place);
        Ok(json!({"active":true}))
    }
    /// A place that could not even begin is told like one that ended.
    pub(super) fn no_place(&mut self, id: &str, why: &str, extra: Value) {
        let now = Instant::now();
        let mut road = Road::new(now);
        road.refused(why, now);
        let place = Place {
            road,
            helpers: vec![],
            extra,
        };
        self.places.insert(id.into(), place);
    }
    /// Ends one place and returns at once. A place that has ended is dismissed.
    /// `force` is for one that does not end: what is still on its way is lost.
    pub(super) fn stop_place(&mut self, id: &str, force: bool) -> Result<Value> {
        self.settle_places();
        let Some(mut place) = self.places.remove(id) else {
            return Err(Error::State("Output is not active".into()));
        };
        let Some(out) = self.outputs.remove(&name(id)) else {
            return Ok(json!({"state":"off"}));
        };
        let watch = out.watch.as_ref().expect("a place is watched");
        let asked = watch.road().asked();
        let sending = watch.ask();
        let force = force || watch.road().connecting();
        let end = if sending && asked && !force {
            Ok(None)
        } else {
            out.end(force).map(Some)
        };
        let failed = match end {
            Ok(helper) => {
                place.helpers.extend(helper);
                None
            }
            Err(error) => Some(error),
        };
        if sending || failed.is_some() {
            self.outputs.insert(name(id), out);
            self.places.insert(id.into(), place);
            return failed.map_or_else(|| Ok(json!({"state":"stopping"})), Err);
        }
        // Nobody waits for a place that was not sending. A new try can begin
        // while the engine still lets go of this one.
        self.letting_go.push(LettingGo {
            output: out,
            helpers: place.helpers,
        });
        self.stats_samples.remove(&name(id));
        Ok(json!({"state":"off"}))
    }
    /// Releases what has ended. Quick, because it touches only outputs that no
    /// thread works on any more.
    pub(super) fn settle_places(&mut self) {
        for entry in self.letting_go.extract_if(.., |entry| {
            done(&mut entry.helpers) && entry.output.finished()
        }) {
            drop(entry);
        }
        let (outputs, samples) = (&mut self.outputs, &mut self.stats_samples);
        self.places.retain(|id, place| {
            let Some(out) = outputs.get(&name(id)) else {
                return true;
            };
            if let Some(watch) = &out.watch {
                place.road = watch.road();
            }
            if !(done(&mut place.helpers) && out.finished()) {
                return true;
            }
            drop(outputs.remove(&name(id)));
            samples.remove(&name(id));
            // The end the person asked for needs no line of its own.
            !place.road.asked()
        });
    }
    pub(super) fn place_states(&mut self) -> Value {
        self.settle_places();
        let now = Instant::now();
        let mut states = serde_json::Map::new();
        for (id, place) in &mut self.places {
            if let Some(out) = self.outputs.get(&name(id)) {
                let full = out
                    .lib
                    .optional
                    .obs_output_get_congestion
                    .is_some_and(|get| unsafe { get(out.raw) } > 0.1);
                if let Some(watch) = &out.watch {
                    watch.congested(full, now);
                    place.road = watch.road();
                }
            }
            let mut view = place.road.view(now);
            view["extra"] = place.extra.clone();
            states.insert(id.clone(), view);
        }
        Value::Object(states)
    }
    /// The picture and its encoders are in use, also by a place that is ending.
    pub(super) fn any_place_busy(&self) -> bool {
        !self.letting_go.is_empty()
            || self
                .outputs
                .iter()
                .any(|(name, out)| name.starts_with("destination:") && !out.finished())
    }
    /// The engine closes next, so this one waits. All ends run at the same time.
    pub(super) fn drop_places(&mut self) {
        let mut ending = std::mem::take(&mut self.letting_go);
        for (id, place) in std::mem::take(&mut self.places) {
            if let Some(output) = self.outputs.remove(&name(&id)) {
                let mut helpers = place.helpers;
                if let Some(watch) = &output.watch {
                    watch.ask();
                }
                match output.end(true) {
                    Ok(helper) => helpers.push(helper),
                    Err(_) => unsafe { (output.lib.obs_output_force_stop)(output.raw) },
                }
                ending.push(LettingGo { output, helpers });
            }
        }
        for mut entry in ending {
            for helper in entry.helpers.drain(..) {
                let _ = helper.join();
            }
            drop(entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_char;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::SeqCst};
    use std::sync::{Condvar, Mutex};

    /// One output of a made-up engine. It waits inside stop and force stop until
    /// its connect has ended, as the real one does.
    #[derive(Default)]
    struct Fake {
        active: AtomicBool,
        refuses: AtomicBool,
        full: AtomicBool,
        heard: Mutex<Vec<(String, ffi::signal_callback_t, usize)>>,
        connect_ends: Mutex<bool>,
        ended: Condvar,
        inside: AtomicU32,
        stops: AtomicU32,
        forced: AtomicU32,
        released: AtomicU32,
    }
    impl Fake {
        fn new(connects: bool) -> Box<Self> {
            let fake = Box::<Self>::default();
            *fake.connect_ends.lock().unwrap() = connects;
            fake
        }
        fn raw(&self) -> *mut ffi::obs_output_t {
            (self as *const Self).cast_mut().cast()
        }
        fn says(&self, signal: &str, code: i64) {
            let heard: Vec<_> = {
                let heard = self.heard.lock().unwrap();
                heard.iter().filter(|h| h.0 == signal).map(|h| (h.1, h.2)).collect()
            };
            let code = AtomicI64::new(code);
            for (callback, data) in heard {
                unsafe { callback.unwrap()(data as *mut c_void, code.as_ptr().cast()) };
            }
        }
        fn arrives(&self) {
            self.says("start", 0);
        }
        /// The place ends by itself.
        fn over(&self, code: i64) {
            self.active.store(false, SeqCst);
            self.says("stop", code);
        }
        fn lets_go(&self) {
            *self.connect_ends.lock().unwrap() = true;
            self.ended.notify_all();
        }
        fn end(&self) {
            self.inside.fetch_add(1, SeqCst);
            let mut ends = self.connect_ends.lock().unwrap();
            while !*ends {
                ends = self.ended.wait(ends).unwrap();
            }
            drop(ends);
            if self.active.load(SeqCst) {
                self.over(0);
            }
            self.inside.fetch_sub(1, SeqCst);
        }
        fn counts(&self) -> (u32, u32, u32) {
            (self.stops.load(SeqCst), self.forced.load(SeqCst), self.released.load(SeqCst))
        }
    }
    unsafe fn fake<'a, T>(raw: *const T) -> &'a Fake {
        unsafe { &*raw.cast::<Fake>() }
    }
    unsafe extern "C" fn start(raw: *mut ffi::obs_output_t) -> bool {
        let f = unsafe { fake(raw) };
        let starts = !f.refuses.load(SeqCst);
        f.active.store(starts, SeqCst);
        starts
    }
    unsafe extern "C" fn stop(raw: *mut ffi::obs_output_t) {
        let f = unsafe { fake(raw) };
        f.stops.fetch_add(1, SeqCst);
        f.end();
    }
    unsafe extern "C" fn force_stop(raw: *mut ffi::obs_output_t) {
        let f = unsafe { fake(raw) };
        f.forced.fetch_add(1, SeqCst);
        f.end();
    }
    unsafe extern "C" fn active(raw: *const ffi::obs_output_t) -> bool {
        unsafe { fake(raw) }.active.load(SeqCst)
    }
    unsafe extern "C" fn release(raw: *mut ffi::obs_output_t) {
        let f = unsafe { fake(raw) };
        // Each of these would crash or wait in the real engine.
        if f.inside.load(SeqCst) != 0 || !f.heard.lock().unwrap().is_empty() {
            eprintln!("released while something still used it");
            std::process::abort();
        }
        f.released.fetch_add(1, SeqCst);
    }
    unsafe extern "C" fn last_error(_: *mut ffi::obs_output_t) -> *const c_char {
        c"The encoder of rtmp://127.0.0.1/app/NEVER-SAY-THIS is busy".as_ptr()
    }
    unsafe extern "C" fn queue() -> bool {
        false
    }
    unsafe extern "C" fn signals(raw: *const ffi::obs_output_t) -> *mut ffi::signal_handler_t {
        raw.cast_mut().cast()
    }
    unsafe extern "C" fn connect(
        raw: *mut ffi::signal_handler_t,
        signal: *const c_char,
        callback: ffi::signal_callback_t,
        data: *mut c_void,
    ) {
        let signal = unsafe { CStr::from_ptr(signal) }.to_string_lossy().into_owned();
        unsafe { fake(raw) }.heard.lock().unwrap().push((signal, callback, data as usize));
    }
    unsafe extern "C" fn disconnect(
        raw: *mut ffi::signal_handler_t,
        signal: *const c_char,
        _: ffi::signal_callback_t,
        data: *mut c_void,
    ) {
        let signal = unsafe { CStr::from_ptr(signal) }.to_str().unwrap();
        let mut heard = unsafe { fake(raw) }.heard.lock().unwrap();
        heard.retain(|h| !(h.0 == signal && h.2 == data as usize));
    }
    unsafe extern "C" fn read_data(
        from: *const ffi::calldata_t,
        name: *const c_char,
        to: *mut c_void,
        size: usize,
    ) -> bool {
        assert_eq!((unsafe { CStr::from_ptr(name) }, size), (c"code", 8));
        unsafe { to.cast::<i64>().write(from.cast::<i64>().read()) };
        true
    }
    unsafe extern "C" fn read_string(
        _: *const ffi::calldata_t,
        _: *const c_char,
        _: *mut *const c_char,
    ) -> bool {
        false
    }
    unsafe extern "C" fn congestion(raw: *mut ffi::obs_output_t) -> f32 {
        if unsafe { fake(raw) }.full.load(SeqCst) {
            0.9
        } else {
            0.0
        }
    }
    fn engine() -> Arc<ffi::ObsLibrary> {
        let mut lib = ffi::ObsLibrary::stand_in();
        lib.obs_output_start = start;
        lib.obs_output_stop = stop;
        lib.obs_output_force_stop = force_stop;
        lib.obs_output_active = active;
        lib.obs_output_release = release;
        lib.obs_output_get_last_error = last_error;
        lib.obs_wait_for_destroy_queue = queue;
        lib.optional.obs_output_get_signal_handler = Some(signals);
        lib.optional.signal_handler_connect = Some(connect);
        lib.optional.signal_handler_disconnect = Some(disconnect);
        lib.optional.calldata_get_data = Some(read_data);
        lib.optional.calldata_get_string = Some(read_string);
        lib.optional.obs_output_get_congestion = Some(congestion);
        Arc::new(lib)
    }
    struct Desk {
        lib: Arc<ffi::ObsLibrary>,
        features: NativeFeatures,
    }
    impl Desk {
        fn new() -> Self {
            Self {
                lib: engine(),
                features: NativeFeatures::default(),
            }
        }
        fn start(&mut self, id: &str, fake: &Fake) -> Result<Value> {
            let mut watch = native_recording::Watch::connect(&self.lib, fake.raw())?;
            watch.follow(&self.lib)?;
            let out = Output {
                lib: self.lib.clone(),
                raw: fake.raw(),
                encoders: vec![],
                service: ptr::null_mut(),
                watch: Some(watch),
                sharp: None,
                link: None,
                delay: None,
            };
            self.features.start_place(id, out, json!({"line":id}))
        }
        fn state(&mut self, id: &str) -> String {
            let states = self.features.place_states();
            states[id]["state"].as_str().unwrap_or("none").into()
        }
        /// Helpers end on threads of their own, so a test looks again and again.
        fn until(&mut self, what: &str, holds: impl Fn(&mut Self) -> bool) {
            let end = Instant::now() + Duration::from_secs(20);
            while !holds(self) {
                assert!(Instant::now() < end, "never happened: {what}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn one_place_ends_and_the_others_go_on() {
        let (a, b) = (Fake::new(true), Fake::new(true));
        let mut desk = Desk::new();
        desk.start("a", &a).unwrap();
        desk.start("b", &b).unwrap();
        assert_eq!(desk.state("a"), "connecting");
        a.arrives();
        b.arrives();
        assert_eq!((desk.state("a"), desk.state("b")), ("sending".into(), "sending".into()));
        b.over(-2);
        let states = desk.features.place_states();
        assert_eq!((&states["b"]["state"], &states["b"]["reason"]), (&json!("ended"), &json!("unreachable")));
        // What was given at the start comes back unread, also after the end.
        assert_eq!((&states["a"]["extra"]["line"], &states["b"]["extra"]["line"]), (&json!("a"), &json!("b")));
        assert_eq!((a.counts(), b.counts()), ((0, 0, 0), (0, 0, 1)));
        assert!(desk.features.any_place_busy());
        // Its line stays until it is dismissed.
        assert_eq!(desk.features.stop_place("b", false).unwrap()["state"], "off");
        assert_eq!(desk.state("b"), "none");
        assert!(desk.features.stop_place("b", false).is_err());
        assert_eq!(b.counts(), (0, 0, 1));
    }

    #[test]
    fn a_place_that_never_answers_holds_nothing_up() {
        let (hangs, next) = (Fake::new(false), Fake::new(true));
        let mut desk = Desk::new();
        desk.start("a", &hangs).unwrap();
        let before = Instant::now();
        assert_eq!(desk.features.stop_place("a", false).unwrap()["state"], "off");
        assert_eq!(desk.state("a"), "none");
        // The same place again, while the engine still holds the first try.
        desk.start("a", &next).unwrap();
        next.arrives();
        assert_eq!(desk.state("a"), "sending");
        assert!(before.elapsed() < Duration::from_secs(5));
        desk.until("the engine is asked", |_| hangs.inside.load(SeqCst) == 1);
        assert_eq!(hangs.counts(), (0, 1, 0));
        next.over(-5);
        assert_eq!(desk.state("a"), "ended");
        // The engine is still busy with the first one.
        assert!(desk.features.any_place_busy());
        hangs.lets_go();
        desk.until("the first try is let go", |d| {
            d.features.settle_places();
            !d.features.any_place_busy()
        });
        assert_eq!((hangs.counts(), next.counts()), ((0, 1, 1), (0, 0, 1)));
    }

    #[test]
    fn a_place_that_sends_says_stopping_until_it_is_over() {
        let slow = Fake::new(false);
        let mut desk = Desk::new();
        desk.start("a", &slow).unwrap();
        slow.arrives();
        assert_eq!(desk.features.stop_place("a", false).unwrap()["state"], "stopping");
        desk.until("the engine is asked", |_| slow.counts().0 == 1);
        // Pressed again: the engine is not asked twice.
        assert_eq!(desk.features.stop_place("a", false).unwrap()["state"], "stopping");
        assert_eq!(desk.state("a"), "stopping");
        // Ended by force, when it takes too long.
        assert_eq!(desk.features.stop_place("a", true).unwrap()["state"], "stopping");
        desk.until("the engine is asked by force", |_| slow.counts().1 == 1);
        assert_eq!(slow.counts(), (1, 1, 0));
        slow.lets_go();
        desk.until("it is off", |d| d.state("a") == "none");
        assert_eq!(slow.counts(), (1, 1, 1));
        assert!(!desk.features.any_place_busy());
    }

    #[test]
    fn a_place_that_dropped_is_tried_again_and_can_be_stopped() {
        let a = Fake::new(true);
        let mut desk = Desk::new();
        desk.start("a", &a).unwrap();
        a.arrives();
        a.says("reconnect", 0);
        assert_eq!(desk.state("a"), "trying");
        a.says("reconnect_success", 0);
        assert_eq!(desk.state("a"), "sending");
        a.says("reconnect", 0);
        let states = desk.features.place_states();
        assert_eq!((&states["a"]["quick_drops"], &states["a"]["reason"]), (&json!(2), &json!("key")));
        // Asked the ordinary way: only a first connect needs force.
        assert_eq!(desk.features.stop_place("a", false).unwrap()["state"], "off");
        desk.until("it is let go", |d| {
            d.features.settle_places();
            !d.features.any_place_busy()
        });
        assert_eq!(a.counts(), (1, 0, 1));
    }

    #[test]
    fn a_place_that_cannot_begin_is_told_without_its_key() {
        let a = Fake::new(true);
        a.refuses.store(true, SeqCst);
        let mut desk = Desk::new();
        assert!(desk.start("a", &a).is_err());
        assert_eq!(a.counts(), (0, 0, 1));
        let states = desk.features.place_states();
        assert_eq!((&states["a"]["state"], &states["a"]["reason"]), (&json!("ended"), &json!("encoder")));
        assert!(!states.to_string().contains("NEVER-SAY-THIS"));
        assert!(!desk.features.any_place_busy());
        // A new try takes the place of the old line.
        a.refuses.store(false, SeqCst);
        desk.start("a", &a).unwrap();
        assert_eq!(desk.state("a"), "connecting");
        a.over(-1);
        assert_eq!(desk.state("a"), "ended");
    }

    #[test]
    fn the_last_word_can_come_before_the_output_is_quiet() {
        let a = Fake::new(true);
        let mut desk = Desk::new();
        desk.start("a", &a).unwrap();
        a.says("stop", -3);
        // Still active: the person sees the end, the engine keeps the output.
        assert_eq!(desk.state("a"), "ended");
        assert_eq!(a.counts(), (0, 0, 0));
        assert!(desk.features.any_place_busy());
        a.active.store(false, SeqCst);
        assert_eq!(desk.state("a"), "ended");
        assert_eq!(a.counts(), (0, 0, 1));
    }

    #[test]
    fn closing_waits_for_every_place() {
        let (sends, hangs, old) = (Fake::new(true), Fake::new(false), Fake::new(false));
        let mut desk = Desk::new();
        desk.start("old", &old).unwrap();
        desk.features.stop_place("old", false).unwrap();
        desk.start("a", &sends).unwrap();
        sends.arrives();
        desk.start("b", &hangs).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(40));
                hangs.lets_go();
                old.lets_go();
            });
            desk.features.drop_places();
        });
        for (fake, forced) in [(&sends, 1), (&hangs, 1), (&old, 1)] {
            assert_eq!(fake.counts(), (0, forced, 1));
        }
        assert!(!desk.features.any_place_busy());
    }

    #[test]
    fn a_full_line_is_said_only_after_a_while() {
        let a = Fake::new(true);
        let mut desk = Desk::new();
        desk.start("a", &a).unwrap();
        a.arrives();
        a.full.store(true, SeqCst);
        let states = desk.features.place_states();
        assert!(states["a"].get("slow").is_none());
        let watch = desk.features.outputs[&name("a")].watch.as_ref().unwrap();
        let view = watch.road().view(Instant::now() + Duration::from_secs(6));
        assert_eq!(view["slow"], true);
        a.over(0);
    }

    fn own(id: &str, rate: &str) -> EncoderConfig {
        EncoderConfig {
            encoder_id: id.into(),
            rate_control: rate.into(),
            bitrate_kbps: 12_000,
            keyframe_seconds: 4,
            ..Default::default()
        }
    }

    #[test]
    fn a_recording_keeps_every_setting_the_person_chose() {
        let own = own("amd_amf_hevc", "CQP");
        let (id, settings) = OutputOptions::default().video(&own);
        assert_eq!(id, "amd_amf_hevc");
        assert_eq!(
            settings,
            json!({"rate_control":"CQP","bitrate":12_000,"cqp":own.cqp,"cq":own.cqp,"crf":own.cqp,"preset":own.preset,"keyint_sec":4})
        );
        let (_, settings) = OutputOptions::default().video(&super::tests::own("obs_x264", "CQP"));
        assert_eq!(settings["rate_control"], "CRF");
    }

    #[test]
    fn only_an_explicit_external_retry_owner_disables_engine_retries() {
        assert_eq!(OutputOptions::default().reconnect_settings(), (20, 2));
        for v in [json!({}), json!({"no_own_retry": false}), json!({"no_own_retry": "true"})] {
            assert_eq!(OutputOptions::for_place(&v).reconnect_settings(), (20, 2));
        }
        let args = json!({"no_own_retry": true, "video_kbps": 5000, "audio_kbps": 128});
        let managed = OutputOptions::for_place(&args);
        assert_eq!(managed.reconnect_settings(), (0, 0));
        assert_eq!((managed.video_kbps, managed.audio_kbps), (Some(5000), Some(128)));
    }

    #[test]
    fn a_place_gets_what_streaming_services_ask_for() {
        let given = OutputOptions::for_place(
            &json!({"bind_ip":"192.0.2.7","video_kbps":6000,"audio_kbps":128,"encoder":{"tune":"zerolatency"}}),
        );
        assert_eq!(given.bind_ip.as_deref(), Some("192.0.2.7"));
        assert_eq!(given.audio_kbps, Some(128));
        let (id, settings) = given.video(&own("amd_amf_hevc", "CQP"));
        assert_eq!(id, "amd_amf_h264");
        assert_eq!(settings["rate_control"], "CBR");
        assert_eq!(settings["bitrate"], 6000);
        assert_eq!(settings["keyint_sec"], 2);
        assert_eq!(settings["tune"], "zerolatency");
        // Without a bitrate for the stream it stays the one of the recording.
        let given = OutputOptions::for_place(&json!({"bind_ip":"","video_kbps":0}));
        assert!(given.bind_ip.is_none() && given.pair.is_none());
        assert_eq!(given.audio_kbps, Some(160));
        let (id, settings) = given.video(&own("obs_x264", "VBR"));
        assert_eq!((id.as_str(), &settings["bitrate"]), ("obs_x264", &json!(12_000)));
        assert_eq!(settings["rate_control"], "CBR");
    }
}
