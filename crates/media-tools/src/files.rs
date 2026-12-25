//! Exact paths and moves that never replace a file.
use std::{
    io,
    path::{Path, PathBuf},
};

/// The path exactly as written. Without this form Windows drops a dot at the end of a
/// name, which can open a different file, and refuses long paths.
pub fn exact(path: &Path) -> PathBuf {
    if !cfg!(windows) || path.as_os_str().as_encoded_bytes().starts_with(br"\\?\") {
        return path.into();
    }
    let mut full = std::ffi::OsString::from(r"\\?\");
    full.push(path.components().collect::<PathBuf>());
    full.into()
}

#[cfg(windows)]
mod system {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        pub fn SetFileAttributesW(path: *const u16, attributes: u32) -> i32;
        pub fn GetCurrentProcess() -> isize;
        pub fn CreateJobObjectW(security: *const u8, name: *const u16) -> isize;
        pub fn SetInformationJobObject(job: isize, class: i32, info: *const u32, size: u32) -> i32;
        pub fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
    }
    pub fn wide(path: &std::path::Path) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        super::exact(path).as_os_str().encode_wide().chain([0]).collect()
    }
    pub fn check(ok: i32) -> std::io::Result<()> {
        if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
}

/// Rename without ever replacing an existing file.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        // Write-through, and no replace flag.
        system::check(unsafe { system::MoveFileExW(system::wide(from).as_ptr(), system::wide(to).as_ptr(), 8) })
    }
    #[cfg(not(windows))]
    {
        std::fs::hard_link(from, to)?;
        std::fs::remove_file(from)
    }
}

/// Set or clear the hidden mark that an unfinished copy carries.
pub fn hide(path: &Path, hidden: bool) -> io::Result<()> {
    #[cfg(windows)]
    system::check(unsafe { system::SetFileAttributesW(system::wide(path).as_ptr(), if hidden { 2 } else { 0x80 }) })?;
    let _ = (path, hidden);
    Ok(())
}

/// Stop FFmpeg when this program is stopped. Only for the command line: it covers the whole process.
pub fn stop_children_with_this_process() {
    #[cfg(windows)]
    unsafe {
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION with only KILL_ON_JOB_CLOSE set, at byte 16.
        // The handle stays open until the process ends, and Windows closes it then.
        const SIZE: usize = if cfg!(target_pointer_width = "64") { 144 } else { 112 };
        let mut info = [0u64; SIZE / 8];
        info[2] = 0x2000;
        let job = system::CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job != 0 && system::SetInformationJobObject(job, 9, info.as_ptr().cast(), SIZE as u32) != 0 {
            system::AssignProcessToJobObject(job, system::GetCurrentProcess());
        }
    }
}
