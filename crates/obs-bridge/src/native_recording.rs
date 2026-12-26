//! libobs emits its stop code only on the output's stop signal. The active flag
//! can clear before or after the signal and never distinguishes success from loss.
use super::*;
use crate::places::Road;
use std::{
    ffi::c_char,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, OnceLock, PoisonError,
    },
};

type ReadData =
    unsafe extern "C" fn(*const ffi::calldata_t, *const c_char, *mut c_void, usize) -> bool;
type ReadString =
    unsafe extern "C" fn(*const ffi::calldata_t, *const c_char, *mut *const c_char) -> bool;
type Connection = unsafe extern "C" fn(
    *mut ffi::signal_handler_t,
    *const c_char,
    ffi::signal_callback_t,
    *mut c_void,
);

#[derive(Debug)]
struct StopSignal {
    code: Option<i32>,
    requested: bool,
    detail: Option<String>,
    at: Instant,
    stopped_utc: chrono::DateTime<Utc>,
}

impl StopSignal {
    fn failure(&self, last_error: Option<&str>) -> Option<RecordingInterruption> {
        let detail = self
            .detail
            .as_deref()
            .or(last_error)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let reason = match self.code {
            Some(0) if self.requested && detail.is_none() => return None,
            Some(0) if self.requested => "The recorder reported an error",
            Some(0) => "Recording stopped unexpectedly",
            Some(ffi::OBS_OUTPUT_NO_SPACE) => {
                "Recording stopped because the disk is full. Free space before recording again"
            }
            Some(ffi::OBS_OUTPUT_BAD_PATH) => {
                "The recording location is unavailable or not writable"
            }
            Some(ffi::OBS_OUTPUT_ENCODE_ERROR) => "The recording encoder failed",
            Some(ffi::OBS_OUTPUT_UNSUPPORTED) => "The recording format is unsupported",
            Some(_) => "Recording failed",
            None => "The recorder did not confirm a successful stop",
        };
        let mut error = String::from(reason);
        if let Some(code) = self.code.filter(|code| *code != 0) {
            error.push_str(&format!(" (OBS {code})"));
        }
        error.push('.');
        if let Some(detail) = detail {
            error.push(' ');
            error.push_str(detail);
        }
        Some(RecordingInterruption {
            error,
            at: self.at,
            stopped_utc: self.stopped_utc,
        })
    }
}

// The callback sees only this stable allocation. No output, encoder or backend
// pointer crosses into the muxer's worker thread. Hardware access stays on the owner.
struct State {
    read_data: ReadData,
    read_string: ReadString,
    requested: AtomicBool,
    stop: OnceLock<StopSignal>,
    inactive: OnceLock<RecordingInterruption>,
    /// Only a place that is streamed to moves on it. Never held during an engine call.
    road: Mutex<Road>,
}

impl State {
    fn road(&self) -> MutexGuard<'_, Road> {
        self.road.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn interruption(&self, active: bool) -> Option<RecordingInterruption> {
        if let Some(stop) = self.stop.get() {
            let mut issue = stop.failure(None)?;
            // Do not advance the timer if deactivation preceded a late signal.
            if let Some(first) = self.inactive.get().filter(|first| first.at < issue.at) {
                issue.at = first.at;
                issue.stopped_utc = first.stopped_utc;
            }
            return Some(issue);
        }
        if !active && !self.requested.load(Ordering::Acquire) {
            return Some(self.inactive.get_or_init(|| RecordingInterruption::now(
                "Recording stopped unexpectedly. Check the output file and available disk space.".into()
            )).clone());
        }
        None
    }
}

