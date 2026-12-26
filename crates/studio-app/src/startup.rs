//! What can stop Studio before its window opens, said in words a person can act
//! on. The program has no console, so anything else would close it silently.
use obs_bridge::Error;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::Duration,
};

/// Where the window keeps its own data, inside Studio's folder.
pub const WINDOW_FOLDER: &str = "webview";
/// The engine and the window each start in a few seconds. After two minutes, not
/// even a slow PC is still busy with them.
pub const LIMIT: Duration = Duration::from_secs(120);

const NETWORK: &str = "Studio can't run from a network folder.

Copy the whole LogicCut Studio folder to this PC, then open Studio from there.";
const ENGINE_MISSING: &str = "Studio can't find its recording engine.

The obs-runtime folder must be next to logiccut-studio.exe. If you opened Studio from inside the zip file, choose Extract All first. Then open it from the new folder.";
const ENGINE_BROKEN: &str = "Studio's recording engine could not load.

A file is missing, or a security program blocked it. Extract the whole zip file again into a new folder, then open Studio from there.";
const INCOMPLETE: &str = "Studio's folder is not complete.

The zip file was not extracted to the end, or a security program removed a file. Extract the whole zip file again into a new folder, then open Studio from there.";
/// Without these files Studio opens and fails later, or gives a wrong reason. The last
/// one is also the last file in the zip.
const NEEDED: [&str; 8] = [
    "obs-runtime/bin/64bit/libobs-d3d11.dll",
    "obs-runtime/bin/64bit/libobs-winrt.dll",
    "obs-runtime/bin/64bit/obs-ffmpeg-mux.exe",
    "obs-runtime/core/obs-ffmpeg/obs-ffmpeg.dll",
    "obs-runtime/core/obs-x264/obs-x264.dll",
    "obs-runtime/data/libobs/default.effect",
    "scripts/logiccut_worker.py",
    "vcruntime140_1.dll",
];
const ENGINE_SILENT: &str = "Studio's recording engine is not answering.

Restart the PC, then open Studio again. If it happens again, install the newest driver for your graphics card.";
const MEDIA: &str = "Studio needs the media features of Windows, and this PC doesn't have them.

Open Windows Settings and search for Optional features. Add the Media Feature Pack and restart the PC, then open Studio again.";
const GRAPHICS: &str = "Studio could not start this PC's graphics.

It needs a graphics card with DirectX 11. Install the newest driver for your graphics card and restart the PC, then open Studio again.";
const PREVIEW: &str = "Studio could not start its live picture.

A security program may be blocking it. Allow logiccut-studio.exe in that program, then open Studio again.";
const WEB_VIEW: &str =
    "Studio needs Microsoft Edge WebView2 to draw its window, and this PC doesn't have it.

Install the WebView2 Runtime from Microsoft, then open Studio again:
https://developer.microsoft.com/microsoft-edge/webview2/";
const WINDOW: &str = "Studio could not open its window.

Restart the PC, then open Studio again. If that doesn't help, open Windows Settings, find Microsoft Edge WebView2 Runtime under Installed apps, and repair it.";

fn with_details(text: &str, details: &str) -> String {
    format!("{text}\n\nDetails: {}", details.trim())
}

