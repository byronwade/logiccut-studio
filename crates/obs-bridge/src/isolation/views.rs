//! One independent auxiliary mix per selected input. No program output slot,
//! existing source settings, global video mode or encoder is changed here.
use super::*;

pub(super) fn size(lib: &ffi::ObsLibrary, source: *mut ffi::obs_source_t) -> (u32, u32) {
    if source.is_null() {
        return (0, 0);
    }
    let w = lib
        .optional
        .obs_source_get_width
        .map(|f| unsafe { f(source) })
        .unwrap_or(0);
    let h = lib
        .optional
        .obs_source_get_height
        .map(|f| unsafe { f(source) })
        .unwrap_or(0);
    (w, h)
}
pub(super) fn settings(lib: &ffi::ObsLibrary) -> Result<ffi::obs_video_info> {
    let mut info: ffi::obs_video_info = unsafe { std::mem::zeroed() };
    if !unsafe { optional!(lib, obs_get_video_info)(&mut info) }
        || info.fps_den == 0
        || info.fps_num == 0
        || info.base_width == 0
        || info.base_height == 0
    {
        return Err(Error::Native("The program clock is unavailable.".into()));
    }
    Ok(info)
}
pub(super) fn frame(lib: &ffi::ObsLibrary) -> u64 {
    lib.optional
        .obs_get_video_frame_time
        .map(|get| unsafe { get() })
        .unwrap_or_default()
}

// Private OBS mixes allocate full-size render targets before encoder scaling.
// Reserve a bounded per-slot share of the base surfaces independently.
pub(super) const NATIVE_PIXELS: u64 = 7 * 4096 * 2160;
pub(super) const PIXEL_RATE: f64 = 210_000_000.;

// The same budget applies to every slot including the clean plate. Reserve
// equal bandwidth, so an early camera cannot starve every subsequent view.
pub(super) fn scale(native: [u32; 2], cap: u32, slots: usize, rate: Rate) -> Option<[u32; 2]> {
    let [w, h] = native;
    if !(16..=8192).contains(&w)
        || !(16..=8192).contains(&h)
        || !(1..=7).contains(&slots)
        || u64::from(w) * u64::from(h) > NATIVE_PIXELS / slots as u64
    {
        return None;
    }
    let max_pixels = PIXEL_RATE / slots as f64 / rate.fps();
    let s = (cap as f64 / w.max(h) as f64)
        .min((max_pixels / (w as f64 * h as f64)).sqrt())
        .min(1.);
    let size = [((w as f64 * s) as u32) & !3, ((h as f64 * s) as u32) & !1];
    (size[0] >= 16 && size[1] >= 16).then_some(size)
}

struct View {
    lib: Arc<ffi::ObsLibrary>,
    raw: *mut ffi::obs_view_t,
    added: bool,
}
impl View {
    fn open(lib: Arc<ffi::ObsLibrary>, source: *mut ffi::obs_source_t) -> Result<Self> {
        let create = optional!(lib, obs_view_create);
        let bind = optional!(lib, obs_view_set_source);
        let _ = optional!(lib, obs_view_destroy);
        let _ = optional!(lib, obs_view_remove);
        let raw = unsafe { create() };
        if raw.is_null() {
            return Err(Error::Native(
                "The private input view could not start.".into(),
            ));
        }
        // obs_view_set_source owns a ref until the AUX_VIEW is destroyed.
        unsafe { bind(raw, 0, source) };
        Ok(Self {
            lib,
            raw,
            added: false,
        })
    }
    fn disconnect(&mut self) {
        // Detach synchronously under the view channel mutex. The approved feed
        // can drain its encoders without ever rendering a replacement source.
        if let Some(bind) = self.lib.optional.obs_view_set_source {
            unsafe { bind(self.raw, 0, ptr::null_mut()) };
        }
    }
    fn video(&mut self, native: [u32; 2], encoded: [u32; 2]) -> Result<*mut ffi::video_t> {
        let mut info = settings(&self.lib)?;
        info.base_width = native[0];
        info.base_height = native[1];
        info.output_width = encoded[0];
        info.output_height = encoded[1];
        info.output_format = ffi::VIDEO_FORMAT_NV12;
        info.gpu_conversion = true;
        info.colorspace = ffi::VIDEO_CS_709;
        info.range = ffi::VIDEO_RANGE_PARTIAL;
        let video = unsafe { optional!(self.lib, obs_view_add2)(self.raw, &mut info) };
        if video.is_null() {
            return Err(Error::Native(
                "Could not allocate an isolated video surface.".into(),
            ));
        }
        self.added = true;
        Ok(video)
    }
}
impl Drop for View {
    fn drop(&mut self) {
        if self.added {
            if let Some(remove) = self.lib.optional.obs_view_remove {
                unsafe { remove(self.raw) }
            }
        }
        if let Some(destroy) = self.lib.optional.obs_view_destroy {
            unsafe { destroy(self.raw) }
        }
    }
}

