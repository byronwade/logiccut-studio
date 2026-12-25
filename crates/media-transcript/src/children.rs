//! The speech helper and FFmpeg must end with a job that is stopped, even in the middle of a part.

/// Tie every program this one starts to its own life. Only for a program that runs one job, never for Studio itself.
#[cfg(windows)]
pub fn stop_with_us() {
    use std::{ffi::c_void, mem::size_of, ptr::null};

    #[repr(C)]
    #[derive(Default)]
    struct Limits {
        times: [i64; 2],
        flags: u32,
        working_set: [usize; 2],
        processes: u32,
        affinity: usize,
        priority: [u32; 2],
        io: [u64; 6],
        memory: [usize; 4],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(security: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(job: *mut c_void, class: i32, info: *const Limits, bytes: u32) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }
    const EXTENDED: i32 = 9;
    const KILL_ON_CLOSE: u32 = 0x2000;
    let limits = Limits { flags: KILL_ON_CLOSE, ..Limits::default() };
    // The handle stays open on purpose. Windows closes it when this program ends in any way, and that stops the rest.
    // If any step fails, jobs still work, and the speech helper still ends by itself when its input closes.
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if !job.is_null() && SetInformationJobObject(job, EXTENDED, &limits, size_of::<Limits>() as u32) != 0 {
            AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }
}

#[cfg(not(windows))]
pub fn stop_with_us() {}