/// Everything Studio can check about its own folder before the engine starts.
pub fn check(root: &Path) -> Result<(), String> {
    let chosen = ["OBS_DLL_PATH", "OBS_ROOT"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    check_folder(root, chosen || libobs_sys::folders::is_checkout(root))
}
fn check_folder(root: &Path, engine_elsewhere: bool) -> Result<(), String> {
    if on_network(root) {
        return Err(NETWORK.into());
    }
    if !engine_elsewhere && !root.join("obs-runtime/bin/64bit/obs.dll").is_file() {
        return Err(ENGINE_MISSING.into());
    }
    let missing = NEEDED.iter().find(|file| !root.join(file).is_file());
    if let Some(file) = missing.filter(|_| !engine_elsewhere) {
        return Err(with_details(INCOMPLETE, &format!("{file} is missing.")));
    }
    // The deepest folder Studio needs. If only this one is blocked, the web view
    // shows its own message over an empty window.
    let folder = crate::artifact_dir(root).join(WINDOW_FOLDER);
    let probe = folder.join(format!("write-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&probe, "Studio"))
        .and_then(|()| std::fs::remove_file(&probe))
        .map_err(|error| {
            format!(
                "Studio can't save files in its own folder.\n\nFolder: {}\n\nMove the whole LogicCut Studio folder to a place where you can save files, such as a new folder on drive C. Then open Studio from there.\n\nWindows says: {error}",
                root.display()
            )
        })
}
/// A mapped drive letter also leads to a network folder.
fn on_network(root: &Path) -> bool {
    let text = root.canonicalize().unwrap_or_else(|_| root.into());
    let text = text.to_string_lossy();
    text.starts_with(r"\\?\UNC\") || (text.starts_with(r"\\") && !text.starts_with(r"\\?\"))
}
pub fn web_view<T, E>(version: Result<T, E>) -> Result<(), String> {
    version.map(|_| ()).map_err(|_| WEB_VIEW.into())
}
/// A Studio that has just closed can hold the window's folder for a minute, and a
/// damaged folder never opens again. A second one inside it opens at once.
pub fn in_a_free_folder<T, E>(
    root: &Path,
    mut open: impl FnMut(PathBuf) -> Result<T, E>,
) -> Result<T, E> {
    let usual = crate::artifact_dir(root).join(WINDOW_FOLDER);
    let second = usual.join("second");
    open(usual).or_else(|_| open(second))
}
/// Windows ties a window to the thread that opens it, so `work` stays on this one
/// and another thread calls `late` if it takes too long.
pub fn watched<T>(
    limit: Duration,
    late: impl FnOnce() + Send + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let (done, waiting) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if waiting.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
            late();
        }
    });
    let result = work();
    drop(done);
    result
}
pub fn window(error: &dyn std::fmt::Display) -> String {
    with_details(WINDOW, &error.to_string())
}
pub fn preview(error: &str) -> String {
    with_details(PREVIEW, error)
}
pub fn silent_engine() -> String {
    ENGINE_SILENT.into()
}
pub fn engine(error: &Error) -> String {
    use libobs_sys::LoadError;
    let mut details = error.to_string();
    let mut cause = std::error::Error::source(error);
    while let Some(inner) = cause {
        let text = inner.to_string();
        if !details.contains(&text) {
            details = format!("{details}. {text}");
        }
        cause = inner.source();
    }
    let text = match error {
        Error::Load(LoadError::Media(_)) => MEDIA,
        Error::Load(LoadError::Library(_) | LoadError::Path(_) | LoadError::Startup) => {
            ENGINE_BROKEN
        }
        // -5 means that the graphics part of the engine itself was not found.
        Error::Native(text) if text.ends_with("video initialization failed: -5") => ENGINE_BROKEN,
        Error::Native(text) if text.starts_with("video initialization failed") => GRAPHICS,
        _ => return unexpected(&details),
    };
    with_details(text, &details)
}
pub fn unexpected(details: &str) -> String {
    format!(
        "Studio had a problem it did not expect and has to close.\n\nOpen it again. If it happens again, report it at https://github.com/byronwade/logiccut-studio/issues with these details:\n\n{}",
        details.trim()
    )
}

static SCRIPTED: AtomicBool = AtomicBool::new(false);
static CLOSING: AtomicBool = AtomicBool::new(false);
static LEAVING: AtomicBool = AtomicBool::new(false);
static MESSAGE_THREAD: AtomicU32 = AtomicU32::new(0);

/// From here on no failure is silent. Test scripts have nobody to press OK, so
/// their problems go to the log.
pub fn watch(scripted: bool) {
    SCRIPTED.store(scripted, Ordering::Relaxed);
    #[cfg(windows)]
    watch_crashes();
    if !scripted {
        std::panic::set_hook(Box::new(|problem| stop(&unexpected(&problem.to_string()))));
    }
}
/// The person has closed Studio. A crash from here on needs no message.
pub fn leaving() {
    LEAVING.store(true, Ordering::Relaxed);
}
/// A crash in a driver or in another company's add-on ends the program at once,
/// and the panic hook never hears of it. This is the last place to say something.
#[cfg(windows)]
fn watch_crashes() {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SetUnhandledExceptionFilter, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    unsafe extern "system" fn crashed(problem: *const EXCEPTION_POINTERS) -> i32 {
        // A crash while the message itself is drawn must end the program as well.
        let in_message = MESSAGE_THREAD.load(Ordering::Relaxed) == GetCurrentThreadId();
        if in_message || LEAVING.load(Ordering::Relaxed) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let record = &*(*problem).ExceptionRecord;
        let file = file_at(record.ExceptionAddress);
        let code = record.ExceptionCode;
        stop(&unexpected(&format!("{file} stopped working ({code:#x})")))
    }
    unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
}
/// The program file this piece of code came from.
#[cfg(windows)]
fn file_at(address: *const std::ffi::c_void) -> String {
    use windows_sys::Win32::System::{
        ProcessStatus::K32GetMappedFileNameW, Threading::GetCurrentProcess,
    };
    let mut path = [0u16; 1024];
    let size = path.len() as u32;
    let length =
        unsafe { K32GetMappedFileNameW(GetCurrentProcess(), address, path.as_mut_ptr(), size) };
    let path = String::from_utf16_lossy(&path[..length as usize]);
    match path.rsplit('\\').next() {
        Some(name) if !name.is_empty() => name.into(),
        _ => "An unknown file".into(),
    }
}
/// Show the message, then end the program.
pub fn stop(text: &str) -> ! {
    // One message is enough when several threads fail together.
    if CLOSING.swap(true, Ordering::SeqCst) {
        loop {
            std::thread::park();
        }
    }
    // Printing with nowhere to print to must not become a second problem.
    let _ = writeln!(std::io::stderr(), "{text}");
    if !SCRIPTED.load(Ordering::Relaxed) {
        show(text);
    }
    // Engine threads can still be running. A normal exit would wait for them.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 1);
    }
    std::process::exit(1)
}
#[cfg(windows)]
fn show(text: &str) {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND},
    };
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let (text, title) = (wide(text), wide("LogicCut Studio"));
    let (started, waiting) = mpsc::channel();
    // The box runs a message loop. On its own thread it cannot hand messages to
    // a window that has just failed.
    let own = std::thread::Builder::new().spawn(move || unsafe {
        MESSAGE_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        let _ = started.send(());
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    });
    // After some crashes Windows cannot start a thread any more. Closing without
    // the message is better than a Studio that runs on without a window.
    if let Ok(shown) = own {
        if waiting.recv_timeout(Duration::from_secs(5)).is_ok() {
            let _ = shown.join();
        }
    }
}
#[cfg(not(windows))]
fn show(_text: &str) {}

