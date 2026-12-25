//! Start only Studio-owned children. On Windows a child must join its kill-on-close
//! job before any user code can launch descendants or hand off output pipes.
use super::{Command, ProcessJob};
use std::process::Child;

pub(super) fn launch(cmd: &mut Command, issue: &str) -> Result<(Child, ProcessJob), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }
    #[cfg_attr(not(windows), allow(unused_mut))]
    let (mut child, job) = ProcessJob::spawn(cmd, issue)?;
    #[cfg(windows)]
    if let Err(error) = resume(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, job))
}

#[cfg(windows)]
fn resume(child: &Child) -> Result<(), String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::{
            Diagnostics::ProcessSnapshotting::*,
            Threading::{
                GetCurrentProcess, GetProcessIdOfThread, OpenThread, ResumeThread,
                THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
            },
        },
    };
    const ERROR: &str = "Could not start the protected Studio process.";
    // The supported Rust toolchain exposes the process handle only. PSS
    // captures thread IDs on this one suspended child, with no address-space
    // copy, memory capture, or system-wide process/thread enumeration.
    // SAFETY: The child and its job outlive the scoped snapshot. Snapshot
    // and marker are freed on every path. Resume only the verified thread.
    unsafe {
        let mut snap = std::ptr::null_mut();
        if PssCaptureSnapshot(child.as_raw_handle(), PSS_CAPTURE_THREADS, 0, &mut snap)
            != ERROR_SUCCESS
        {
            return Err(ERROR.into());
        }
        let mut cursor = std::ptr::null_mut();
        if PssWalkMarkerCreate(std::ptr::null(), &mut cursor) != ERROR_SUCCESS {
            PssFreeSnapshot(GetCurrentProcess(), snap);
            return Err(ERROR.into());
        }
        let mut entry: PSS_THREAD_ENTRY = std::mem::zeroed();
        let bytes = std::mem::size_of_val(&entry) as u32;
        let first = PssWalkSnapshot(
            snap,
            PSS_WALK_THREADS,
            cursor,
            std::ptr::addr_of_mut!(entry).cast(),
            bytes,
        );
        let pid = entry.ProcessId;
        let tid = entry.ThreadId;
        let end = PssWalkSnapshot(
            snap,
            PSS_WALK_THREADS,
            cursor,
            std::ptr::addr_of_mut!(entry).cast(),
            bytes,
        );
        PssWalkMarkerFree(cursor);
        PssFreeSnapshot(GetCurrentProcess(), snap);
        if first != ERROR_SUCCESS || end != ERROR_NO_MORE_ITEMS || pid != child.id() || tid == 0 {
            return Err(ERROR.into());
        }
        let handle = OpenThread(
            THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
            0,
            tid,
        );
        if handle.is_null() {
            return Err(ERROR.into());
        }
        let _owned = OwnedHandle::from_raw_handle(handle);
        if GetProcessIdOfThread(handle) != child.id() || ResumeThread(handle) != 1 {
            return Err(ERROR.into());
        }
    }
    Ok(())
}