// SAFETY: libobs owns params and all of its strings only until this callback
// returns. Read a signed 64-bit calldata integer and copy the message here.
unsafe extern "C" fn stopped(data: *mut c_void, params: *mut ffi::calldata_t) {
    if data.is_null() || params.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        let state = unsafe { &*data.cast::<State>() };
        let requested = state.requested.load(Ordering::Acquire);
        let at = Instant::now();
        let stopped_utc = Utc::now();
        let mut raw: i64 = 0;
        let code = unsafe {
            (state.read_data)(
                params,
                c"code".as_ptr(),
                ptr::addr_of_mut!(raw).cast(),
                std::mem::size_of::<i64>(),
            )
        }
        .then(|| i32::try_from(raw).ok())
        .flatten();
        let mut detail = ptr::null();
        let present = unsafe { (state.read_string)(params, c"last_error".as_ptr(), &mut detail) };
        let detail = (present && !detail.is_null())
            .then(|| unsafe { CStr::from_ptr(detail).to_string_lossy().trim().to_owned() })
            .filter(|s| !s.is_empty());
        state.road().stopped(code, detail.as_deref(), at);
        // Retain the first stop, including an encoder or disk failure, on duplicate signals.
        let _ = state.stop.set(StopSignal {
            code,
            requested,
            detail,
            at,
            stopped_utc,
        });
    });
}

unsafe extern "C" fn arrived(data: *mut c_void, _: *mut ffi::calldata_t) {
    if !data.is_null() {
        let _ = std::panic::catch_unwind(|| {
            let state = unsafe { &*data.cast::<State>() };
            state.road().arrived(Instant::now());
        });
    }
}
unsafe extern "C" fn dropped(data: *mut c_void, _: *mut ffi::calldata_t) {
    if !data.is_null() {
        let _ = std::panic::catch_unwind(|| {
            let state = unsafe { &*data.cast::<State>() };
            state.road().dropped(Instant::now());
        });
    }
}
type Callback = unsafe extern "C" fn(*mut c_void, *mut ffi::calldata_t);
/// What an output that sends to a server says besides its end.
const WAY: [(&CStr, Callback); 3] = [
    (c"start", arrived),
    (c"reconnect", dropped),
    (c"reconnect_success", arrived),
];

pub(super) struct Watch {
    signals: *mut ffi::signal_handler_t,
    disconnect: Connection,
    follows: bool,
    state: Box<State>,
    pub(super) clock: Option<native_isolation::Observer>,
}

impl Watch {
    pub(super) fn connect(lib: &ffi::ObsLibrary, output: *mut ffi::obs_output_t) -> Result<Self> {
        let handler = optional!(lib, obs_output_get_signal_handler);
        let connect = optional!(lib, signal_handler_connect);
        let signals = unsafe { handler(output) };
        if signals.is_null() {
            return Err(Error::Native("Cannot monitor recording completion.".into()));
        }
        let watch = Self {
            signals,
            disconnect: optional!(lib, signal_handler_disconnect),
            follows: false,
            clock: None,
            state: Box::new(State {
                read_data: optional!(lib, calldata_get_data),
                read_string: optional!(lib, calldata_get_string),
                requested: AtomicBool::new(false),
                stop: OnceLock::new(),
                inactive: OnceLock::new(),
                road: Mutex::new(Road::new(Instant::now())),
            }),
        };
        unsafe { connect(watch.signals, c"stop".as_ptr(), Some(stopped), watch.data()) };
        Ok(watch)
    }
    /// For a place that is streamed to. Connect before the output starts: it can
    /// be over when the start returns.
    pub(super) fn follow(&mut self, lib: &ffi::ObsLibrary) -> Result<()> {
        let connect = optional!(lib, signal_handler_connect);
        self.follows = true;
        for (name, callback) in WAY {
            unsafe { connect(self.signals, name.as_ptr(), Some(callback), self.data()) };
        }
        Ok(())
    }
    pub(super) fn road(&self) -> Road {
        self.state.road().clone()
    }
    /// The end that comes next is what the person asked for. True when the
    /// picture was arriving there.
    pub(super) fn ask(&self) -> bool {
        self.state.requested.store(true, Ordering::Release);
        self.state.road().ask(Instant::now())
    }
    pub(super) fn congested(&self, yes: bool, now: Instant) {
        self.state.road().congested(yes, now);
    }

