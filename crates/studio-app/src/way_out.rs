//! The way out when a device or its driver does not answer.
//!
//! Studio closes by waiting for its capture thread. A driver that never returns would keep it, and with it
//! the window, for ever. The pages offer this after a while, and say what may be missing then.
use std::time::Duration;

/// After the window is gone nobody can press anything. A slow recording has needed a minute and a half to
/// finish, so this waits much longer than that.
pub const LONGEST: Duration = Duration::from_secs(300);

/// Ends this program at once, whatever its threads wait for. Windows takes back cameras, files and memory.
pub fn end_now() -> ! {
    #[cfg(windows)]
    // SAFETY: a program may always end itself. An ordinary exit would first ask every loaded library,
    // the one that hangs included.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::abort()
}
/// Ends this program after `long`, unless it has ended by itself before.
pub fn end_after(long: Duration) {
    // Without a thread it closes as it always did.
    let _ = std::thread::Builder::new().name("way-out".into()).spawn(move || {
        std::thread::sleep(long);
        end_now()
    });
}
/// The person's own choice. It runs on the window's thread and asks nobody, because anybody may be what hangs.
#[tauri::command]
pub fn studio_close_now(window: tauri::Window) {
    if window.label() == "main" {
        end_now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const HOW: &str = "LOGICCUT_TEST_HANG";

    /// Started by the test below as a program of its own. By itself it does nothing.
    #[test]
    fn a_program_that_hangs() {
        let Some(how) = std::env::var_os(HOW) else { return };
        let owner = std::thread::spawn(|| loop {
            std::thread::park();
        });
        if how == "later" {
            end_after(Duration::from_millis(300));
        } else {
            std::thread::spawn(|| end_now());
        }
        // What Studio does when it closes: it waits for a thread that never comes back.
        owner.join().unwrap();
    }
    #[test]
    fn a_program_that_hangs_can_still_be_ended() {
        for how in ["now", "later"] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["way_out::tests::a_program_that_hangs", "--exact", "--nocapture"])
                .env(HOW, how)
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let begun = Instant::now();
            while child.try_wait().unwrap().is_none() {
                if begun.elapsed() > Duration::from_secs(60) {
                    child.kill().unwrap();
                    panic!("{how}: it still hangs");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let done = child.wait_with_output().unwrap();
            let said = String::from_utf8_lossy(&done.stdout);
            assert!(done.status.success(), "{how}: {:?}", done.status);
            assert!(said.contains("running 1 test") && !said.contains("test result"), "{how}: it came back by itself: {said}");
        }
    }
}