#[cfg(test)]
mod tests {
    use super::*;
    use libobs_sys::LoadError;

    /// Says what is wrong in the first line and what to do in the next.
    fn plain(text: &str) {
        let mut parts = text.split("\n\n");
        let problem = parts.next().unwrap();
        let advice = parts.next().unwrap();
        assert!(
            problem.starts_with("Studio") && problem.ends_with('.'),
            "{text}"
        );
        assert!(advice.len() > 40, "{text}");
        for jargon in ["libobs", "obs.dll", "panic", "null", "mutex"] {
            assert!(
                !problem.contains(jargon) && !advice.contains(jargon),
                "{text}"
            );
        }
    }

    /// Every file that Studio looks for before it starts.
    fn unpacked() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for file in NEEDED.iter().chain(&["obs-runtime/bin/64bit/obs.dll"]) {
            let file = folder.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, []).unwrap();
        }
        folder
    }

    #[test]
    fn an_unfinished_unzip_is_not_blamed_on_the_graphics_card() {
        for file in NEEDED {
            let folder = unpacked();
            std::fs::remove_file(folder.path().join(file)).unwrap();
            let text = check_folder(folder.path(), false).unwrap_err();
            plain(&text);
            assert!(text.contains("Extract the whole zip") && text.contains(file));
            // A copy that uses an engine elsewhere has none of these files.
            assert_eq!(check_folder(folder.path(), true), Ok(()));
        }
    }

    #[test]
    fn a_folder_that_cannot_be_written_to_is_named() {
        let folder = unpacked();
        assert_eq!(check_folder(folder.path(), false), Ok(()));
        let own = folder.path().join("target").join(WINDOW_FOLDER);
        assert!(
            std::fs::read_dir(&own).unwrap().next().is_none(),
            "the write test leaves nothing behind"
        );
        // A file in the place of a folder fails like a protected folder does.
        for blocked in [own, folder.path().join("target")] {
            std::fs::remove_dir_all(&blocked).unwrap();
            std::fs::write(&blocked, []).unwrap();
            let text = check_folder(folder.path(), false).unwrap_err();
            plain(&text);
            assert!(text.contains(&folder.path().display().to_string()));
            assert!(text.contains("Windows says: "));
            std::fs::remove_file(&blocked).unwrap();
            std::fs::create_dir(&blocked).unwrap();
        }
    }

    #[test]
    fn a_window_folder_in_use_does_not_stop_studio() {
        let root = tempfile::tempdir().unwrap();
        let usual = root.path().join("target").join(WINDOW_FOLDER);
        let mut tried = vec![];
        let opened = in_a_free_folder(root.path(), |folder| {
            tried.push(folder);
            match tried.len() {
                1 => Err("The requested resource is in use."),
                _ => Ok(()),
            }
        });
        assert_eq!(opened, Ok(()));
        assert_eq!(tried[0], usual);
        // Inside the usual folder, so the rule that keeps media out covers it too.
        assert!(tried[1] != usual && tried[1].starts_with(&usual));

        let mut count = 0;
        let opened = in_a_free_folder(root.path(), |_| {
            count += 1;
            Ok::<_, ()>(())
        });
        assert_eq!(
            (opened, count),
            (Ok(()), 1),
            "a free folder is the only one used"
        );
    }

    #[test]
    fn a_window_that_never_answers_ends_in_a_message() {
        let (tell, told) = mpsc::channel();
        let in_time = tell.clone();
        let late = move || in_time.send("too early").unwrap();
        assert_eq!(watched(Duration::from_secs(60), late, || 7), 7);
        watched(
            Duration::from_millis(50),
            move || tell.send("late").unwrap(),
            || assert_eq!(told.recv_timeout(Duration::from_secs(30)), Ok("late")),
        );
        plain(&window(&"The window did not open within two minutes."));
    }

    /// Only the next test starts this one, in a program of its own.
    #[cfg(windows)]
    #[test]
    #[ignore = "crashes on purpose"]
    fn crash_on_purpose() {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            RaiseException, SetErrorMode, SEM_NOGPFAULTERRORBOX,
        };
        watch(true);
        match std::env::var("LOGICCUT_TEST_CRASH").as_deref() {
            Ok("while leaving") => leaving(),
            Ok("in the message") => MESSAGE_THREAD.store(
                unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
                Ordering::Relaxed,
            ),
            _ => {}
        }
        // What Windows raises when a program touches memory that is not its own.
        unsafe {
            SetErrorMode(SEM_NOGPFAULTERRORBOX);
            RaiseException(0xC000_0005, 0, 0, std::ptr::null());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_crash_in_a_driver_or_an_add_on_is_not_silent() {
        let crash = |moment: &str| {
            let end = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "startup::tests::crash_on_purpose",
                    "--exact",
                    "--ignored",
                    "--nocapture",
                ])
                .env("LOGICCUT_TEST_CRASH", moment)
                .output()
                .unwrap();
            (
                end.status.code(),
                String::from_utf8_lossy(&end.stderr).into_owned(),
            )
        };
        let (code, text) = crash("at work");
        assert_eq!(code, Some(1), "{text}");
        let message = &text[text.find("Studio had a problem").expect(&text)..];
        plain(message);
        assert!(
            message.contains(".dll stopped working (0xc0000005)"),
            "{message}"
        );

        // Whoever has just closed Studio gets no message about the way it ended.
        // A crash of the message itself must not leave Studio running unseen.
        for moment in ["while leaving", "in the message"] {
            let (code, text) = crash(moment);
            assert_eq!(code, Some(0xC000_0005_u32 as i32), "{moment}: {text}");
            assert!(!text.contains("Studio had a problem"), "{moment}: {text}");
        }
    }

    #[test]
    fn a_program_opened_from_inside_the_zip_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let text = check_folder(folder.path(), false).unwrap_err();
        plain(&text);
        assert!(text.contains("Extract All"));
        assert!(!folder.path().join("target").exists());
        assert_eq!(check_folder(folder.path(), true), Ok(()));
    }

    #[test]
    fn network_folders_are_recognized() {
        assert!(on_network(Path::new(r"\\server\share\Studio")));
        assert!(on_network(Path::new(r"\\?\UNC\server\share\Studio")));
        assert!(!on_network(&std::env::temp_dir()));
        plain(NETWORK);
    }

    #[test]
    fn every_engine_failure_has_its_own_advice() {
        // Windows refuses this file the way it refuses a damaged one.
        let folder = tempfile::tempdir().unwrap();
        let damaged = folder.path().join("obs.dll");
        std::fs::write(&damaged, "not a library").unwrap();
        let load = libobs_sys::ObsLibrary::load(&damaged).err().unwrap();
        assert!(matches!(load, LoadError::Library(_)));
        for (error, expected) in [
            (Error::Load(load), ENGINE_BROKEN),
            (Error::Load(LoadError::Path("gone".into())), ENGINE_BROKEN),
            (Error::Load(LoadError::Startup), ENGINE_BROKEN),
            (Error::Load(LoadError::Media("RTWorkQ.dll".into())), MEDIA),
            (
                Error::Native("video initialization failed: -5".into()),
                ENGINE_BROKEN,
            ),
            (
                Error::Native("video initialization failed: -1".into()),
                GRAPHICS,
            ),
            (
                Error::Native("video initialization failed: -2".into()),
                GRAPHICS,
            ),
        ] {
            let text = engine(&error);
            plain(&text);
            assert!(text.starts_with(expected), "{text}");
            assert!(text.contains("Details: "), "{text}");
        }
        let other = engine(&Error::Native("audio initialization failed".into()));
        plain(&other);
        assert!(other.contains("/logiccut-studio/issues") && other.contains("audio"));
    }

    #[test]
    fn the_other_messages_are_plain_too() {
        for text in [
            web_view(Err::<(), _>("missing")).unwrap_err(),
            window(&"no window"),
            preview("no port"),
            silent_engine(),
            unexpected("thread 'main' panicked"),
        ] {
            plain(&text);
        }
        assert_eq!(web_view(Ok::<_, String>("131.0")), Ok(()));
    }
}
