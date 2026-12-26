//! A delay between the program and its viewers.
//!
//! One pair of encoders fills a hold in memory. Every place connects at once, and its packets are
//! exchanged in the last moment before they leave: for older ones, or for the card. `delay.rs` decides
//! which. The exchange belongs to the output itself. It is there before the first packet and goes only
//! after the output is gone, so a place that was attached here can never send the present.
//!
//! The callbacks run on the engine's own threads. They hold one short lock and never call back into it.
use super::*;
use crate::delay::{Card, Show, Stamp, Us};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::atomic::{AtomicU32, Ordering},
};

type Reference = unsafe extern "C" fn(*mut ffi::encoder_packet, *mut ffi::encoder_packet);
#[cfg(test)]
type TestPacket = (u64, bool, Us, Option<Us>);
type Release = unsafe extern "C" fn(*mut ffi::encoder_packet);

/// Everything the viewers get starts with a key frame this often.
const KEY_SECONDS: u32 = 2;
/// The card is this many groups long, and then begins again.
const GROUPS: usize = 2;
/// Compressed silence is a few bytes. Anything larger has something to hear in it.
const SILENT: usize = 64;

/// One counted reference to an encoded packet.
struct Packet {
    raw: ffi::encoder_packet,
    release: Release,
}
// SAFETY: the engine counts packet references atomically and frees them on any thread. The encoder
// pointer inside is never followed.
unsafe impl Send for Packet {}
unsafe impl Sync for Packet {}
impl Packet {
    /// # Safety
    /// `from` is a live packet, and both functions come from the library that made it.
    unsafe fn hold(from: *mut ffi::encoder_packet, reference: Reference, release: Release) -> Self {
        let mut raw: ffi::encoder_packet = unsafe { std::mem::zeroed() };
        unsafe { reference(&mut raw, from) };
        Self { raw, release }
    }
}
impl Drop for Packet {
    fn drop(&mut self) {
        unsafe { (self.release)(&mut self.raw) }
    }
}
fn stamp(p: &ffi::encoder_packet) -> Stamp {
    Stamp { dts: p.dts, pts: p.pts, at: p.sys_dts_usec, key: p.keyframe, size: p.size }
}
fn is_video(p: &ffi::encoder_packet) -> bool {
    p.type_ == ffi::OBS_ENCODER_VIDEO
}

struct Shared {
    show: Mutex<Show<Packet>>,
    reference: Reference,
    release: Release,
    /// Leaves if anything at all goes wrong: one picture of the card, and silence.
    spare: [Packet; 2],
    faults: AtomicU32,
    #[cfg(test)]
    log: Mutex<Vec<TestPacket>>,
}
struct Slot {
    shared: Arc<Shared>,
    id: u64,
}
/// Lives in the output it belongs to, and is dropped after it.
pub(super) struct Attached(Box<Slot>);
impl Drop for Attached {
    fn drop(&mut self) {
        if let Ok(mut show) = self.0.shared.show.lock() {
            show.remove(self.0.id);
        }
    }
}

/// From the encoders into the hold.
unsafe extern "C" fn arrive(
    _: *mut ffi::obs_output_t,
    packet: *mut ffi::encoder_packet,
    _: *mut ffi::encoder_packet_time,
    data: *mut c_void,
) {
    if packet.is_null() || data.is_null() {
        return;
    }
    let shared = unsafe { &*data.cast::<Shared>() };
    let kept = unsafe { Packet::hold(packet, shared.reference, shared.release) };
    let (at, video) = (stamp(&kept.raw), is_video(&kept.raw));
    let old = catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut show) = shared.show.lock() else { return vec![] };
        if video {
            show.feed_video(at, kept)
        } else {
            show.feed_sound(at, kept);
            vec![]
        }
    }));
    // Freed here, after the lock is open again.
    drop(old);
}

