//! What libobs itself says about one output. Only its signals tell a stream that is
//! still connecting, or connecting again, from one that has ended.
use super::*;
use std::{
    ffi::c_char,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};

type ReadData =
    unsafe extern "C" fn(*const ffi::calldata_t, *const c_char, *mut c_void, usize) -> bool;
type Callback = unsafe extern "C" fn(*mut c_void, *mut ffi::calldata_t);
type Connection = unsafe extern "C" fn(
    *mut ffi::signal_handler_t,
    *const c_char,
    ffi::signal_callback_t,
    *mut c_void,
);

#[derive(Clone, Copy)]
pub(super) struct Stopped {
    pub code: i32,
    pub at: Instant,
    pub utc: chrono::DateTime<Utc>,
}
/// The callbacks run on libobs threads. They only write here, and the thread that
/// owns the engine reads it later.
struct State {
    read: ReadData,
    requested: AtomicBool,
    live: AtomicBool,
    was_live: AtomicBool,
    saved: AtomicBool,
    stopped: OnceLock<Stopped>,
}
unsafe extern "C" fn on_live(data: *mut c_void, _: *mut ffi::calldata_t) {
    let state = unsafe { &*data.cast::<State>() };
    state.live.store(true, Ordering::Release);
    state.was_live.store(true, Ordering::Release);
}
unsafe extern "C" fn on_reconnect(data: *mut c_void, _: *mut ffi::calldata_t) {
    let state = unsafe { &*data.cast::<State>() };
    state.live.store(false, Ordering::Release);
}
unsafe extern "C" fn on_saved(data: *mut c_void, _: *mut ffi::calldata_t) {
    let state = unsafe { &*data.cast::<State>() };
    state.saved.store(true, Ordering::Release);
}
unsafe extern "C" fn on_stop(data: *mut c_void, params: *mut ffi::calldata_t) {
    let state = unsafe { &*data.cast::<State>() };
    let mut code = 0i64;
    let (name, size) = (c"code".as_ptr(), std::mem::size_of::<i64>());
    unsafe { (state.read)(params, name, ptr::addr_of_mut!(code).cast(), size) };
    state.live.store(false, Ordering::Release);
    let _ = state.stopped.set(Stopped {
        code: code as i32,
        at: Instant::now(),
        utc: Utc::now(),
    });
}
const SIGNALS: [(&CStr, Callback); 5] = [
    (c"start", on_live),
    (c"reconnect", on_reconnect),
    (c"reconnect_success", on_live),
    (c"stop", on_stop),
    // Only the replay buffer has this one, so it stays last.
    (c"saved", on_saved),
];

pub(super) struct Watch {
    handler: *mut ffi::signal_handler_t,
    disconnect: Connection,
    signals: &'static [(&'static CStr, Callback)],
    state: Box<State>,
}
impl Watch {
    /// Connect before the output starts. It can already be over when
    /// obs_output_start returns.
    pub fn connect(
        lib: &ffi::ObsLibrary,
        output: *mut ffi::obs_output_t,
        replay: bool,
    ) -> Result<Self> {
        let handler = unsafe { (optional!(lib, obs_output_get_signal_handler))(output) };
        if handler.is_null() {
            return Err(Error::Native("output signals are unavailable".into()));
        }
        let connect = optional!(lib, signal_handler_connect);
        let watch = Self {
            handler,
            disconnect: optional!(lib, signal_handler_disconnect),
            signals: &SIGNALS[..if replay { 5 } else { 4 }],
            state: Box::new(State {
                read: optional!(lib, calldata_get_data),
                requested: AtomicBool::new(false),
                live: AtomicBool::new(false),
                was_live: AtomicBool::new(false),
                saved: AtomicBool::new(false),
                stopped: OnceLock::new(),
            }),
        };
        for (name, callback) in watch.signals {
            unsafe { connect(handler, name.as_ptr(), Some(*callback), watch.data()) };
        }
        Ok(watch)
    }
    fn data(&self) -> *mut c_void {
        ptr::from_ref(self.state.as_ref()).cast_mut().cast()
    }
    /// From here on, the end of this output is what the person asked for.
    pub fn request_stop(&self) {
        self.state.requested.store(true, Ordering::Release);
    }
    pub fn requested(&self) -> bool {
        self.state.requested.load(Ordering::Acquire)
    }
    pub fn live(&self) -> bool {
        self.state.live.load(Ordering::Acquire)
    }
    pub fn was_live(&self) -> bool {
        self.state.was_live.load(Ordering::Acquire)
    }
    pub fn saved(&self) -> bool {
        self.state.saved.load(Ordering::Acquire)
    }
    pub fn take_saved(&self) -> bool {
        self.state.saved.swap(false, Ordering::AcqRel)
    }
    pub fn stopped(&self) -> Option<Stopped> {
        self.state.stopped.get().copied()
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        // libobs waits here for a callback that is still running.
        for (name, callback) in self.signals {
            let data = self.data();
            unsafe { (self.disconnect)(self.handler, name.as_ptr(), Some(*callback), data) };
        }
    }
}