fn encoder(
    backend: &LibObsBackend,
    path: &Path,
    video: *mut ffi::video_t,
    scratch: u8,
    number: u8,
) -> Result<Output> {
    let lib = &backend.lib;
    let settings = Data::new(lib, &json!({"path":path,"allow_overwrite":false}))?;
    let name = c(&format!("LogicCut isolated {number}"))?;
    let raw = unsafe {
        (lib.obs_output_create)(
            c"ffmpeg_muxer".as_ptr(),
            name.as_ptr(),
            settings.raw,
            ptr::null_mut(),
        )
    };
    if raw.is_null() {
        return Err(Error::Native("No isolated recording muxer.".into()));
    }
    let mut output = Output {
        lib: lib.clone(),
        raw,
        encoders: vec![],
        service: ptr::null_mut(),
        watch: None,
        sharp: None,
        link: None,
        delay: None,
    };
    let x264 = Data::new(
        lib,
        &json!({"rate_control":"CRF","crf":18,"keyint_sec":1,"preset":"ultrafast",
        "tune":"zerolatency","x264opts":"threads=2 bframes=0"}),
    )?;
    let aac = Data::new(lib, &json!({"bitrate":128}))?;
    unsafe {
        let picture = (lib.obs_video_encoder_create)(
            c"obs_x264".as_ptr(),
            name.as_ptr(),
            x264.raw,
            ptr::null_mut(),
        );
        if picture.is_null() {
            return Err(Error::Native("Isolated H.264 encoder unavailable.".into()));
        }
        output.encoders.push(picture);
        (lib.obs_encoder_set_video)(picture, video);
        (lib.obs_output_set_video_encoder)(raw, picture);
        // ffmpeg_muxer is OBS_OUTPUT_AV. Its audio encoder is mandatory.
        // Never borrow the master's encoder or select an extra audio bus.
        let sound = (lib.obs_audio_encoder_create)(
            c"ffmpeg_aac".as_ptr(),
            name.as_ptr(),
            aac.raw,
            usize::from(scratch - 1),
            ptr::null_mut(),
        );
        if sound.is_null() {
            return Err(Error::Native(
                "The scratch audio encoder is unavailable.".into(),
            ));
        }
        output.encoders.push(sound);
        (lib.obs_encoder_set_audio)(sound, (lib.obs_get_audio)());
        (lib.obs_output_set_audio_encoder)(raw, sound, 0);
        output.watch = Some(native_recording::Watch::connect(lib, raw)?);
        observe_output(&mut output)?;
        if !(lib.obs_output_start)(raw) {
            return Err(Error::Native("The isolated writer did not start.".into()));
        }
    }
    Ok(output)
}

pub(super) const OPERATOR_STOP: &str = "Separate feed stopped by the operator.";
pub(super) const DISCONNECTED: &str = "Input disconnected or was disabled.";
pub(super) const REPLACED: &str =
    "Source changed. The replacement is not part of this separate feed.";

