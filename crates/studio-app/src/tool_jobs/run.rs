//! Run one bundled program inside its own process job and wait for one answer.
use crate::{process_job::{Limit, ProcessJob}, StudioResult};
use serde_json::Value;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// Bytes for the whole process tree together.
    pub memory: u64,
    pub processes: u32,
    /// Bytes on disk for this attempt.
    pub output: u64,
    /// Bytes that must stay free on the drive, so a recording still has room.
    pub reserve: u64,
    /// Seconds without any sign of work. There is no limit on total time.
    pub idle: f64,
}
/// What the person sees while it runs.
#[derive(Clone, Default, Debug)]
pub(crate) struct Live {
    pub stage: Option<String>,
    /// From 0 to 1, only when the program measures it.
    pub progress: Option<f64>,
}
#[derive(Debug, PartialEq)]
pub(crate) enum Stopped {
    Cancelled,
    /// Studio is closing. The job can run again.
    Closing,
    Failed(String),
}
impl From<String> for Stopped {
    fn from(text: String) -> Self {
        if text == crate::process_job::CLOSING { Self::Closing } else { Self::Failed(text) }
    }
}
impl From<&str> for Stopped {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Used {
    pub memory: u64,
    pub processes: u32,
}

const ANSWER: u64 = 16 * 1024 * 1024;
/// Rewriting a small progress file is not work. A stalled encoder does that too.
const WORK_READ: u64 = 1024 * 1024;
const WORK_MADE: u64 = 64 * 1024;

/// Only two folders are ever searched: the app's own bin folder and the folder
/// of the running program. PATH is not, so nothing else can take a tool's name.
pub(crate) fn program(name: &str, root: &Path, beside: &Path) -> StudioResult<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    [root.join("bin"), beside.to_owned()]
        .into_iter()
        .filter(|folder| folder.is_absolute())
        .find_map(|folder| {
            let real = folder.join(&file).canonicalize().ok().filter(|p| p.is_file())?;
            (real.parent() == folder.canonicalize().ok().as_deref()).then(|| folder.join(&file))
        })
        .ok_or("This Studio tool is missing. Reinstall Studio to add it again.".into())
}

/// A tool finds FFmpeg beside itself, or in the one folder Studio already uses.
pub(crate) fn command(program: &Path, preset: &str, output: &Path, ffmpeg: &Path) -> StudioResult<Command> {
    let folder = ffmpeg.parent().filter(|p| p.is_absolute() && ffmpeg.is_file())
        .ok_or("FFmpeg is missing. Reinstall Studio to add it again.")?;
    let mut cmd = Command::new(program);
    cmd.arg(preset).arg(output).arg("--json-result").current_dir(output)
        .env("PATH", folder).env_remove("FFREPORT").env_remove("AV_LOG_FORCE_COLOR");
    Ok(cmd)
}

pub(crate) const FULL: &str = "The drive is almost full, so Studio stopped to leave room for recording. Free some space and try again.";

/// Replace every full path in a message. It can hold a person's name.
fn without_paths(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let b = rest.as_bytes();
        let fresh = !out.ends_with(|c: char| c.is_ascii_alphanumeric());
        let drive = fresh && b[0].is_ascii_alphabetic() && b.get(1) == Some(&b':') && matches!(b.get(2), Some(b'\\' | b'/'));
        let share = !out.ends_with(':') && (rest.starts_with("\\\\") || rest.starts_with("//"));
        if !drive && !share {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        // A path ends at a quote, a line end or the colon before an explanation.
        let from = if drive { 2 } else { 4.min(rest.len()) };
        let from = (from..=rest.len()).find(|i| rest.is_char_boundary(*i)).unwrap_or(rest.len());
        let tail = &rest[from..];
        let end = [tail.find(": "), tail.find(['"', '\'', '<', '>', '|', '\n', '\r'])].into_iter().flatten().min().unwrap_or(tail.len());
        out.push_str("the file");
        rest = &tail[end..];
    }
    out
}