/// From the hold to a place. Whatever happens in here, the packet that came in does not leave.
unsafe extern "C" fn leave(
    _: *mut ffi::obs_output_t,
    packet: *mut ffi::encoder_packet,
    _: *mut ffi::encoder_packet_time,
    data: *mut c_void,
) {
    if packet.is_null() || data.is_null() {
        return;
    }
    let slot = unsafe { &*data.cast::<Slot>() };
    let shared = &slot.shared;
    let own = unsafe { *packet };
    let (at, video) = (stamp(&own), is_video(&own));
    // First the present is let go. From here on it cannot leave any more.
    unsafe { (shared.release)(packet) };
    let picked = catch_unwind(AssertUnwindSafe(|| {
        let mut show = shared.show.lock().ok()?;
        let q = if video { show.video(slot.id, at) } else { show.sound(slot.id, at) };
        unsafe { (shared.reference)(packet, ptr::from_ref(&q.packet.raw).cast_mut()) };
        Some((q.stamp, q.held))
    }));
    let (from, _held) = match picked {
        Ok(Some(found)) => found,
        _ => {
            shared.faults.fetch_add(1, Ordering::Relaxed);
            let spare = &shared.spare[usize::from(!video)];
            unsafe { (shared.reference)(packet, ptr::from_ref(&spare.raw).cast_mut()) };
            (stamp(&spare.raw), false)
        }
    };
    // The contents changed, the place in the stream did not.
    let p = unsafe { &mut *packet };
    p.dts = own.dts;
    p.pts = own.dts + (from.pts - from.dts);
    p.dts_usec = own.dts_usec;
    p.sys_dts_usec = own.sys_dts_usec;
    p.timebase_num = own.timebase_num;
    p.timebase_den = own.timebase_den;
    p.track_idx = own.track_idx;
    p.encoder = own.encoder;
    p.type_ = own.type_;
    #[cfg(test)]
    if let Ok(mut log) = shared.log.lock() {
        log.push((slot.id, video, at.at, _held.then_some(from.at)));
    }
}

/// How the viewers' picture and sound are made. The card must be made in exactly the same way.
#[derive(Clone, PartialEq)]
struct Spec {
    encoder: String,
    picture: Value,
    sound: Value,
    video: [u32; 6],
}
type Pair = [*mut ffi::obs_encoder_t; 2];

/// What a stream needs to know about its picture and sound before the first packet.
fn headers(lib: &ffi::ObsLibrary, pair: &[*mut ffi::obs_encoder_t]) -> Result<[Vec<u8>; 2]> {
    let read = optional!(lib, obs_encoder_get_extra_data);
    let one = |encoder| {
        let (mut data, mut size) = (ptr::null_mut(), 0);
        let known = unsafe { read(encoder, &mut data, &mut size) } && !data.is_null() && size > 0;
        // SAFETY: the encoder owns the bytes and keeps them as long as it runs. They are copied here.
        known.then(|| unsafe { std::slice::from_raw_parts(data, size) }.to_vec())
    };
    match pair {
        [picture, sound] => one(*picture).zip(one(*sound)).map(|(a, b)| [a, b]),
        _ => None,
    }
    .ok_or_else(|| Error::State("The encoders are not ready yet.".into()))
}

