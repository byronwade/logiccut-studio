//! Cameras that stay on while no scene shows them.
//!
//! A camera sleeps as soon as its last scene is hidden and can need seconds to
//! open again. One extra "showing" count keeps it open. That count changes no
//! setting and restarts nothing: the camera's own thread opens and closes the
//! device, so neither the picture nor this thread waits for it.
//!
//! Every hold belongs to one source and is let go exactly once, by `Drop`. It
//! keeps a weak reference only, so a removed camera really closes.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Calls {
    inc: unsafe extern "C" fn(*mut ffi::obs_source_t),
    dec: unsafe extern "C" fn(*mut ffi::obs_source_t),
    weak: unsafe extern "C" fn(*mut ffi::obs_source_t) -> *mut ffi::obs_weak_source_t,
    strong: unsafe extern "C" fn(*mut ffi::obs_weak_source_t) -> *mut ffi::obs_source_t,
    release: unsafe extern "C" fn(*mut ffi::obs_source_t),
    release_weak: unsafe extern "C" fn(*mut ffi::obs_weak_source_t),
    showing: unsafe extern "C" fn(*const ffi::obs_source_t) -> bool,
}
impl Calls {
    /// All or nothing: a camera is never held without a way to let it go.
    pub(super) fn of(lib: &ffi::ObsLibrary) -> Option<Self> {
        let o = &lib.optional;
        Some(Self {
            inc: o.obs_source_inc_showing?,
            dec: o.obs_source_dec_showing?,
            weak: o.obs_source_get_weak_source?,
            strong: o.obs_weak_source_get_source?,
            release: lib.obs_source_release,
            release_weak: o.obs_weak_source_release?,
            showing: o.obs_source_showing?,
        })
    }
}

pub(super) struct Hold {
    calls: Calls,
    weak: *mut ffi::obs_weak_source_t,
}
impl Hold {
    fn take(calls: Calls, source: *mut ffi::obs_source_t) -> Option<Self> {
        if source.is_null() {
            return None;
        }
        let weak = unsafe { (calls.weak)(source) };
        if weak.is_null() {
            return None;
        }
        unsafe { (calls.inc)(source) };
        Some(Self { calls, weak })
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        unsafe {
            let source = (self.calls.strong)(self.weak);
            // Null: the source is gone, and its count went with it.
            if !source.is_null() {
                (self.calls.dec)(source);
                (self.calls.release)(source);
            }
            (self.calls.release_weak)(self.weak);
        }
    }
}

struct Entry {
    device: String,
    source: *mut ffi::obs_source_t,
    _hold: Hold,
}

/// Which cameras are held. The key is the Studio source.
#[derive(Default)]
pub(super) struct Awake {
    held: BTreeMap<String, Entry>,
    make_way: Vec<String>,
}
impl Awake {
    /// Hold exactly these. What is no longer wanted is let go first, so two
    /// sources never compete for one device.
    fn set(
        &mut self,
        wanted: &[AwakeCamera],
        make_way: &[String],
        calls: Option<Calls>,
        source: impl Fn(&str) -> Option<*mut ffi::obs_source_t>,
    ) {
        self.make_way = make_way.to_vec();
        self.held.retain(|id, e| {
            source(id) == Some(e.source)
                && wanted.iter().any(|w| w.source == *id && w.device == e.device)
        });
        let Some(calls) = calls else { return };
        for camera in wanted {
            if self.held.contains_key(&camera.source) {
                continue;
            }
            let Some(raw) = source(&camera.source) else { continue };
            if let Some(hold) = Hold::take(calls, raw) {
                let entry = Entry { device: camera.device.clone(), source: raw, _hold: hold };
                self.held.insert(camera.source.clone(), entry);
            }
        }
    }
    pub(super) fn forget(&mut self, id: &str) {
        self.held.remove(id);
    }
    /// A source is about to be stored under this ID. Linking the same source to
    /// one more scene is no change.
    pub(super) fn replace(&mut self, id: &str, next: *mut ffi::obs_source_t) {
        if self.held.get(id).is_some_and(|e| e.source != next) {
            self.held.remove(id);
        }
    }
    /// New settings are about to reach a source: another device, or off.
    pub(super) fn before_update(&mut self, id: &str, settings: &Value) {
        let changes = self.held.get(id).is_some_and(|e| {
            settings["active"] == false
                || settings["video_device_id"].as_str().is_some_and(|d| d != e.device)
        });
        if changes {
            self.held.remove(id);
        }
    }
    /// The program is about to show this scene. A camera in it that never ran
    /// beside the held ones gets the PC for itself, as without any hold.
    ///
    /// A cut takes the old scene out before the new one goes in. What is in both
    /// would stop and start again when the engine looks in between. So all that
    /// shows now is held until the change is done: keep the result that long.
    #[must_use]
    pub(super) fn before_program(
        &mut self,
        scene: &str,
        calls: Option<Calls>,
        sources: &BTreeMap<String, *mut ffi::obs_source_t>,
    ) -> Vec<Hold> {
        if self.make_way.iter().any(|s| s == scene) {
            self.held.clear();
        }
        let Some(calls) = calls else { return vec![] };
        let shows = |s: &&*mut ffi::obs_source_t| !s.is_null() && unsafe { (calls.showing)(**s) };
        sources.values().filter(shows).filter_map(|s| Hold::take(calls, *s)).collect()
    }
    pub(super) fn clear(&mut self) {
        self.held.clear();
        self.make_way.clear();
    }
    fn ids(&self) -> Vec<String> {
        self.held.keys().cloned().collect()
    }
}