/// Keep a program's message, without paths or control characters.
pub(crate) fn plain(text: &str, folders: &[&Path]) -> String {
    let mut text = text.to_owned();
    for folder in folders {
        let name = folder.to_string_lossy();
        let short = name.strip_prefix(r"\\?\").unwrap_or(&name).to_owned();
        for form in [short.replace('\\', "\\\\"), short.replace('\\', "/"), short] {
            if !form.is_empty() { text = text.replace(&form, "the job folder"); }
        }
    }
    let text: String = without_paths(&text).chars().map(|c| if c.is_control() { ' ' } else { c }).take(400).collect();
    if text.trim().is_empty() { "The tool stopped without saying why. Try again.".into() } else { text.trim().into() }
}

pub(crate) fn size(folder: &Path, room: &mut usize) -> u64 {
    let Ok(list) = std::fs::read_dir(folder) else { return 0 };
    let mut total = 0;
    for item in list.flatten() {
        if *room == 0 { break; }
        *room -= 1;
        // DirEntry never follows a link, so nothing outside is counted.
        total += match item.metadata() {
            Ok(m) if m.is_dir() => size(&item.path(), room),
            // A file still being written shows its real length only when opened.
            Ok(m) if m.is_file() => std::fs::metadata(item.path()).map_or(m.len(), |now| now.len().max(m.len())),
            _ => 0,
        };
    }
    total
}

/// Decides when a quiet program has hung. Time asleep does not count.
struct Pulse { idle: f64, read: u64, made: u64, shown: Option<(u64, String)> }
impl Pulse {
    fn beat(&mut self, passed: Duration, read: u64, made: u64, live: &Live) -> f64 {
        let shown = live.progress.map(|p| ((p * 1e6) as u64, live.stage.clone().unwrap_or_default()));
        let moved = shown.is_some() && shown != self.shown;
        if moved || read >= self.read + WORK_READ || made >= self.made + WORK_MADE || made < self.made {
            (self.idle, self.read, self.made, self.shown) = (0., read, made, shown);
        } else {
            self.idle += passed.as_secs_f64().min(1.);
        }
        self.idle
    }
}

pub(crate) fn run(
    mut cmd: Command, input: Vec<u8>, folder: &Path, output: &Path, limits: Limits, stop: &AtomicBool, live: &Mutex<Live>,
) -> (Result<Value, Stopped>, Used) {
    let mut used = Used::default();
    let result = attempt(&mut cmd, input, folder, output, limits, stop, live, &mut used);
    (result, used)
}

#[allow(clippy::too_many_arguments)]
fn attempt(
    cmd: &mut Command, input: Vec<u8>, folder: &Path, output: &Path, limits: Limits, stop: &AtomicBool, live: &Mutex<Live>, used: &mut Used,
) -> Result<Value, Stopped> {
    if stop.load(Ordering::Acquire) { return Err(Stopped::Cancelled); }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        // No console window, and always behind capture and playback.
        std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000 | 0x0000_4000);
    }
    let (mut child, job) = ProcessJob::spawn_limited(cmd, "This Studio tool could not start. Reinstall Studio.",
        Limit { memory: limits.memory, processes: limits.processes })?;
    let mut stdin = child.stdin.take().ok_or("The tool could not start.")?;
    let mut stdout = child.stdout.take().ok_or("The tool could not start.")?;
    // The program waits for its settings, so it starts nothing before it is contained.
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        (&mut stdout).take(ANSWER + 1).read_to_end(&mut bytes)?;
        std::io::copy(&mut stdout, &mut std::io::sink())?;
        Ok::<_, std::io::Error>(bytes)
    });
    let mut pulse = Pulse { idle: 0., read: 0, made: 0, shown: None };
    let (mut last, mut measured, mut made) = (Instant::now(), None::<Instant>, 0);
    let mut why = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Err(_) => { why = Some(Stopped::from("The tool closed unexpectedly. Try again.")); break None; }
            Ok(None) => {}
        }
        if stop.load(Ordering::Acquire) { why = Some(Stopped::Cancelled); break None; }
        if let Some(value) = std::fs::read(output.join("progress.json")).ok().filter(|b| b.len() < 4096)
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            if let Ok(mut now) = live.lock() {
                let part = || Some(value["seconds"].as_f64()? / value["total"].as_f64()?);
                now.progress = value["progress"].as_f64().or_else(part).filter(|p| p.is_finite()).map(|p| p.clamp(0., 1.));
                now.stage = value["phase"].as_str().map(super::tools::stage);
            }
        }
        if measured.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            measured = Some(Instant::now());
            made = size(folder, &mut 20000);
            if made > limits.output {
                why = Some(Stopped::from("This needs more space than one job may use. Choose fewer versions or a shorter file."));
                break None;
            }
            if crate::storage::free(folder).is_some_and(|free| free < limits.reserve) {
                why = Some(Stopped::from(FULL));
                break None;
            }
        }
        let state = live.lock().map(|l| l.clone()).unwrap_or_default();
        let passed = last.elapsed();
        last = Instant::now();
        if pulse.beat(passed, job.use_so_far().transferred, made, &state) >= limits.idle {
            why = Some(Stopped::from("The tool stopped responding, so Studio ended it. Your files are unchanged. Try again."));
            break None;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let total = job.use_so_far();
    *used = Used { memory: total.peak_memory, processes: total.started };
    // Ends anything the program left behind, on success too.
    job.terminate();
    let _ = child.kill();
    let _ = child.wait();
    for _ in 0..100 {
        if job.use_so_far().active == 0 { break; }
        std::thread::sleep(Duration::from_millis(50));
    }
    let written = writer.join();
    let bytes = reader.join();
    if let Some(why) = why { return Err(why); }
    let bytes = bytes.map_err(|_| "The tool's answer could not be read. Try again.")?
        .map_err(|_| "The tool's answer could not be read. Try again.")?;
    if bytes.len() as u64 > ANSWER { return Err("The tool's answer was too long. Try a shorter file.".into()); }
    let made = size(folder, &mut 20000);
    // One answer on the last line. Anything else means it did not finish.
    let answer = bytes.split(|b| *b == b'\n').rev().map(|l| l.trim_ascii()).find(|l| !l.is_empty())
        .and_then(|line| serde_json::from_slice::<Value>(line).ok()).filter(|v| v.is_object());
    let short = total.peak_memory >= limits.memory / 100 * 95;
    match answer {
        Some(v) if v["error"].is_string() => Err(if short {
            "This file needs more memory than Studio allows for one job.".into()
        } else {
            Stopped::Failed(plain(v["error"].as_str().unwrap_or(""), &[folder]))
        }),
        Some(_) if made > limits.output => Err("This needs more space than one job may use.".into()),
        Some(v) if status.is_some_and(|s| s.success()) && matches!(written, Ok(Ok(()))) => Ok(v),
        _ if short => Err("This file needs more memory than Studio allows for one job.".into()),
        _ => Err("The tool stopped before it finished. Your files are unchanged. Try again.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const MB: u64 = 1024 * 1024;
    const FREE: Limits = Limits { memory: 2048 * MB, processes: 12, output: 64 * MB, reserve: 0, idle: 60. };

    /// Not a test by itself. The tests below run this program again as a tool.
    #[test]
    fn stand_in_tool() {
        let Ok(kind) = std::env::var("STUDIO_TEST_TOOL") else { return };
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).unwrap();
        let here = std::env::current_dir().unwrap();
        let wait = || std::thread::sleep(Duration::from_secs(120));
        match kind.as_str() {
            "echo" => println!("\n{{\"settings\":{text}}}"),
            "error" => println!("\n{}", serde_json::json!({"error":format!("Cannot open {}\\a.mp4", here.display())})),
            "quiet" => {}
            "child" => wait(),
            "tree" => {
                let mut c = again("child");
                let mut c = c.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
                std::fs::write("child.txt", c.id().to_string()).unwrap();
                drop(c.stdin.take());
                c.wait().unwrap();
            }
            // Keeps rewriting the same progress, like a stalled encoder does.
            "stall" => loop {
                std::fs::write("progress.json", "{\"progress\":0.4,\"phase\":\"square: Encoding\"}").unwrap();
                std::thread::sleep(Duration::from_millis(50));
            },
            "slow" => {
                for i in 0..25 {
                    std::fs::write("progress.json", format!("{{\"progress\":{}}}", i as f64 / 25.)).unwrap();
                    std::thread::sleep(Duration::from_secs(1));
                }
                println!("\n{{\"ok\":true}}");
            }
            "greedy" => {
                let mut hold = Vec::new();
                loop { hold.push(vec![1u8; 32 << 20]); std::hint::black_box(&hold); }
            }
            "large" => {
                std::fs::write("big.bin", vec![1u8; 8 << 20]).unwrap();
                wait();
            }
            "many" => {
                let made = (0..8).filter_map(|_| again("child").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().ok()).collect::<Vec<_>>();
                println!("\n{{\"made\":{}}}", made.len());
                std::process::exit(0);
            }
            _ => unreachable!(),
        }
        std::process::exit(0);
    }
    fn again(kind: &str) -> Command {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "tool_jobs::run::tests::stand_in_tool", "--nocapture", "--test-threads=1"]).env("STUDIO_TEST_TOOL", kind);
        c
    }
    fn play(kind: &str, limits: Limits, stop: Arc<AtomicBool>, dir: &Path) -> (Result<Value, Stopped>, Used, Live) {
        let mut c = again(kind);
        c.current_dir(dir);
        let live = Mutex::new(Live::default());
        let (result, used) = run(c, b"{\"a\":1}".to_vec(), dir, dir, limits, &stop, &live);
        (result, used, live.into_inner().unwrap())
    }
    fn simple(kind: &str, limits: Limits) -> (Result<Value, Stopped>, Used, Live) {
        play(kind, limits, Default::default(), tempfile::tempdir().unwrap().path())
    }
    fn says(r: &Result<Value, Stopped>, part: &str) -> bool {
        matches!(r, Err(Stopped::Failed(t)) if t.contains(part))
    }

    #[test]
    fn one_answer_comes_back_and_everything_else_is_a_plain_error() {
        assert_eq!(simple("echo", FREE).0.unwrap()["settings"]["a"], 1);
        assert!(says(&simple("quiet", FREE).0, "before it finished"));
        let (error, ..) = simple("error", FREE);
        assert!(says(&error, "Cannot open the job folder\\a.mp4"), "{error:?}");
    }
    #[cfg(windows)]
    #[test]
    fn cancel_ends_the_program_and_everything_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let (flag, file) = (stop.clone(), dir.path().join("child.txt"));
        let press = std::thread::spawn(move || {
            let pid = loop {
                if let Some(pid) = std::fs::read_to_string(&file).ok().and_then(|t| t.parse::<u32>().ok()) { break pid; }
                std::thread::sleep(Duration::from_millis(20));
            };
            assert!(alive(pid));
            flag.store(true, Ordering::Release);
            pid
        });
        let (result, used, _) = play("tree", FREE, stop, dir.path());
        assert_eq!(result, Err(Stopped::Cancelled));
        assert!(used.processes >= 2);
        // Windows counts a process as gone a moment before its handle closes.
        let (child, since) = (press.join().unwrap(), Instant::now());
        while alive(child) {
            assert!(since.elapsed() < Duration::from_secs(5), "The child outlived the job");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[cfg(windows)]
    fn alive(pid: u32) -> bool {
        use windows_sys::Win32::{Foundation::{CloseHandle, WAIT_TIMEOUT}, System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE}};
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if h.is_null() { return false; }
            let live = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
            CloseHandle(h);
            live
        }
    }
    #[test]
    fn a_stalled_program_is_stopped_but_a_slow_one_is_not() {
        let quick = Limits { idle: 12., ..FREE };
        let (stalled, _, live) = simple("stall", quick);
        assert!(says(&stalled, "stopped responding"), "{stalled:?}");
        assert_eq!(live.stage.as_deref(), Some("Square: Encoding"));
        // Runs for more than twice the quiet limit, and finishes.
        assert_eq!(simple("slow", quick).0.unwrap()["ok"], true);
    }
    #[cfg(windows)]
    #[test]
    fn memory_disk_and_process_limits_hold() {
        let (greedy, used, _) = simple("greedy", Limits { memory: 256 * MB, ..FREE });
        assert!(says(&greedy, "more memory"), "{greedy:?}");
        // Windows counts the block it refused, so the peak can pass the limit by one.
        assert!(used.memory <= 300 * MB, "{}", used.memory / MB);
        assert!(says(&simple("large", Limits { output: 4 * MB, ..FREE }).0, "more space"));
        assert!(says(&simple("large", Limits { reserve: u64::MAX, ..FREE }).0, "almost full"));
        assert_eq!(simple("many", Limits { processes: 4, ..FREE }).0.unwrap()["made"], 3);
    }
    #[test]
    fn a_message_never_holds_a_path() {
        for (text, want) in [
            (r"moov atom not found C:\Users\Jo Smith\my clip.mp4: Invalid data", "moov atom not found the file: Invalid data"),
            (r#"Cannot open "D:/private/a.mov" now"#, r#"Cannot open "the file" now"#),
            (r"C:\\Users\\Jo\\a.mp4", "the file"), (r"Error \\server\share\Jo\a.mp4: gone", "Error the file: gone"),
            (r"\\?\C:\Users\Jo\é.mp4", "the file"), ("Ratio 16:9, see a/b and https://x.y", "Ratio 16:9, see a/b and https://x.y"), ("C:/", "the file"), ("//", "the file"),
        ] {
            assert_eq!(plain(text, &[]), want);
        }
    }
    #[test]
    fn a_sleeping_computer_is_not_a_hung_tool() {
        let mut p = Pulse { idle: 0., read: 0, made: 0, shown: None };
        assert_eq!(p.beat(Duration::from_secs(28800), 0, 0, &Live::default()), 1.);
        assert_eq!(p.beat(Duration::from_millis(500), WORK_READ, 0, &Live::default()), 0.);
        assert_eq!(p.beat(Duration::from_millis(500), WORK_READ + 9000, 0, &Live::default()), 0.5);
    }
    #[test]
    fn a_tool_is_found_only_in_the_app_and_never_on_the_path() {
        let d = tempfile::tempdir().unwrap();
        let (root, beside) = (d.path().join("app"), d.path().join("exe"));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::create_dir_all(&beside).unwrap();
        assert!(program("cmd", &root, &beside).is_err());
        let name = format!("media-tools{}", std::env::consts::EXE_SUFFIX);
        std::fs::write(beside.join(&name), "").unwrap();
        assert_eq!(program("media-tools", &root, &beside).unwrap(), beside.join(&name));
        std::fs::write(root.join("bin").join(&name), "").unwrap();
        assert_eq!(program("media-tools", &root, &beside).unwrap(), root.join("bin").join(&name));
        assert!(program("media-tools", Path::new("app"), Path::new(".")).is_err());
        let c = command(&root.join("bin").join(&name), "qc", &beside, &beside.join(&name)).unwrap();
        assert!(c.get_envs().any(|(k, v)| k == "PATH" && v == Some(beside.as_os_str())));
        assert!(command(&beside.join(&name), "qc", &beside, Path::new("ffmpeg")).is_err());
    }
}