/// The private picture that becomes the card. Nothing of it can be seen in the program.
struct Stage {
    lib: Arc<ffi::ObsLibrary>,
    view: *mut ffi::obs_view_t,
    added: bool,
    scene: *mut ffi::obs_scene_t,
}
impl Stage {
    fn new(backend: &LibObsBackend, file: Option<&Path>) -> Result<(Self, *mut ffi::video_t)> {
        let lib = backend.lib.clone();
        let mut info: ffi::obs_video_info = unsafe { std::mem::zeroed() };
        if !unsafe { optional!(lib, obs_get_video_info)(&mut info) } {
            return Err(Error::Native("The picture size is not known yet.".into()));
        }
        // Checked before anything is made, so that nothing is left behind.
        let (create, bind, add) =
            (optional!(lib, obs_view_create), optional!(lib, obs_view_set_source), optional!(lib, obs_view_add2));
        let private = optional!(lib, obs_source_create_private);
        let (_, _) = (optional!(lib, obs_view_remove), optional!(lib, obs_view_destroy));
        let scene = unsafe { optional!(lib, obs_scene_create_private)(c"LogicCut delay card".as_ptr()) };
        if scene.is_null() {
            return Err(Error::Native("The card could not be made.".into()));
        }
        let mut stage = Self { lib: lib.clone(), view: ptr::null_mut(), added: false, scene };
        let size = [info.base_width as f32, info.base_height as f32];
        let place = |kind: &CStr, settings: Value| -> Result<()> {
            let data = Data::new(&lib, &settings)?;
            let source = unsafe { private(kind.as_ptr(), c"LogicCut delay card".as_ptr(), data.raw) };
            let source = Owned::new(source, lib.obs_source_release);
            if source.raw.is_null() {
                return Err(Error::Native("The card could not be drawn.".into()));
            }
            if unsafe { optional!(lib, obs_source_get_width)(source.raw) } == 0 {
                return Err(Error::Invalid("This picture could not be opened. Choose another one.".into()));
            }
            let item = unsafe { (lib.obs_scene_add)(scene, source.raw) };
            if item.is_null() {
                return Err(Error::Native("The card could not be drawn.".into()));
            }
            unsafe {
                (lib.obs_sceneitem_set_bounds)(item, &vec2(size));
                (lib.obs_sceneitem_set_bounds_type)(item, ffi::OBS_BOUNDS_SCALE_INNER);
            }
            Ok(())
        };
        place(
            c"color_source_v3",
            json!({"width":info.base_width,"height":info.base_height,"color":0xFF17_1414u32}),
        )?;
        if let Some(file) = file {
            place(c"image_source", json!({"file":file.to_string_lossy().replace('\\', "/")}))?;
        }
        stage.view = unsafe { create() };
        if stage.view.is_null() {
            return Err(Error::Native("The card could not be shown.".into()));
        }
        let video = unsafe {
            bind(stage.view, 0, (lib.obs_scene_get_source)(scene));
            add(stage.view, &mut info)
        };
        if video.is_null() {
            return Err(Error::Native("The card could not be shown.".into()));
        }
        stage.added = true;
        Ok((stage, video))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let api = &self.lib.optional;
        unsafe {
            if !self.view.is_null() {
                if let Some(bind) = api.obs_view_set_source {
                    bind(self.view, 0, ptr::null_mut());
                }
                if let Some(remove) = api.obs_view_remove.filter(|_| self.added) {
                    remove(self.view);
                }
                if let Some(destroy) = api.obs_view_destroy {
                    destroy(self.view);
                }
            }
            (self.lib.obs_scene_release)(self.scene);
        }
    }
}

struct Gather {
    packets: Mutex<[Vec<Packet>; 2]>,
    reference: Reference,
    release: Release,
}
unsafe extern "C" fn gather(
    _: *mut ffi::obs_output_t,
    packet: *mut ffi::encoder_packet,
    _: *mut ffi::encoder_packet_time,
    data: *mut c_void,
) {
    if packet.is_null() || data.is_null() {
        return;
    }
    let to = unsafe { &*data.cast::<Gather>() };
    let kept = unsafe { Packet::hold(packet, to.reference, to.release) };
    if let Ok(mut all) = to.packets.lock() {
        let list = &mut all[usize::from(!is_video(&kept.raw))];
        // Enough for the card, even if nobody comes to fetch it.
        if list.len() < 4096 {
            list.push(kept);
        }
    }
}

/// The card while it is being made. Its encoders stop before the picture they read from goes away.
struct Making {
    output: Output,
    gathered: Box<Gather>,
    _stage: Stage,
    spec: Spec,
    since: Instant,
}
struct Ready {
    groups: Vec<Vec<Packet>>,
    silence: Vec<Packet>,
    headers: [Vec<u8>; 2],
    spec: Spec,
}
impl Making {
    /// The card needs a few key frames, so it is ready after about six seconds.
    fn ready(&self) -> Result<Option<Ready>> {
        let mut all = self.gathered.packets.lock().map_err(|_| Error::Native("The card was lost.".into()))?;
        let keys: Vec<usize> = (0..all[0].len()).filter(|n| all[0][*n].raw.keyframe).collect();
        // The first group is left out. An encoder that has just begun makes its worst pictures there.
        if keys.len() < GROUPS + 2 || all[1].len() < 60 {
            return if self.since.elapsed() > Duration::from_secs(30) {
                Err(Error::Native("The card could not be made. The PC may be too busy.".into()))
            } else {
                Ok(None)
            };
        }
        let headers = headers(&self.output.lib, &self.output.encoders)?;
        let silence: Vec<Packet> = all[1].drain(20..60).collect();
        if silence.iter().any(|p| p.raw.size > SILENT) {
            return Err(Error::State("The card's sound is not silent. Free one sound track and try again.".into()));
        }
        let mut pictures = std::mem::take(&mut all[0]);
        let mut groups = vec![];
        for g in (1..=GROUPS).rev() {
            pictures.truncate(keys[g + 1]);
            groups.push(pictures.split_off(keys[g]));
        }
        groups.reverse();
        Ok(Some(Ready { groups, silence, headers, spec: self.spec.clone() }))
    }
}