impl LibObsBackend {
    pub(super) fn set_awake(&mut self, wanted: &[AwakeCamera], make_way: &[String]) {
        let calls = Calls::of(&self.lib);
        let sources = &self.sources;
        self.awake.set(wanted, make_way, calls, |id| sources.get(id).copied());
    }
    pub(super) fn awake_ids(&self) -> Vec<String> {
        self.awake.ids()
    }
    /// One more try for a camera that is shown and has no picture. Without
    /// settings nothing changes: the camera opens with those it has.
    pub(super) fn open_again(&mut self, id: &str) {
        if let (Ok(source), Some(update)) = (self.source(id), self.lib.optional.obs_source_update) {
            unsafe { update(source, ptr::null_mut()) };
        }
    }
    pub(super) fn source_has_picture(&self, id: &str) -> bool {
        match (self.source(id), self.lib.optional.obs_source_get_width) {
            (Ok(source), Some(width)) => unsafe { width(source) > 0 },
            _ => false,
        }
    }
    pub(super) fn any_output_running(&self) -> bool {
        self.features
            .live_outputs()
            .chain(self.output.iter())
            .any(|o| unsafe { (self.lib.obs_output_active)(o.raw) })
    }
}

#[cfg(test)]
mod tests {
    //! The real code against a stand-in for the engine that counts like it: a
    //! source has strong and weak references and a showing count, and is gone
    //! with its last strong one.
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};

    #[derive(Default)]
    struct Fake {
        strong: AtomicI64,
        weak: AtomicI64,
        showing: AtomicI64,
        lowest: AtomicI64,
        /// How often the last showing count went.
        stops: AtomicI64,
        touched_after_end: AtomicBool,
        no_weak: AtomicBool,
    }
    impl Fake {
        fn new() -> Box<Self> {
            let f = Box::<Self>::default();
            f.strong.store(1, SeqCst);
            f
        }
        fn source(&self) -> *mut ffi::obs_source_t {
            (self as *const Self).cast_mut().cast()
        }
        fn state(&self) -> (i64, i64, i64) {
            assert!(self.lowest.load(SeqCst) >= 0, "let go more often than taken");
            assert!(!self.touched_after_end.load(SeqCst), "a removed source was used");
            (self.strong.load(SeqCst), self.weak.load(SeqCst), self.showing.load(SeqCst))
        }
    }
    unsafe fn fake<'a, T>(p: *mut T) -> &'a Fake {
        unsafe { &*p.cast::<Fake>() }
    }
    unsafe extern "C" fn inc(s: *mut ffi::obs_source_t) {
        let f = unsafe { fake(s) };
        f.touched_after_end.fetch_or(f.strong.load(SeqCst) <= 0, SeqCst);
        f.showing.fetch_add(1, SeqCst);
    }
    unsafe extern "C" fn dec(s: *mut ffi::obs_source_t) {
        let f = unsafe { fake(s) };
        f.touched_after_end.fetch_or(f.strong.load(SeqCst) <= 0, SeqCst);
        let left = f.showing.fetch_sub(1, SeqCst) - 1;
        f.lowest.fetch_min(left, SeqCst);
        f.stops.fetch_add((left == 0).into(), SeqCst);
    }
    unsafe extern "C" fn weak(s: *mut ffi::obs_source_t) -> *mut ffi::obs_weak_source_t {
        let f = unsafe { fake(s) };
        if f.no_weak.load(SeqCst) {
            return ptr::null_mut();
        }
        f.weak.fetch_add(1, SeqCst);
        s.cast()
    }
    unsafe extern "C" fn strong(w: *mut ffi::obs_weak_source_t) -> *mut ffi::obs_source_t {
        let f = unsafe { fake(w) };
        if f.strong.load(SeqCst) <= 0 {
            return ptr::null_mut();
        }
        f.strong.fetch_add(1, SeqCst);
        w.cast()
    }
    unsafe extern "C" fn release(s: *mut ffi::obs_source_t) {
        let f = unsafe { fake(s) };
        f.lowest.fetch_min(f.strong.fetch_sub(1, SeqCst) - 1, SeqCst);
    }
    unsafe extern "C" fn release_weak(w: *mut ffi::obs_weak_source_t) {
        let f = unsafe { fake(w) };
        f.lowest.fetch_min(f.weak.fetch_sub(1, SeqCst) - 1, SeqCst);
    }
    unsafe extern "C" fn showing(s: *const ffi::obs_source_t) -> bool {
        unsafe { fake(s.cast_mut()) }.showing.load(SeqCst) != 0
    }
    const CALLS: Option<Calls> =
        Some(Calls { inc, dec, weak, strong, release, release_weak, showing });

    fn cam(source: &str, device: &str) -> AwakeCamera {
        AwakeCamera { source: source.into(), device: device.into() }
    }
    struct Desk {
        awake: Awake,
        sources: BTreeMap<String, *mut ffi::obs_source_t>,
    }
    impl Desk {
        fn new(list: &[(&str, &Fake)]) -> Self {
            Self {
                awake: Awake::default(),
                sources: list.iter().map(|(id, f)| ((*id).into(), f.source())).collect(),
            }
        }
        fn set(&mut self, wanted: &[AwakeCamera]) {
            let sources = &self.sources;
            self.awake.set(wanted, &["guest".into()], CALLS, |id| sources.get(id).copied());
        }
    }

    #[test]
    fn a_hold_is_one_count_and_keeps_no_camera_alive() {
        let (a, b) = (Fake::new(), Fake::new());
        let mut d = Desk::new(&[("a", &a), ("b", &b)]);
        for _ in 0..3 {
            d.set(&[cam("a", "1"), cam("b", "2")]);
        }
        // Asked three times, held once, with no strong reference.
        assert_eq!((a.state(), b.state()), ((1, 1, 1), (1, 1, 1)));
        d.set(&[cam("b", "2")]);
        assert_eq!((a.state(), b.state()), ((1, 0, 0), (1, 1, 1)));
        d.set(&[]);
        d.set(&[]);
        assert_eq!((a.state(), b.state()), ((1, 0, 0), (1, 0, 0)));
    }
    #[test]
    fn a_removed_camera_is_let_go_once_in_every_order() {
        // Let go, then released: what every removal in Studio does.
        let a = Fake::new();
        let mut d = Desk::new(&[("a", &a)]);
        d.set(&[cam("a", "1")]);
        d.awake.forget("a");
        d.awake.forget("a");
        unsafe { release(d.sources.remove("a").unwrap()) };
        d.set(&[cam("a", "1")]);
        d.awake.clear();
        assert_eq!(a.state(), (0, 0, 0));
        // Released first: the camera still ends, and nothing touches it later.
        let b = Fake::new();
        let mut d = Desk::new(&[("b", &b)]);
        d.set(&[cam("b", "1")]);
        unsafe { release(d.sources.remove("b").unwrap()) };
        assert_eq!(b.strong.load(SeqCst), 0);
        d.set(&[cam("b", "1")]);
        drop(d);
        assert_eq!((b.state().0, b.state().1), (0, 0));
    }
    #[test]
    fn another_device_or_off_lets_go_before_the_change() {
        let a = Fake::new();
        let mut d = Desk::new(&[("a", &a)]);
        d.set(&[cam("a", "1")]);
        // Brightness and the like: the camera must not close for a moment.
        d.awake.before_update("a", &json!({"active":true,"video_device_id":"1","res_type":1}));
        d.awake.before_update("a", &json!({"brightness":3}));
        assert_eq!(a.state(), (1, 1, 1));
        d.awake.before_update("a", &json!({"video_device_id":"2"}));
        assert_eq!(a.state(), (1, 0, 0));
        d.set(&[cam("a", "2")]);
        assert_eq!(a.state(), (1, 1, 1));
        d.awake.before_update("a", &json!({"active":false,"video_device_id":"2"}));
        assert_eq!(a.state(), (1, 0, 0));
        // Asked for with another device, without a word before: never two.
        d.set(&[cam("a", "2")]);
        d.set(&[cam("a", "3")]);
        assert_eq!(a.state(), (1, 1, 1));
    }
    #[test]
    fn a_new_source_under_the_same_id_never_inherits_a_hold() {
        let (old, new) = (Fake::new(), Fake::new());
        let mut d = Desk::new(&[("a", &old)]);
        d.set(&[cam("a", "1")]);
        d.awake.replace("a", old.source());
        assert_eq!(old.state(), (1, 1, 1));
        d.awake.replace("a", new.source());
        assert_eq!((old.state(), new.state()), ((1, 0, 0), (1, 0, 0)));
        d.set(&[cam("a", "1")]);
        // Swapped without a word: the old one is let go, the new one is held.
        d.sources.insert("a".into(), new.source());
        d.set(&[cam("a", "1")]);
        assert_eq!((old.state(), new.state()), ((1, 0, 0), (1, 1, 1)));
    }
    #[test]
    fn a_failure_half_way_leaves_nothing_behind() {
        let (a, b, c) = (Fake::new(), Fake::new(), Fake::new());
        b.no_weak.store(true, SeqCst);
        let mut d = Desk::new(&[("a", &a), ("b", &b), ("c", &c), ("null", &a)]);
        d.sources.insert("null".into(), ptr::null_mut());
        d.set(&[cam("a", "1"), cam("b", "2"), cam("null", "4"), cam("gone", "5"), cam("c", "3")]);
        assert_eq!(d.awake.ids(), ["a", "c"]);
        assert_eq!(b.state(), (1, 0, 0));
        // An engine without these calls: nothing new, and the old is let go.
        d.awake.set(&[cam("a", "1")], &[], None, |id| (id == "a").then(|| a.source()));
        assert_eq!((a.state(), c.state()), ((1, 1, 1), (1, 0, 0)));
        drop(d);
        assert_eq!(a.state(), (1, 0, 0));
    }
    #[test]
    fn a_scene_with_an_untested_camera_gets_the_pc_for_itself() {
        let (a, b) = (Fake::new(), Fake::new());
        let mut d = Desk::new(&[("a", &a), ("b", &b)]);
        d.set(&[cam("a", "1"), cam("b", "2")]);
        let shown = d.awake.before_program("stage", CALLS, &d.sources);
        assert_eq!(shown.len(), 2);
        drop(shown);
        assert_eq!((a.state(), b.state()), ((1, 1, 1), (1, 1, 1)));
        // Let go before the change, not after it: only what shows is held.
        let shown = d.awake.before_program("guest", CALLS, &d.sources);
        assert!(shown.is_empty());
        assert_eq!((a.state(), b.state()), ((1, 0, 0), (1, 0, 0)));
        assert!(d.awake.ids().is_empty());
    }
    /// The engine's own order. A cut: `obs_transition_set` takes the old scene
    /// out, then the new one goes in. A fade: the new one goes in, and the old
    /// one out at its end, long after the call.
    #[test]
    fn a_camera_in_both_scenes_never_stops_at_a_cut_or_a_fade() {
        let goes_in = |s: &[&Fake]| s.iter().for_each(|f| unsafe { inc(f.source()) });
        let goes_out = |s: &[&Fake]| s.iter().for_each(|f| unsafe { dec(f.source()) });
        for fade in [false, true] {
            // Kept or not, and into a scene that gets the PC for itself.
            for (keep, scene) in [(true, "stage"), (false, "stage"), (true, "guest"), (false, "guest")] {
                let case = format!("fade {fade}, kept {keep}, into {scene}");
                let (both, old, new) = (Fake::new(), Fake::new(), Fake::new());
                let mut d = Desk::new(&[("both", &both), ("old", &old), ("new", &new)]);
                goes_in(&[&both, &old]);
                let cameras = [cam("both", "1"), cam("old", "2")];
                d.set(if keep { &cameras } else { &[] });
                let shown = d.awake.before_program(scene, CALLS, &d.sources);
                if fade {
                    goes_in(&[&both, &new]);
                    drop(shown);
                    goes_out(&[&both, &old]);
                } else {
                    goes_out(&[&both, &old]);
                    goes_in(&[&both, &new]);
                    drop(shown);
                }
                assert_eq!(both.stops.load(SeqCst), 0, "{case}");
                // Nothing of it is left: one count for the scene, one if kept.
                let kept = i64::from(keep && scene == "stage");
                assert_eq!(both.state(), (1, kept, 1 + kept), "{case}");
                assert_eq!(old.state(), (1, kept, kept), "{case}");
                assert_eq!(new.state(), (1, 0, 1), "{case}");
            }
        }
        // The stand-in shows the fault: the same cut without a hold.
        let both = Fake::new();
        goes_in(&[&both]);
        goes_out(&[&both]);
        goes_in(&[&both]);
        assert_eq!(both.stops.load(SeqCst), 1);
    }
}