    fn data(&self) -> *mut c_void {
        ptr::from_ref(self.state.as_ref()).cast_mut().cast()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // libobs serializes disconnect with the callback under the signal mutex.
        // Output drops this watch before releasing the handler or unloading the DLL.
        unsafe { (self.disconnect)(self.signals, c"stop".as_ptr(), Some(stopped), self.data()) }
        for (name, callback) in WAY.into_iter().filter(|_| self.follows) {
            unsafe { (self.disconnect)(self.signals, name.as_ptr(), Some(callback), self.data()) }
        }
    }
}

impl Output {
    pub(super) fn interruption(&self) -> Option<RecordingInterruption> {
        let watch = self.watch.as_ref()?;
        let active = unsafe { (self.lib.obs_output_active)(self.raw) };
        watch.state.interruption(active)
    }

    pub(super) fn stop_confirmed(&self) -> bool {
        self.watch.as_ref().is_some_and(|watch| watch.state.stop.get().is_some())
            && !unsafe { (self.lib.obs_output_active)(self.raw) }
    }

    pub(super) fn request_stop(&self) -> Result<()> {
        let state = &self
            .watch
            .as_ref()
            .ok_or_else(|| Error::Native("Missing recording stop monitor.".into()))?
            .state;
        let active = || unsafe { (self.lib.obs_output_active)(self.raw) };
        // Never replace an unsolicited stop with a second, operator-issued stop.
        if active()
            && state.stop.get().is_none()
            && state.inactive.get().is_none()
            && !state.requested.swap(true, Ordering::AcqRel)
        {
            unsafe { (self.lib.obs_output_stop)(self.raw) };
        }
        Ok(())
    }

    fn drain(&self) -> Result<()> {
        self.drain_by(Instant::now() + Duration::from_secs(15))
    }