/// The delay while it is in use. The feeder goes first, then the hold it fills.
struct Live {
    feeder: Output,
    shared: Arc<Shared>,
    next: u64,
}
#[derive(Default)]
pub(super) struct Delay {
    making: Option<Making>,
    card: Option<Ready>,
    live: Option<Live>,
}
impl Delay {
    pub(super) fn feeder(&self) -> Option<&Output> {
        self.live.as_ref().map(|live| &live.feeder)
    }
    pub(super) fn on(&self) -> bool {
        self.live.is_some()
    }
    /// Stops making a card. The program's picture size cannot change while its encoders run.
    pub(super) fn cancel(&mut self) {
        self.making = None;
    }
    /// Places must be gone before this. They share these encoders.
    pub(super) fn clear(&mut self) {
        self.making = None;
        self.live = None;
        self.card = None;
    }
}

impl LibObsBackend {
    fn delay_spec(&self, kbps: Option<u64>) -> Result<Spec> {
        let encoder = &self.features.encoder;
        let id = self.resolve_encoder(match encoder.encoder_id.as_str() {
            "amd_amf_hevc" => "amd_amf_h264",
            id => id,
        })?;
        let mut picture = json!({"rate_control":"CBR","bitrate":kbps.unwrap_or(encoder.bitrate_kbps.into()),
            "preset":encoder.preset,"keyint_sec":KEY_SECONDS,"disable_scenecut":true});
        if id == "obs_x264" {
            picture["x264opts"] = json!("scenecut=0");
        }
        let mut v: ffi::obs_video_info = unsafe { std::mem::zeroed() };
        if !unsafe { optional!(self.lib, obs_get_video_info)(&mut v) } {
            return Err(Error::Native("The picture size is not known yet.".into()));
        }
        Ok(Spec {
            encoder: id,
            picture,
            sound: json!({"bitrate":128}),
            video: [v.fps_num, v.fps_den, v.base_width, v.base_height, v.output_width, v.output_height],
        })
    }
    /// An output that goes nowhere, with a pair of encoders of its own.
    fn delay_output(&self, spec: &Spec, video: *mut ffi::video_t, mix: usize) -> Result<Output> {
        self.ensure_module("obs-ffmpeg")?;
        let name = c"LogicCut delay";
        let data = Data::new(&self.lib, &json!({}))?;
        let raw = unsafe { (self.lib.obs_output_create)(c"null_output".as_ptr(), name.as_ptr(), data.raw, ptr::null_mut()) };
        if raw.is_null() {
            return Err(Error::Native("A delay is not possible with this engine.".into()));
        }
        let mut out = Output {
            lib: self.lib.clone(),
            raw,
            encoders: vec![],
            service: ptr::null_mut(),
            watch: None,
            sharp: None,
            link: None,
            delay: None,
        };
        let id = c(&spec.encoder)?;
        let picture = Data::new(&self.lib, &spec.picture)?;
        let sound = Data::new(&self.lib, &spec.sound)?;
        unsafe {
            let v = (self.lib.obs_video_encoder_create)(id.as_ptr(), name.as_ptr(), picture.raw, ptr::null_mut());
            if v.is_null() {
                return Err(Error::Native("Video encoder initialization failed".into()));
            }
            out.encoders.push(v);
            (self.lib.obs_encoder_set_video)(v, video);
            (self.lib.obs_output_set_video_encoder)(raw, v);
            let a = (self.lib.obs_audio_encoder_create)(c"ffmpeg_aac".as_ptr(), name.as_ptr(), sound.raw, mix, ptr::null_mut());
            if a.is_null() {
                return Err(Error::Native("Audio encoder initialization failed".into()));
            }
            out.encoders.push(a);
            (self.lib.obs_encoder_set_audio)(a, (self.lib.obs_get_audio)());
            (self.lib.obs_output_set_audio_encoder)(raw, a, 0);
        }
        Ok(out)
    }
    fn delay_clock(&self) -> Result<Us> {
        Ok((unsafe { optional!(self.lib, os_gettime_ns)() } / 1000) as Us)
    }
    /// A sound track that nobody uses is silent.
    fn silent_mix(&self) -> usize {
        let used = self.lib.optional.obs_source_get_audio_mixers.map_or(0, |get| {
            let sounds = |s: &&*mut ffi::obs_source_t| {
                (unsafe { (self.lib.obs_source_get_output_flags)(**s) }) & ffi::OBS_SOURCE_AUDIO != 0
            };
            self.sources.values().filter(sounds).fold(0, |all, s| all | unsafe { get(*s) })
        });
        (0..ffi::MAX_AUDIO_MIXES as usize).rev().find(|n| used & (1 << n) == 0).unwrap_or(5)
    }

