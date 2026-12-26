//! Own only the process tree launched by Studio, including inherited pipe handles.
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::{
    process::{Child, Command},
    sync::RwLock,
};

pub(crate) struct ProcessJob {
    #[cfg(windows)]
    handle: OwnedHandle,
}
/// Between its creation and joining a job, a process belongs to nobody. If
/// Studio ended in that moment, it would stay forever. Quit waits for launches
/// in progress, and none can begin after that.
struct Launches(RwLock<bool>);
pub(crate) const CLOSING: &str = "Studio is closing.";
/// Shared by the whole process tree.
pub(crate) struct Limit {
    pub memory: u64,
    pub processes: u32,
}
#[derive(Default)]
pub(crate) struct Use {
    pub active: u32,
    pub started: u32,
    pub peak_memory: u64,
    /// Bytes read, written and moved, including by programs that have ended.
    pub transferred: u64,
}
static LAUNCHES: Launches = Launches(RwLock::new(false));
impl Launches {
    fn run<T>(&self, start: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let closed = self.0.read().unwrap_or_else(|e| e.into_inner());
        if *closed {
            return Err(CLOSING.into());
        }
        start()
    }
    fn close(&self) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = true;
    }
}
pub fn stop_launching() {
    LAUNCHES.close();
}
impl ProcessJob {
    pub(crate) fn spawn(command: &mut Command, issue: &str) -> Result<(Child, Self), String> {
        Self::start(command, issue, None)
    }
    pub(crate) fn spawn_limited(command: &mut Command, issue: &str, limit: Limit) -> Result<(Child, Self), String> {
        Self::start(command, issue, Some(limit))
    }
    fn start(command: &mut Command, issue: &str, limit: Option<Limit>) -> Result<(Child, Self), String> {
        LAUNCHES.run(|| {
            let mut child = command.spawn().map_err(|_| issue.to_owned())?;
            match Self::attach(&child, limit) {
                Ok(job) => Ok((child, job)),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    Err(error)
                }
            }
        })
    }
    fn attach(child: &Child, limit: Option<Limit>) -> Result<Self, String> {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::JobObjects::*;
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return Err("Cannot create runtime process scope".into());
            }
            let handle = OwnedHandle::from_raw_handle(raw);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Some(limit) = limit {
                limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
                limits.BasicLimitInformation.ActiveProcessLimit = limit.processes;
                limits.JobMemoryLimit = usize::try_from(limit.memory).unwrap_or(usize::MAX);
            }
            if SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
            {
                return Err("Cannot contain the local runtime process tree".into());
            }
            Ok(Self { handle })
        }
        #[cfg(not(windows))]
        {
            let _ = (child, limit.map(|l| (l.memory, l.processes)));
            Ok(Self {})
        }
    }
    pub(crate) fn use_so_far(&self) -> Use {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::JobObjects::*;
            let raw = self.handle.as_raw_handle();
            let mut totals: JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION = std::mem::zeroed();
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            // A failed read leaves zeros, which counts as no sign of work.
            QueryInformationJobObject(raw, JobObjectBasicAndIoAccountingInformation, (&mut totals as *mut JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION).cast(), std::mem::size_of_val(&totals) as u32, std::ptr::null_mut());
            QueryInformationJobObject(raw, JobObjectExtendedLimitInformation, (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(), std::mem::size_of_val(&limits) as u32, std::ptr::null_mut());
            let io = totals.IoInfo;
            Use {
                active: totals.BasicInfo.ActiveProcesses,
                started: totals.BasicInfo.TotalProcesses,
                peak_memory: limits.PeakJobMemoryUsed as u64,
                transferred: io.ReadTransferCount.saturating_add(io.WriteTransferCount).saturating_add(io.OtherTransferCount),
            }
        }
        #[cfg(not(windows))]
        Use::default()
    }
    pub(crate) fn terminate(&self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(
                self.handle.as_raw_handle(),
                1,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn quit_waits_for_a_launch_in_progress_and_then_refuses_more() {
        let launches = std::sync::Arc::new(Launches(RwLock::new(false)));
        let (entered, started) = mpsc::channel();
        let (finish, finished) = mpsc::channel::<()>();
        let one = launches.clone();
        let launch = std::thread::spawn(move || {
            one.run(|| {
                entered.send(()).unwrap();
                finished.recv().unwrap();
                Ok(())
            })
        });
        started.recv().unwrap();
        let (closed, done) = mpsc::channel();
        let two = launches.clone();
        std::thread::spawn(move || {
            two.close();
            closed.send(()).unwrap();
        });
        // The child exists but has no job yet. Studio must not end here.
        assert!(done.recv_timeout(Duration::from_millis(150)).is_err());
        finish.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        launch.join().unwrap().unwrap();
        assert!(launches.run(|| Ok(())).is_err());
    }
}
