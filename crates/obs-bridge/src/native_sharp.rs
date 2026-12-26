//! A recording with more dots than the canvas.
//!
//! A canvas of 1920 x 1080 holds a screen of 2560 x 1440 at three quarters of
//! its size. Small letters do not survive that, whatever happens to the file
//! later. The program stays as it is for streams and the virtual camera. Only
//! the recording gets its own picture: the same program, drawn larger, so that
//! every dot of the screen keeps its place.
use super::*;

/// No picture is made larger than this on its own. A larger size that the
/// owner chose is kept.
const ROOM: [u32; 2] = [2560, 1440];
const SCREENS: [&std::ffi::CStr; 3] = [c"monitor_capture", c"window_capture", c"game_capture"];

/// The largest screen of this PC, in its real dots.
#[cfg(windows)]
fn largest_display() -> Option<[u32; 2]> {
    // DISPLAY_DEVICEW and DEVMODEW, with the parts nobody needs left unnamed.
    #[repr(C)]
    struct Device {
        bytes: u32,
        name: [u16; 32],
        text: [u16; 128],
        state: u32,
        more: [u16; 256],
    }
    #[repr(C)]
    struct Mode {
        name: [u16; 34],
        bytes: u16,
        extra: u16,
        fields: [u32; 5],
        paper: [u16; 38],
        depth: u32,
        width: u32,
        height: u32,
        more: [u32; 10],
    }
    const _: () =
        assert!(std::mem::size_of::<Device>() == 840 && std::mem::size_of::<Mode>() == 220);
    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayDevicesW(of: *const u16, index: u32, to: *mut Device, flags: u32) -> i32;
        fn EnumDisplaySettingsW(of: *const u16, mode: u32, to: *mut Mode) -> i32;
    }
    const PART_OF_THE_DESKTOP: u32 = 1;
    const AS_IT_IS_NOW: u32 = u32::MAX;
    let mut largest: Option<[u32; 2]> = None;
    for index in 0..64 {
        let mut device: Device = unsafe { std::mem::zeroed() };
        device.bytes = std::mem::size_of::<Device>() as u32;
        if unsafe { EnumDisplayDevicesW(ptr::null(), index, &mut device, 0) } == 0 {
            break;
        }
        let mut mode: Mode = unsafe { std::mem::zeroed() };
        mode.bytes = std::mem::size_of::<Mode>() as u16;
        if device.state & PART_OF_THE_DESKTOP == 0
            || unsafe { EnumDisplaySettingsW(device.name.as_ptr(), AS_IT_IS_NOW, &mut mode) } == 0
        {
            continue;
        }
        let size = [mode.width, mode.height];
        if largest.is_none_or(|old| dots(size) > dots(old)) {
            largest = Some(size);
        }
    }
    largest
}
#[cfg(not(windows))]
fn largest_display() -> Option<[u32; 2]> {
    None
}
fn dots([w, h]: [u32; 2]) -> u64 {
    u64::from(w) * u64::from(h)
}
/// The engine does not know the size of a screen or window that nobody looks
/// at. It may come on air later in the same take, so it counts as a whole
/// screen.
fn known(size: [u32; 2], display: Option<[u32; 2]>) -> [u32; 2] {
    if dots(size) == 0 {
        display.unwrap_or(size)
    } else {
        size
    }
}
/// The size of the recording, or None when the program picture is right as it
/// is. `output` is the size chosen in the settings.
fn size(canvas: [u32; 2], output: [u32; 2], screens: &[[u32; 2]]) -> Option<[u32; 2]> {
    let [cw, ch] = canvas.map(f64::from);
    let [w, h] = output.map(f64::from);
    // A smaller or differently shaped file is a choice, too.
    if cw < 16. || ch < 16. || w < cw || (w * ch - h * cw).abs() > 4. * cw.max(ch) {
        return None;
    }
    let chosen = w / cw;
    let screen = screens
        .iter()
        .map(|[w, h]| (f64::from(*w) / cw).max(f64::from(*h) / ch))
        .fold(1., f64::max);
    let room = (f64::from(ROOM[0]) / cw.max(ch)).min(f64::from(ROOM[1]) / cw.min(ch));
    let factor = screen.min(room);
    if chosen >= factor {
        return (chosen > 1.01).then_some(output);
    }
    (factor > 1.01).then(|| {
        [
            (cw * factor / 4.).round() as u32 * 4,
            (ch * factor / 2.).round() as u32 * 2,
        ]
    })
}
/// More dots need more data for the same look. A higher rate that the owner
/// chose is never lowered.
fn bitrate(kbps: u32, from: [u32; 2], to: [u32; 2]) -> u32 {
    let kbps = u64::from(kbps);
    (kbps * dots(to) / dots(from).max(1)).min(kbps.max(300_000)) as u32
}
/// Whether the file may get larger than the size in the settings on its own.
/// Where the processor makes the file, that takes one more of its cores. A small
/// processor needs them all, and a stream that is already running comes first.
pub(super) fn may_grow(by_processor: bool, cores: usize, streaming: bool) -> bool {
    !by_processor || (cores >= 8 && !streaming)
}