    fn delay_make_card(&mut self, args: &Value) -> Result<Value> {
        let spec = self.delay_spec(args["video_kbps"].as_u64())?;
        let file = args["file"].as_str().filter(|f| !f.is_empty()).map(PathBufExt::absolute).transpose()?;
        let (reference, release) =
            (optional!(self.lib, obs_encoder_packet_ref), optional!(self.lib, obs_encoder_packet_release));
        let add = optional!(self.lib, obs_output_add_packet_callback);
        self.features.delay.making = None;
        let (stage, video) = Stage::new(self, file.as_deref())?;
        let output = self.delay_output(&spec, video, self.silent_mix())?;
        let gathered = Box::new(Gather { packets: Mutex::default(), reference, release });
        let making = Making { output, gathered, _stage: stage, spec, since: Instant::now() };
        unsafe { add(making.output.raw, Some(gather), ptr::from_ref(&*making.gathered).cast_mut().cast()) };
        if !unsafe { (self.lib.obs_output_start)(making.output.raw) } {
            return Err(Error::Native(self.output_error(making.output.raw)));
        }
        self.features.delay.making = Some(making);
        Ok(json!({"card":"making"}))
    }
    /// Takes over the card as soon as it is complete.
    fn delay_poll(&mut self) -> Result<()> {
        let state = &mut self.features.delay;
        let Some(making) = &state.making else { return Ok(()) };
        match making.ready() {
            Ok(None) => Ok(()),
            Ok(Some(ready)) => {
                (state.card, state.making) = (Some(ready), None);
                Ok(())
            }
            Err(error) => {
                state.making = None;
                Err(error)
            }
        }
    }

    fn delay_begin(&mut self, args: &Value) -> Result<Value> {
        self.delay_poll()?;
        if self.features.delay.on() {
            return Err(Error::State("The delay is already on.".into()));
        }
        let spec = self.delay_spec(args["video_kbps"].as_u64())?;
        let seconds = args["seconds"].as_f64().filter(|s| s.is_finite() && *s >= 0.);
        let seconds = seconds.ok_or_else(|| Error::Invalid("Choose how long the delay is.".into()))?;
        if self.features.delay.card.as_ref().is_none_or(|card| card.spec != spec) {
            return Err(Error::State("The card is not ready yet.".into()));
        }
        let (reference, release) =
            (optional!(self.lib, obs_encoder_packet_ref), optional!(self.lib, obs_encoder_packet_release));
        let add = optional!(self.lib, obs_output_add_packet_callback);
        let feeder = self.delay_output(&spec, unsafe { (self.lib.obs_get_video)() }, 0)?;
        let ready = self.features.delay.card.take().expect("checked above");
        let again = |p: &Packet| unsafe { Packet::hold(ptr::from_ref(&p.raw).cast_mut(), reference, release) };
        let entry = |p: &Packet| (stamp(&p.raw), again(p));
        let card = Card::new(
            ready.groups.iter().map(|g| g.iter().map(entry).collect()).collect(),
            ready.silence.iter().map(entry).collect(),
        );
        let spare = [again(&ready.groups[0][0]), again(&ready.silence[0])];
        let known = ready.headers.clone();
        // The same card serves the next stream.
        self.features.delay.card = Some(ready);
        let card = card.ok_or_else(|| Error::Native("The card cannot be used with this encoder.".into()))?;
        let show = Show::new(spec.video[0], spec.video[1], card, (seconds * 1e6) as Us, self.delay_clock()?);
        let shared = Arc::new(Shared {
            show: Mutex::new(show),
            reference,
            release,
            spare,
            faults: AtomicU32::new(0),
            #[cfg(test)]
            log: Mutex::default(),
        });
        let live = Live { feeder, shared, next: 1 };
        unsafe { add(live.feeder.raw, Some(arrive), Arc::as_ptr(&live.shared).cast_mut().cast()) };
        if !unsafe { (self.lib.obs_output_start)(live.feeder.raw) } {
            return Err(Error::Native(self.output_error(live.feeder.raw)));
        }
        // A card with other headers would break the picture at every place. Then there is no delay, and
        // whoever asked for one does not go live without it.
        let until = Instant::now() + Duration::from_secs(3);
        let same = loop {
            match headers(&self.lib, &live.feeder.encoders) {
                Ok(now) => break now == known,
                Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
                Err(error) => return Err(error),
            }
        };
        if !same {
            return Err(Error::Native("The card does not fit this encoder. Choose another encoder.".into()));
        }
        self.features.delay.live = Some(live);
        Ok(json!({"on":true}))
    }