pub(super) struct Camera {
    // Drop order matters. All encoders must release their video_t before
    // obs_view_remove frees the associated mix.
    output: Option<Output>,
    view: Option<View>,
    pub(super) selected: Selected,
    pub(super) original: [u32; 2],
    pub(super) encoded: [u32; 2],
    pub(super) samples: Samples,
    pub(super) cutoff: Option<u64>,
    pub(super) problem: Option<&'static str>,
    started: Option<Instant>,
    pending_loss: Option<Instant>,
    retire_requested: Option<Instant>,
    pub(super) verified: Option<files::Stamp>,
    pub(super) late: bool,
}
impl Camera {
    pub(super) fn new(selected: Selected) -> Self {
        Self {
            output: None,
            view: None,
            selected,
            original: [0; 2],
            encoded: [0; 2],
            samples: Samples::default(),
            cutoff: None,
            problem: None,
            started: None,
            pending_loss: None,
            retire_requested: None,
            verified: None,
            late: false,
        }
    }
    pub(super) fn status(&self) -> Value {
        let samples = self
            .output
            .as_ref()
            .map(output_samples)
            .unwrap_or(self.samples);
        let stopped = self.problem == Some(OPERATOR_STOP);
        let issue = if stopped { None } else { self.problem };
        let status = if stopped && self.output.is_some() {
            "finishing"
        } else if stopped {
            "stopped"
        } else if self.problem.is_some() {
            "interrupted"
        } else if self.verified.is_some() {
            "ready"
        } else if self.output.is_some() && samples.valid() {
            "recording"
        } else {
            "starting"
        };
        json!({"number":self.selected.number,"name":self.selected.name,"clean":self.selected.role==Role::Clean,
            "state":status,"resolution":self.encoded,"frames":samples.count,"late":self.late,"issue":issue,
            "canStop":self.problem.is_none()&&self.verified.is_none()})
    }
    #[cfg(all(test, windows))]
    pub(super) fn inject_writer_failure(&self) -> Result<()> {
        let output = self
            .output
            .as_ref()
            .ok_or_else(|| Error::State("Missing synthetic writer.".into()))?;
        let stop = optional!(output.lib, obs_output_signal_stop);
        unsafe { stop(output.raw, ffi::OBS_OUTPUT_NO_SPACE) };
        Ok(())
    }
    pub(super) fn pending(&self) -> bool {
        self.problem.is_none() && self.output.is_none() && self.verified.is_none()
    }
    fn current(&self, backend: &LibObsBackend) -> Option<*mut ffi::obs_source_t> {
        let p = *backend.sources.get(&self.selected.id)?;
        if p.is_null() || p as usize != self.selected.address {
            return None;
        }
        let enabled = backend.lib.optional.obs_source_enabled?;
        if !unsafe { enabled(p) }
            || backend
                .lib
                .optional
                .obs_source_removed
                .is_some_and(|get| unsafe { get(p) })
        {
            return None;
        }
        Some(p)
    }
    pub(super) fn launch(&mut self, backend: &LibObsBackend, job: &Job) -> Result<bool> {
        let source = self
            .current(backend)
            .ok_or_else(|| Error::Native("The input is unavailable.".into()))?;
        if self.view.is_none() {
            self.view = Some(View::open(backend.lib.clone(), source)?);
        }
        let (w, h) = size(&backend.lib, source);
        if w == 0 || h == 0 {
            return Ok(false);
        }
        self.original = [w, h];
        self.encoded = scale(self.original, job.limit, job.count, job.rate)
            .ok_or_else(|| Error::Native("Unsupported frame size.".into()))?;
        let path = job.files.angle(self.selected.number);
        job.files.assert_new(&path)?;
        let view = self.view.as_mut().unwrap();
        let video = view.video(self.original, self.encoded)?;
        let output = encoder(backend, &path, video, job.scratch, self.selected.number)?;
        self.started = Some(Instant::now());
        self.output = Some(output);
        Ok(true)
    }
    pub(super) fn check(&mut self, backend: &LibObsBackend, master: Samples, at: u64, step: u64) {
        if self.problem.is_some() {
            return;
        }
        let Some(output) = self.output.as_ref() else {
            return;
        };
        if output.interruption().is_some() {
            self.lose(at, "This feed stopped writing. Check the original file.");
            return;
        }
        let Some(p) = self.current(backend) else {
            self.lose(at, DISCONNECTED);
            return;
        };
        let (w, h) = size(&backend.lib, p);
        if [w, h] != self.original {
            let since = *self.pending_loss.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(350) {
                let reason = if w == 0 || h == 0 {
                    "Input signal ended."
                } else {
                    "Input resolution changed."
                };
                self.lose(at.saturating_sub(since.elapsed().as_nanos() as u64), reason);
                return;
            }
        } else {
            self.pending_loss = None
        }
        let samples = output_samples(output);
        if master.valid() && samples.valid() {
            self.late = samples.first > master.first.saturating_add(step * 2);
            if master.last.saturating_sub(samples.last) > 3_000_000_000 {
                self.lose(at, "The isolated encoder stalled.");
            }
        } else if self
            .started
            .is_some_and(|t| t.elapsed() > Duration::from_secs(6))
            && !samples.valid()
        {
            self.lose(at, "No video frames arrived from this input.");
        }
    }
    pub(super) fn lose(&mut self, at: u64, message: &'static str) {
        if self.problem.is_some() {
            return;
        }
        self.cutoff = Some(at);
        self.problem = Some(message);
        self.retire_requested = Some(Instant::now());
        // Detach the picture before returning to the caller. In particular, do
        // not leave a live private mix bound while a camera is being switched.
        if let Some(view) = self.view.as_mut() {
            view.disconnect();
        }
        if let Some(output) = &self.output {
            let _ = output.request_stop();
        } else {
            self.view.take();
        }
    }
    pub(super) fn request_stop(&self) {
        if let Some(output) = &self.output {
            let _ = output.request_stop();
        }
    }
    pub(super) fn reap(&mut self, job: &Job) {
        if self.output.as_ref().is_some_and(|o| {
            self.retire_requested
                .is_some_and(|when| o.stop_confirmed() || when.elapsed() >= Duration::from_secs(3))
        }) {
            self.finish(job, Instant::now() + Duration::from_millis(35));
        }
    }
    pub(super) fn finish(&mut self, job: &Job, deadline: Instant) {
        if let Some(output) = self.output.take() {
            let result = output.drain_by(deadline);
            self.samples = output_samples(&output);
            if result.is_err() && unsafe { (output.lib.obs_output_active)(output.raw) } {
                unsafe { (output.lib.obs_output_force_stop)(output.raw) };
            }
            drop(output);
            let path = job.files.angle(self.selected.number);
            self.verified = if result.is_ok() && self.samples.valid() {
                job.files.media(&path).ok()
            } else {
                None
            };
            if self.verified.is_none() {
                if self.problem == Some(OPERATOR_STOP) {
                    self.problem = Some("This input stopped before Studio could verify its file.");
                } else {
                    self.problem
                        .get_or_insert("Could not verify this isolated recording.");
                }
            }
        } else if self.verified.is_none() {
            self.problem.get_or_insert("No frames arrived before Stop.");
        }
        self.view.take();
    }
}
impl Drop for Camera {
    fn drop(&mut self) {
        if let Some(output) = self.output.take() {
            if unsafe { (output.lib.obs_output_active)(output.raw) } {
                unsafe { (output.lib.obs_output_force_stop)(output.raw) };
            }
            drop(output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_views_preserve_aspect_and_reserve_budget_for_all_cameras() {
        let r = Rate {
            base: [3840, 2160],
            width: 3840,
            height: 2160,
            num: 30,
            den: 1,
        };
        assert_eq!(scale([3840, 2160], 1280, 7, r), Some([1280, 720]));
        assert_eq!(scale([1080, 1920], 1280, 3, r), Some([720, 1280]));
        assert_eq!(scale([640, 360], 1920, 3, r), Some([640, 360]));
        assert_eq!(scale([0, 0], 1280, 1, r), None);
        assert!(scale([4096, 2160], 1280, 7, r).is_some());
        assert!(scale([7680, 4320], 1280, 1, r).is_some());
        assert!(scale([7680, 4320], 1280, 2, r).is_none());
        assert!(scale([8192, 8192], 960, 1, r).is_none());
        assert_eq!(scale([1920, 1080], 1280, 0, r), None);
        let [w, h] = scale([3840, 2160], 3840, 7, r).unwrap();
        assert!(w as u64 * h as u64 * 7 * 30 <= 210_000_000);
    }
}
