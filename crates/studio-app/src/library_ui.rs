//! First-run storage preflight, before capture, account access or previews.
use std::{env, process::Command};
use studio_app::{application_root, artifact_dir, library, storage, StudioResult};

#[cfg(windows)]
fn message(title: &str, body: &str, buttons: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
    let text: Vec<u16> = body.encode_utf16().chain([0]).collect();
    let heading: Vec<u16> = title.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            heading.as_ptr(),
            buttons,
        )
    }
}
/// One line per version: which one, how much is in it, when it was last used.
fn describe(item: &storage::Candidate) -> String {
    let size = match item.bytes {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b => format!("{:.1} MB", b as f64 / 1e6),
    };
    let changed = item.changed.map_or(String::new(), |time| {
        let time: chrono::DateTime<chrono::Local> = time.into();
        format!("  ·  last changed {}", time.format("%b %-d, %Y"))
    });
    let noun = if item.files == 1 { "file" } else { "files" };
    format!("{}\n{} {noun}  ·  {size}{changed}", item.name(), item.files)
}
fn wording(filled: bool) -> (&'static str, &'static str, &'static str) {
    if filled {
        (
            "Bring in projects from an earlier version?",
            "Studio adds them to this library. Anything already here stays as it is, and the earlier version stays in place.",
            "Keep only this library",
        )
    } else {
        (
            "Bring in projects from an earlier version?",
            "Studio copies one version, checks the copy and leaves the original in place.",
            "Start with an empty library",
        )
    }
}

/// Windows task dialogs. Loaded by name so test programs without the common
/// controls manifest still start.
#[cfg(windows)]
mod dialog {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{Controls::*, WindowsAndMessaging::SendMessageW},
    };
    type Indirect = unsafe extern "system" fn(
        *const TASKDIALOGCONFIG,
        *mut i32,
        *mut i32,
        *mut i32,
    ) -> i32;
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
    fn indirect() -> Option<Indirect> {
        unsafe {
            let library = LoadLibraryW(wide("comctl32.dll").as_ptr());
            if library.is_null() {
                return None;
            }
            GetProcAddress(library, c"TaskDialogIndirect".as_ptr().cast())
                .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Indirect>(f))
        }
    }
    pub const COPY: i32 = 101;
    pub const FRESH: i32 = 102;
    pub const LATER: i32 = 103;
    /// The button and the chosen line, or None where Windows can't show it.
    pub fn ask(
        title: &str,
        body: &str,
        lines: &[String],
        first: usize,
        fresh: &str,
    ) -> Option<(i32, usize)> {
        let show = indirect()?;
        let (title, body, window) = (wide(title), wide(body), wide("LogicCut Studio"));
        let lines: Vec<_> = lines.iter().map(|s| wide(s)).collect();
        let radios: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(i, s)| TASKDIALOG_BUTTON {
                nButtonID: 1000 + i as i32,
                pszButtonText: s.as_ptr(),
            })
            .collect();
        let names = [wide("Copy to my library"), wide(fresh), wide("Decide later")];
        let buttons: Vec<_> = names
            .iter()
            .zip([COPY, FRESH, LATER])
            .map(|(s, id)| TASKDIALOG_BUTTON {
                nButtonID: id,
                pszButtonText: s.as_ptr(),
            })
            .collect();
        // SAFETY: Every pointer lives until the modal call returns.
        unsafe {
            let mut config: TASKDIALOGCONFIG = std::mem::zeroed();
            config.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
            config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT;
            config.pszWindowTitle = window.as_ptr();
            config.pszMainInstruction = title.as_ptr();
            config.pszContent = body.as_ptr();
            config.cButtons = buttons.len() as u32;
            config.pButtons = buttons.as_ptr();
            config.nDefaultButton = COPY;
            config.cRadioButtons = radios.len() as u32;
            config.pRadioButtons = radios.as_ptr();
            config.nDefaultRadioButton = 1000 + first as i32;
            let (mut button, mut radio) = (0, 0);
            (show(&config, &mut button, &mut radio, std::ptr::null_mut()) == 0)
                .then_some((button, (radio - 1000).max(0) as usize))
        }
    }

    static PERCENT: AtomicU32 = AtomicU32::new(0);
    static DONE: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn tick(
        window: HWND,
        message: u32,
        _: WPARAM,
        _: LPARAM,
        _: isize,
    ) -> i32 {
        let done = DONE.load(Ordering::Acquire);
        if message == TDN_TIMER as u32 {
            let at = PERCENT.load(Ordering::Relaxed) as usize;
            SendMessageW(window, TDM_SET_PROGRESS_BAR_POS as u32, at, 0);
            if done {
                SendMessageW(window, TDM_CLICK_BUTTON as u32, 2, 0);
            }
        }
        // S_FALSE keeps the window while files are still being copied.
        (message == TDN_BUTTON_CLICKED as u32 && !done) as i32
    }
    /// Appears only when a copy takes longer than a moment.
    pub struct Progress(Option<std::thread::JoinHandle<()>>);
    impl Progress {
        pub fn start() -> Self {
            Self(Some(std::thread::spawn(|| {
                for _ in 0..8 {
                    std::thread::park_timeout(std::time::Duration::from_millis(100));
                    if DONE.load(Ordering::Acquire) {
                        return;
                    }
                }
                let Some(show) = indirect() else { return };
                let title = wide("Copying your earlier work");
                let body = wide("Studio opens when the copy is checked. The original stays in place.");
                let (window, label) = (wide("LogicCut Studio"), wide("Please wait"));
                let button = [TASKDIALOG_BUTTON {
                    nButtonID: 2,
                    pszButtonText: label.as_ptr(),
                }];
                // SAFETY: As above. The callback only reads the two atomics.
                unsafe {
                    let mut config: TASKDIALOGCONFIG = std::mem::zeroed();
                    config.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
                    config.dwFlags = TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER;
                    config.pszWindowTitle = window.as_ptr();
                    config.pszMainInstruction = title.as_ptr();
                    config.pszContent = body.as_ptr();
                    config.cButtons = 1;
                    config.pButtons = button.as_ptr();
                    config.pfCallback = Some(tick);
                    show(
                        &config,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    );
                }
            })))
        }
        pub fn set(done: u64, total: u64) {
            PERCENT.store((done * 100 / total.max(1)) as u32, Ordering::Relaxed);
        }
    }
    impl Drop for Progress {
        fn drop(&mut self) {
            DONE.store(true, Ordering::Release);
            if let Some(thread) = self.0.take() {
                thread.thread().unpark();
                let _ = thread.join();
            }
        }
    }
}