    pub(super) fn drain_by(&self, deadline: Instant) -> Result<()> {
        self.request_stop()?;
        let state = &self.watch.as_ref().unwrap().state;
        let active = || unsafe { (self.lib.obs_output_active)(self.raw) };
        while active() {
            if Instant::now() >= deadline {
                let message = state
                    .interruption(true)
                    .map(|issue| issue.error + " ")
                    .unwrap_or_default()
                    + "Recording is still finalizing. Retry Stop.";
                return Err(Error::RecordingPending {
                    active: true,
                    message,
                });
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // OBS may announce deactivation before it emits stop. A missing stop
        // confirmation is a failure even if partial bytes exist on disk.
        let deadline = deadline.min(Instant::now() + Duration::from_millis(500));
        while state.stop.get().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let ptr = unsafe { (self.lib.obs_output_get_last_error)(self.raw) };
        let detail =
            (!ptr.is_null()).then(|| unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() });
        let missing = StopSignal {
            code: None,
            requested: false,
            detail: None,
            at: Instant::now(),
            stopped_utc: Utc::now(),
        };
        if let Some(failure) = state
            .stop
            .get()
            .unwrap_or(&missing)
            .failure(detail.as_deref())
        {
            return Err(Error::Native(failure.error));
        }
        Ok(())
    }
}

impl LibObsBackend {
    pub(super) fn finish_recording(&mut self) -> Result<()> {
        let retry_remux = self.output.is_none();
        if let Some(output) = self.output.as_ref() {
            self.request_isolated_stop();
            let result = output.drain();
            if matches!(&result, Err(Error::RecordingPending { .. })) {
                return result;
            }
            // Output::drop releases the muxer and joins all outstanding writes.
            // Never inspect a half-written file, even when the signal said success.
            let timing = native_isolation::output_samples(output);
            drop(self.output.take());
            self.end_isolated(timing, result.is_ok());
            if let Err(error) = result {
                self.features.recording_path = None;
                return Err(error);
            }
        }

        let (path, approved) = self
            .features
            .recording_path
            .take()
            .ok_or_else(|| Error::State("no recording output".into()))?;
        if recording::authorized_parent(&path)? != approved {
            return Err(Error::Native(
                "The recording folder changed during capture. Check the original location.".into(),
            ));
        }
        recording::verify_media(&path)?;
        let remux = retry_remux
            || (self.features.encoder.auto_remux
                && path
                    .extension()
                    .is_some_and(|ext| ext == "mkv" || ext == "mov"));
        if remux {
            let result = recording::publish_mp4(&path, &approved, |target| {
                self.remux_recording(&path, target)
            });
            if let Err(error) = result {
                self.features.recording_path = Some((path, approved));
                return Err(Error::RecordingPending {
                    active: false,
                    message: format!(
                        "The original recording was kept. {error}. Retry Stop to finish the MP4."
                    ),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Data {
        code: i64,
        detail: CString,
    }

    unsafe extern "C" fn read_data(
        data: *const ffi::calldata_t,
        key: *const c_char,
        out: *mut c_void,
        bytes: usize,
    ) -> bool {
        if bytes != 8 || unsafe { CStr::from_ptr(key) } != c"code" {
            return false;
        }
        unsafe { out.cast::<i64>().write((*data.cast::<Data>()).code) }
        true
    }

    unsafe extern "C" fn read_string(
        data: *const ffi::calldata_t,
        key: *const c_char,
        out: *mut *const c_char,
    ) -> bool {
        if unsafe { CStr::from_ptr(key) } != c"last_error" {
            return false;
        }
        unsafe { out.write((*data.cast::<Data>()).detail.as_ptr()) }
        true
    }

    fn watch(requested: bool) -> State {
        State {
            read_data,
            read_string,
            requested: AtomicBool::new(requested),
            stop: OnceLock::new(),
            inactive: OnceLock::new(),
            road: Mutex::new(Road::new(Instant::now())),
        }
    }

    fn emit(state: &State, code: i64, detail: &str) {
        let mut args = Data {
            code,
            detail: CString::new(detail).unwrap(),
        };
        unsafe {
            stopped(
                ptr::from_ref(state).cast_mut().cast(),
                ptr::from_mut(&mut args).cast(),
            )
        };
    }

    #[test]
    fn first_signal_preserves_disk_error_and_freezes_even_if_still_active() {
        let state = watch(false);
        assert!(state.interruption(true).is_none());
        emit(&state, -7, "Write failed on volume 2");
        let stopped = state.interruption(true).unwrap();
        assert!(stopped.error.contains("disk is full"));
        assert!(stopped.error.contains("Write failed on volume 2"));
        state.requested.store(true, Ordering::Release);
        emit(&state, 0, "");
        let again = state.interruption(false).unwrap();
        assert_eq!(again.error, stopped.error);
        assert_eq!(again.at, stopped.at);
    }

    #[test]
    fn explicit_stop_requires_success_code_and_no_output_error() {
        let state = watch(true);
        emit(&state, 0, "");
        assert!(state.interruption(false).is_none());
        assert!(state
            .stop
            .get()
            .unwrap()
            .failure(Some("muxer failed"))
            .is_some());
        for (code, error) in [
            (0, "Could not flush"),
            (-8, ""),
            (-1, ""),
            (-4, ""),
            (-128, ""),
            (i64::MAX, ""),
        ] {
            let state = watch(true);
            emit(&state, code, error);
            let issue = state.interruption(false).unwrap();
            assert!(issue.error.contains(error));
        }
        let state = watch(false);
        emit(&state, 0, "");
        assert!(state
            .interruption(false)
            .unwrap()
            .error
            .contains("unexpectedly"));
    }

    #[test]
    fn delayed_signal_improves_specific_error_without_moving_cut() {
        let state = watch(false);
        let first = state.interruption(false).unwrap();
        emit(&state, -8, "Encoder queue failed");
        let later = state.interruption(false).unwrap();
        assert_eq!(first.at, later.at);
        assert_eq!(first.stopped_utc, later.stopped_utc);
        assert!(later.error.contains("Encoder queue failed"));
    }

    #[cfg(windows)]
    fn probe_take(path: &Path, kind: &str, expected_ms: u64) -> Result<f64> {
        use std::os::windows::process::CommandExt;

        let mut header = [0_u8; 8];
        std::io::Read::read_exact(&mut std::fs::File::open(path)?, &mut header)?;
        if kind == "mp4" {
            assert_eq!(&header[4..], b"ftyp");
        } else {
            assert_eq!(&header[..4], &[0x1a, 0x45, 0xdf, 0xa3]);
        }
        let ffprobe =
            std::env::var_os("LOGICCUT_TEST_FFPROBE").unwrap_or_else(|| "ffprobe.exe".into());
        let output = std::process::Command::new(ffprobe)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW for this test-only process
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=format_name,duration,size:stream=codec_name,codec_type,width,height",
                "-of",
                "json",
            ])
            .arg(path)
            .output()?;
        assert!(
            output.status.success(),
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout)?;
        let format = &report["format"];
        let duration = format["duration"].as_str().unwrap().parse::<f64>().unwrap();
        let bytes = format["size"].as_str().unwrap().parse::<u64>().unwrap();
        assert_eq!(bytes, std::fs::metadata(path)?.len());
        assert!(format["format_name"]
            .as_str()
            .unwrap()
            .split(',')
            .any(|n| n == kind));
        assert!(
            duration.is_finite()
                && duration > 0.4
                && (duration * 1000.0 - expected_ms as f64).abs() < 750.0,
            "unexpected {kind} duration {duration} for {expected_ms} ms"
        );
        let streams = report["streams"].as_array().unwrap();
        assert!(streams.iter().any(|s| s["codec_type"] == "video"
            && s["codec_name"] == "h264"
            && s["width"] == 640
            && s["height"] == 360));
        assert!(streams
            .iter()
            .any(|s| s["codec_type"] == "audio" && s["codec_name"] == "aac"));
        eprintln!("ffprobe {kind} {bytes} bytes, {duration:.3}s H.264 640x360 + AAC");
        Ok(duration)
    }

    /// Isolated libobs, synthetic color, software encoder and no capture devices.
    /// Only the output's stop code is injected. Real muxer, callback and disk I/O.
    #[cfg(windows)]
    #[test]
    #[ignore = "Uses isolated libobs and x264. Run alone in the native verification slot."]
    fn interrupted_x264_recovers_without_false_success() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut paths = ffi::ObsRuntimePaths::discover()?;
        // Run this ignored test alone. Catch writes from native helpers as well
        // as Rust and restore the process directory even if an assertion fails.
        struct Restore(std::path::PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = std::env::set_current_dir(&self.0);
            }
        }
        let sandbox = dir.path().join("cwd");
        std::fs::create_dir(&sandbox)?;
        let previous = Restore(std::env::current_dir()?);
        std::env::set_current_dir(&sandbox)?;
        paths.plugins.retain(|plugin| {
            matches!(
                plugin.name.as_str(),
                "obs-ffmpeg" | "obs-x264" | "image-source" | "obs-outputs"
            )
        });
        let mut studio = ObsController::new(LibObsBackend::new(paths)?);
        let scene = studio.create_scene("Synthetic")?;
        studio.add_source(
            &scene.id,
            "Color chart",
            SourceKind::Color,
            json!({"width":640,"height":360,"color":0xFF4A73B4u32}),
        )?;
        let config = |name: &str| RecordingConfig {
            output_path: dir.path().join(name),
            container: RecordingContainer::Mkv,
            encoder: VideoEncoder::X264,
            audio_tracks: vec![1],
            fps: 30,
            resolution: [640, 360],
        };
        studio.backend_mut().features.encoder.auto_remux = true;
        let broken = config("interrupted.mkv");
        studio.start_recording(broken.clone())?;
        std::thread::sleep(Duration::from_millis(1200));
        assert!(studio.recording_status().unwrap().active);
        {
            let output = studio.backend().output.as_ref().unwrap();
            let set = optional!(output.lib, obs_output_set_last_error);
            let stop = optional!(output.lib, obs_output_signal_stop);
            unsafe {
                set(output.raw, c"Test volume is full".as_ptr());
                stop(output.raw, ffi::OBS_OUTPUT_NO_SPACE);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        let failed = loop {
            let status = studio.recording_status().unwrap();
            if !status.active
                && status
                    .error
                    .as_deref()
                    .is_some_and(|s| s.contains("Test volume is full"))
            {
                break status;
            }
            assert!(Instant::now() < deadline, "no stop signal: {status:?}");
            std::thread::sleep(Duration::from_millis(15));
        };
        assert!(failed.error.as_deref().unwrap().contains("disk is full"));
        std::thread::sleep(Duration::from_millis(160));
        assert_eq!(
            studio.recording_status().unwrap().duration_ms,
            failed.duration_ms
        );
        assert!(studio.add_marker("after stop").is_err());
        for _ in 0..2 {
            assert!(studio
                .stop_recording()
                .unwrap_err()
                .to_string()
                .contains("Test volume is full"));
        }
        assert!(!broken.manifest_path().exists());
        assert!(!broken.output_path.with_extension("mp4").exists());
        let healthy = config("recovered.mkv");
        assert!(studio.start_recording(healthy.clone())?.error.is_none());
        std::thread::sleep(Duration::from_millis(1200));

        // A competing destination must not be overwritten. Retry only the
        // conversion after moving this test-created file out of the way.
        let mp4 = healthy.output_path.with_extension("mp4");
        std::fs::write(&mp4, b"existing clip")?;
        assert!(studio.stop_recording().is_err());
        let pending = studio.recording_status().unwrap();
        assert!(!pending.active && pending.finalize_pending);
        assert_eq!(std::fs::read(&mp4)?, b"existing clip");
        assert!(!healthy.manifest_path().exists());
        std::fs::rename(&mp4, dir.path().join("previous.mp4"))?;
        let saved = studio.stop_recording()?;
        assert!(!saved.active && saved.error.is_none() && !saved.finalize_pending);
        assert_eq!(pending.duration_ms, saved.duration_ms);
        assert!(healthy.manifest_path().is_file());
        let mkv_time = probe_take(&healthy.output_path, "matroska", saved.duration_ms)?;
        let mp4_time = probe_take(&mp4, "mp4", saved.duration_ms)?;
        assert!((mkv_time - mp4_time).abs() < 0.25);
        eprintln!(
            "x264 interrupted at {} ms. Recovery and MP4 retry complete.",
            failed.duration_ms
        );
        for (name, container) in [
            ("direct.mp4", RecordingContainer::Mp4),
            ("hybrid.mp4", RecordingContainer::HybridMp4),
        ] {
            let mut direct = config(name);
            direct.container = container;
            studio.start_recording(direct.clone())?;
            std::thread::sleep(Duration::from_millis(1200));
            let saved = studio.stop_recording()?;
            assert!(!saved.active && !saved.finalize_pending && saved.error.is_none());
            assert!(direct.manifest_path().is_file());
            eprintln!("Verifying {name}");
            probe_take(&direct.output_path, "mp4", saved.duration_ms)?;
        }
        drop(studio);
        drop(previous);
        assert_eq!(
            std::fs::read_dir(&sandbox)?.count(),
            0,
            "Unexpected working-directory write"
        );
        Ok(())
    }
}