    /// The encoders that every place shares while a delay is on. The caller owns one reference to each.
    pub(super) fn delay_encoders(&self) -> Result<Pair> {
        let live = self.features.delay.live.as_ref().ok_or_else(|| Error::State("There is no delay.".into()))?;
        let get = optional!(self.lib, obs_encoder_get_ref);
        match live.feeder.encoders[..] {
            [v, a] => Ok(unsafe { [get(v), get(a)] }),
            _ => Err(Error::Native("The delay has no encoders.".into())),
        }
    }
    /// Must come before the output starts. After this it can only send what the delay allows.
    pub(super) fn delay_attach(&mut self, out: &mut Output) -> Result<()> {
        let add = optional!(self.lib, obs_output_add_packet_callback);
        let live = self.features.delay.live.as_mut().ok_or_else(|| Error::State("There is no delay.".into()))?;
        if out.delay.is_some() || unsafe { (self.lib.obs_output_active)(out.raw) } {
            return Err(Error::State("This place is already sending.".into()));
        }
        let id = live.next;
        live.next += 1;
        live.shared.show.lock().map_err(|_| Error::Native("The delay stopped working.".into()))?.add(id);
        let attached = Attached(Box::new(Slot { shared: live.shared.clone(), id }));
        unsafe { add(out.raw, Some(leave), ptr::from_ref(&*attached.0).cast_mut().cast()) };
        out.delay = Some(attached);
        Ok(())
    }
    /// A place that shares the encoders of the delay, ready to be started.
    pub(super) fn delay_place(&mut self, args: &Value) -> Result<Output> {
        // A late packet waits instead of being dropped: the viewers are behind anyway. The quality stays,
        // because a card made with other settings would no longer fit.
        let mut settings = json!({"drop_threshold_ms":5000,"pframe_drop_threshold_ms":6000,"dyn_bitrate":false});
        if let Some(line) = args["bind_ip"].as_str() {
            settings["bind_ip"] = json!(line);
        }
        let data = Data::new(&self.lib, &settings)?;
        let pair = self.delay_encoders()?;
        let raw = unsafe {
            (self.lib.obs_output_create)(c"rtmp_output".as_ptr(), c"LogicCut Output".as_ptr(), data.raw, ptr::null_mut())
        };
        let mut out = Output {
            lib: self.lib.clone(),
            raw,
            encoders: pair.to_vec(),
            service: ptr::null_mut(),
            watch: None,
            sharp: None,
            link: None,
            delay: None,
        };
        if raw.is_null() {
            return Err(Error::Native("Requested output is unavailable".into()));
        }
        unsafe {
            (self.lib.obs_output_set_video_encoder)(raw, pair[0]);
            (self.lib.obs_output_set_audio_encoder)(raw, pair[1], 0);
            if let Some(configure) = self.lib.optional.obs_output_set_reconnect_settings {
                configure(raw, 20, 2);
            }
        }
        drop(data);
        self.delay_attach(&mut out)?;
        Ok(out)
    }
    /// These send the present to viewers, so they are not possible together with a delay.
    pub(super) fn delay_allows(&mut self, op: &str) -> Result<()> {
        let live = ["stream", "virtual_cam"].iter().any(|n| self.features.outputs.contains_key(*n));
        let place = self.features.outputs.iter().any(|(n, o)| n.starts_with("destination:") && o.delay.is_none());
        match op {
            "start_stream" | "start_virtual_cam" if self.features.delay.on() => {
                Err(Error::State("This is not possible while a delay is on. It would show viewers the present.".into()))
            }
            "delay_begin" if live || place => {
                Err(Error::State("Stop the stream first. A delay can only begin together with a stream.".into()))
            }
            // The picture of the program changes, so a card that is being made would not fit any more.
            "configure_video" => {
                self.features.delay.cancel();
                Ok(())
            }
            _ => Ok(()),
        }
    }
    /// What the pages show next to a place.
    pub(super) fn delay_of(&self, out: &Output) -> Value {
        let (Some(at), Ok(now)) = (&out.delay, self.delay_clock()) else { return json!({}) };
        let Ok(show) = at.0.shared.show.lock() else { return json!({"card":true}) };
        show.report(at.0.id).map_or(json!({}), |r| {
            json!({"delay_s":r.delay as f64 / 1e6,"card":r.card,"viewers_see_ms":r.sees.map(|t| (now - t) / 1000),
                "connections":r.connections})
        })
    }