fn choose(items: &[storage::Candidate], filled: bool) -> StudioResult<storage::Choice> {
    use storage::Choice;
    #[cfg(windows)]
    {
        let (title, body, fresh) = wording(filled);
        let first = storage::suggested(items);
        let lines: Vec<_> = items.iter().map(describe).collect();
        if let Some((button, line)) = dialog::ask(title, body, &lines, first, fresh) {
            return Ok(match button {
                dialog::COPY => Choice::Copy(line),
                dialog::FRESH => Choice::Fresh,
                _ => Choice::Later,
            });
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO};
        let prompt = format!("{body}\n\n{}\n\nNo opens Studio without it. Studio asks again next time.", lines[first]);
        if message(title, &prompt, MB_ICONQUESTION | MB_YESNO) == IDYES {
            return Ok(Choice::Copy(first));
        }
    }
    #[cfg(not(windows))]
    let _ = (items, filled, wording(filled), describe);
    Ok(Choice::Later)
}

pub fn prepare() {
    let mut args = env::args().skip(1);
    let migrate = args.next().is_some_and(|a| a == "--prepare-library");
    let previous = migrate.then(|| args.next()).flatten();
    // Scripts and tests must never wait for a window nobody sees.
    let quiet = migrate || env::args().any(|s| matches!(s.as_str(), "--serve-ui" | "--verify-ui"));
    let result = application_root().and_then(|root| {
        #[cfg(windows)]
        let visible = std::cell::RefCell::new(None);
        let progress = |_done: u64, _total: u64| {
            #[cfg(windows)]
            if !quiet {
                dialog::Progress::set(_done, _total);
                visible.borrow_mut().get_or_insert_with(dialog::Progress::start);
            }
        };
        library::prepare(&root, previous.as_deref(), &progress, |options, filled| {
            if !quiet {
                choose(options, filled)
            } else if filled || !migrate {
                Ok(storage::Choice::Later)
            } else {
                Err("Several libraries found. Open Studio to choose the library.".into())
            }
        })
    });
    if let Err(reason) = result {
        eprintln!("Could not open the Studio library. {reason}");
        #[cfg(windows)]
        if !quiet {
            message("LogicCut Studio · Library unavailable",&format!("{reason}\n\nStudio closed without replacing your library. Check your disk space and file permissions, then try again."),windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING);
        }
        std::process::exit(2)
    }
    if migrate {
        let report = library::report();
        let messages: Vec<_> = ["warnings", "notes"]
            .iter()
            .flat_map(|key| report[*key].as_array().into_iter().flatten())
            .filter_map(|text| text.as_str())
            .collect();
        for text in &messages {
            eprintln!("{text}");
        }
        if !messages.is_empty() {
            std::process::exit(3);
        }
        std::process::exit(0);
    }
    if env::args().any(|a| a == "--verify-ui") && env::var_os("LOGICCUT_AUTH_HOME").is_none() {
        env::set_var(
            "LOGICCUT_AUTH_HOME",
            artifact_dir(&application_root().expect("application directory")).join("review-auth"),
        );
    }
    // Also route the isolated OBS module configuration away from the app.
    if let Ok(root) = application_root() {
        env::set_var(
            "LOGICCUT_MODULE_DIR",
            artifact_dir(&root).join("obs-module-config"),
        );
    }
}

#[tauri::command]
pub async fn studio_show_storage(window: tauri::Window, place: String) -> StudioResult<()> {
    if !matches!(window.label(), "main" | "panel-outputs" | "panel-live") {
        return Err("Open local files from Settings.".into());
    }
    let library = artifact_dir(&application_root()?);
    let path = match place.as_str() {
        "library" => library.clone(),
        "recordings" => library.join("recordings"),
        // Only the folder Studio itself recorded, and only while it is there.
        "previous" => {
            storage::previous(&library).ok_or("The earlier version is no longer there.")?
        }
        _ => return Err("Choose the library or the recordings folder.".into()),
    };
    if !path.is_dir()
        || place != "previous" && !path
            .canonicalize()
            .ok()
            .zip(library.canonicalize().ok())
            .is_some_and(|(p, b)| p.starts_with(b))
    {
        return Err("This folder is currently unavailable.".into());
    }
    #[cfg(windows)]
    let command =
        std::path::PathBuf::from(env::var_os("SystemRoot").ok_or("Windows folder unavailable.")?)
            .join("explorer.exe");
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let command = "xdg-open";
    let mut child = Command::new(command)
        .arg(path)
        .spawn()
        .map_err(|_| "Open the library from your file manager.")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