pub(super) struct Sharp {
    lib: Arc<ffi::ObsLibrary>,
    view: *mut ffi::obs_view_t,
    added: bool,
    scene: *mut ffi::obs_scene_t,
    /// What `scene` holds, so that nothing is made anew without need.
    item: *mut ffi::obs_source_t,
    /// Draws a bare scene straight into the large picture. The same one serves
    /// the whole take: a new one knows its size only after the next frame.
    direct: *mut ffi::obs_source_t,
    scale: [f32; 2],
    pub(super) video: *mut ffi::video_t,
    pub(super) size: [u32; 2],
    pub(super) kbps: u32,
}
impl Sharp {
    /// None when the normal picture is the right one, or when this engine
    /// cannot draw a second one. A recording never fails because of this.
    /// Without `may_grow` only the size from the settings counts.
    pub(super) fn open(backend: &LibObsBackend, may_grow: bool) -> Option<Self> {
        let lib = &backend.lib;
        let mut info: ffi::obs_video_info = unsafe { std::mem::zeroed() };
        if !unsafe { lib.optional.obs_get_video_info?(&mut info) } {
            return None;
        }
        let canvas = [info.base_width, info.base_height];
        let output = [info.output_width, info.output_height];
        let display = largest_display();
        let screens: Vec<_> = backend
            .sources
            .values()
            .filter(|source| {
                let id = unsafe { (lib.obs_source_get_id)(**source) };
                !id.is_null() && SCREENS.contains(&unsafe { CStr::from_ptr(id) })
            })
            .map(|source| {
                let (get_w, get_h) = (
                    lib.optional.obs_source_get_width,
                    lib.optional.obs_source_get_height,
                );
                let size = [get_w, get_h].map(|get| get.map_or(0, |get| unsafe { get(*source) }));
                known(size, display)
            })
            .collect();
        let size = size(canvas, output, &screens)?;
        if !may_grow && size != output {
            return None;
        }
        lib.optional.obs_view_set_source?;
        lib.optional.obs_view_remove?;
        lib.optional.obs_view_destroy?;
        let mut sharp = Self {
            lib: lib.clone(),
            view: unsafe { lib.optional.obs_view_create?() },
            added: false,
            scene: ptr::null_mut(),
            item: ptr::null_mut(),
            direct: ptr::null_mut(),
            scale: [0, 1].map(|n| size[n] as f32 / canvas[n] as f32),
            video: ptr::null_mut(),
            size,
            kbps: bitrate(backend.features.encoder.bitrate_kbps, output, size),
        };
        if sharp.view.is_null() {
            return None;
        }
        let program = Owned::new(
            unsafe { lib.optional.obs_get_output_source?(0) },
            lib.obs_source_release,
        );
        if !sharp.show(program.raw) {
            return None;
        }
        [info.base_width, info.base_height] = size;
        [info.output_width, info.output_height] = size;
        sharp.video = unsafe { lib.optional.obs_view_add2?(sharp.view, &mut info) };
        sharp.added = !sharp.video.is_null();
        sharp.added.then_some(sharp)
    }
    /// Shows what is on air now. A cut from scene to scene only changes what
    /// is inside, as it does on air. Anything else is complete before it takes
    /// the place of the old picture, so no frame is missing or half drawn.
    ///
    /// While a fade runs, the engine mixes both scenes at the size of the
    /// canvas. The recording is as soft as the canvas for that short time.
    pub(super) fn show(&mut self, program: *mut ffi::obs_source_t) -> bool {
        let (Some(create), Some(set)) = (
            self.lib.optional.obs_scene_create_private,
            self.lib.optional.obs_view_set_source,
        ) else {
            return false;
        };
        if program.is_null() {
            return false;
        }
        // The engine draws a scene inside a scene at its own size first and
        // enlarges the result. Behind a transition it is drawn at full size.
        let source = if self.through(program) { self.direct } else { program };
        if source != self.item {
            unsafe {
                let scene = create(c"LogicCut recording".as_ptr());
                if scene.is_null() {
                    return false;
                }
                let item = (self.lib.obs_scene_add)(scene, source);
                if item.is_null() {
                    (self.lib.obs_scene_release)(scene);
                    return false;
                }
                (self.lib.obs_sceneitem_set_scale)(item, &vec2(self.scale));
                set(self.view, 0, (self.lib.obs_scene_get_source)(scene));
                let before = std::mem::replace(&mut self.scene, scene);
                if !before.is_null() {
                    (self.lib.obs_scene_release)(before);
                }
            }
            self.item = source;
        }
        if self.item != self.direct {
            self.let_go();
        }
        true
    }
    /// Puts a bare scene behind the private transition.
    fn through(&mut self, source: *mut ffi::obs_source_t) -> bool {
        let id = unsafe { (self.lib.obs_source_get_id)(source) };
        if id.is_null() || unsafe { CStr::from_ptr(id) } != c"scene" {
            return false;
        }
        let (Some(new), Some(set), Some(active)) = (
            self.lib.optional.obs_source_create_private,
            self.lib.optional.obs_transition_set,
            self.lib.optional.obs_transition_get_active_source,
        ) else {
            return false;
        };
        unsafe {
            if self.direct.is_null() {
                self.direct = new(
                    c"cut_transition".as_ptr(),
                    c"LogicCut recording".as_ptr(),
                    ptr::null_mut(),
                );
            }
            if self.direct.is_null() {
                return false;
            }
            set(self.direct, source);
            let shown = Owned::new(active(self.direct), self.lib.obs_source_release);
            shown.raw == source
        }
    }
    fn let_go(&mut self) {
        let direct = std::mem::replace(&mut self.direct, ptr::null_mut());
        if !direct.is_null() {
            unsafe { (self.lib.obs_source_release)(direct) };
        }
    }
    /// Holds nothing of the project any more. A take that stopped by itself can
    /// still be here while another project is opened.
    pub(super) fn clear(&mut self) {
        unsafe {
            if let Some(set) = self.lib.optional.obs_view_set_source {
                set(self.view, 0, ptr::null_mut());
            }
            let scene = std::mem::replace(&mut self.scene, ptr::null_mut());
            if !scene.is_null() {
                (self.lib.obs_scene_release)(scene);
            }
        }
        self.item = ptr::null_mut();
        self.let_go();
    }
}
impl Drop for Sharp {
    fn drop(&mut self) {
        unsafe {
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
            if !self.scene.is_null() {
                (self.lib.obs_scene_release)(self.scene);
            }
            self.let_go();
            (self.lib.obs_wait_for_destroy_queue)();
        }
    }
}
impl LibObsBackend {
    /// Puts a picture on air, in the program and in a running recording.
    pub(super) fn put_on_air(&mut self, source: *mut ffi::obs_source_t) -> Result<()> {
        // A private recording view must be able to follow the switch before
        // we publish it. Otherwise the file silently keeps the old scene.
        let running = self.output.as_mut().filter(|o| o.interruption().is_none());
        if let Some(sharp) = running.and_then(|o| o.sharp.as_mut()) {
            if !sharp.show(source) {
                return Err(Error::Native(
                    "The recording could not switch scenes. Try the scene change again.".into(),
                ));
            }
        }
        unsafe { (self.lib.obs_set_output_source)(0, source) };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_recording_is_as_large_as_the_screen_in_it() {
        let hd = [1920, 1080];
        let qhd = [2560, 1440];
        // Nothing to win.
        assert_eq!(size(hd, hd, &[]), None);
        assert_eq!(size(hd, hd, &[[1920, 1080], [1280, 720], [0, 0]]), None);
        assert_eq!(size(qhd, qhd, &[qhd]), None);
        // The owner's screens, alone or next to a small window.
        assert_eq!(size(hd, hd, &[qhd]), Some(qhd));
        assert_eq!(size(hd, hd, &[[800, 600], qhd]), Some(qhd));
        assert_eq!(size(hd, hd, &[[2560, 1600]]), Some(qhd));
        assert_eq!(size(hd, hd, &[[2048, 1152]]), Some([2048, 1152]));
        // A very large screen does not make a very large file.
        assert_eq!(size(hd, hd, &[[3840, 2160]]), Some(qhd));
        assert_eq!(size([1080, 1920], [1080, 1920], &[[2160, 3840]]), Some([1440, 2560]));
        // A chosen size counts: larger is drawn at that size, smaller stays.
        assert_eq!(size(hd, qhd, &[]), Some(qhd));
        assert_eq!(size(hd, [3840, 2160], &[qhd]), Some([3840, 2160]));
        assert_eq!(size(hd, [1280, 720], &[qhd]), None);
        assert_eq!(size(hd, [1920, 1440], &[qhd]), None);
        assert_eq!(size([0, 0], [0, 0], &[qhd]), None);
    }
    #[test]
    fn a_small_processor_or_a_stream_keeps_the_file_at_the_chosen_size() {
        assert!(may_grow(true, 32, false) && may_grow(true, 8, false));
        assert!(!may_grow(true, 4, false) && !may_grow(true, 32, true));
        // A graphics card has a part of its own for this.
        assert!(may_grow(false, 4, true));
    }
    #[test]
    fn a_larger_recording_gets_more_data() {
        assert_eq!(bitrate(12_000, [1920, 1080], [2560, 1440]), 21_333);
        assert_eq!(bitrate(24_000, [2560, 1440], [2560, 1440]), 24_000);
        assert_eq!(bitrate(200_000, [1920, 1080], [2560, 1440]), 300_000);
        assert_eq!(bitrate(500_000, [2560, 1440], [2560, 1440]), 500_000);
        assert_eq!(bitrate(u32::MAX, [1920, 1080], [2560, 1440]), u32::MAX);
    }
    #[test]
    fn a_screen_that_is_not_on_show_counts_as_a_whole_screen() {
        let qhd = [2560, 1440];
        assert_eq!(known([0, 0], Some(qhd)), qhd);
        assert_eq!(known([800, 600], Some(qhd)), [800, 600]);
        assert_eq!(known([0, 0], None), [0, 0]);
        if let Some(size) = largest_display() {
            assert!(size.iter().all(|n| (320..=16_384).contains(n)), "{size:?}");
        }
    }
}