    pub(super) fn delay_operation(&mut self, op: &str, args: &Value) -> Result<Value> {
        match op {
            "delay_card" => return self.delay_make_card(args),
            "delay_begin" => return self.delay_begin(args),
            "delay_status" => {
                let problem = self.delay_poll().err().map(|e| e.to_string());
                let state = &self.features.delay;
                let card = match (&state.making, &state.card) {
                    (Some(_), _) => "making",
                    (None, Some(_)) => "ready",
                    _ => "none",
                };
                let mut out = json!({"card":card,"on":state.on(),"problem":problem});
                if let Some(live) = &state.live {
                    let now = self.delay_clock()?;
                    if let Ok(show) = live.shared.show.lock() {
                        out["rest_s"] = json!(show.rest(now).map(|t| t as f64 / 1e6));
                        out["paused"] = json!(show.paused());
                        out["megabytes"] = json!(show.bytes() / 1_000_000);
                    }
                    out["faults"] = json!(live.shared.faults.load(Ordering::Relaxed));
                    out["places"] = Value::Object(
                        self.features.outputs.iter().filter(|(_, o)| o.delay.is_some()).map(|(n, o)| (n.clone(), self.delay_of(o))).collect(),
                    );
                }
                return Ok(out);
            }
            "delay_close" => {
                if self.features.outputs.values().any(|o| o.delay.is_some()) {
                    return Err(Error::State("Stop the places first.".into()));
                }
                if let Some(live) = self.features.delay.live.take() {
                    unsafe { (self.lib.obs_output_stop)(live.feeder.raw) };
                    let until = Instant::now() + Duration::from_secs(3);
                    while unsafe { (self.lib.obs_output_active)(live.feeder.raw) } && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                return Ok(json!({"on":false}));
            }
            _ => {}
        }
        let now = self.delay_clock()?;
        let live = self.features.delay.live.as_ref().ok_or_else(|| Error::State("There is no delay.".into()))?;
        let mut show = live.shared.show.lock().map_err(|_| Error::Native("The delay stopped working.".into()))?;
        let seconds = || {
            let s = args["seconds"].as_f64().filter(|s| s.is_finite() && *s >= 0.);
            s.map(|s| (s * 1e6) as Us).ok_or_else(|| Error::Invalid("Choose a number of seconds.".into()))
        };
        Ok(match op {
            "delay_set" => {
                show.set_delay(seconds()?);
                json!({})
            }
            "delay_hide_last" => json!({"missed_s":show.hide_last(now, seconds()?).missed as f64 / 1e6}),
            "delay_hide_all" => {
                show.hide_all(now);
                json!({})
            }
            "delay_pause" => json!({"missed_s":show.pause(now, seconds()?).missed as f64 / 1e6}),
            "delay_resume" => {
                show.resume(now);
                json!({})
            }
            "delay_finish" => {
                show.finish(now);
                json!({"rest_s":show.rest(now).map(|t| t as f64 / 1e6)})
            }
            "delay_end_now" => {
                show.end_now(now);
                json!({})
            }
            _ => return Err(Error::Native(format!("Unknown native operation {op}"))),
        })
    }
}

struct PathBufExt;
impl PathBufExt {
    /// Only a whole path to a file that exists. Nothing relative, nothing from the network.
    fn absolute(text: &str) -> Result<std::path::PathBuf> {
        let path = std::path::PathBuf::from(text);
        if !path.is_absolute() || text.starts_with(r"\\") || text.starts_with("//") || !path.is_file() {
            return Err(Error::Invalid("This picture could not be found. Choose another one.".into()));
        }
        Ok(path)
    }
}

#[cfg(test)]
#[path = "native_delay_tests.rs"]
pub(super) mod tests;
