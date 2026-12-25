//! AI programs that are already on this PC, for Settings, Accounts.
//!
//! Looking only reads folders and file names. One program is ever started: Claude
//! Code, because it is the only one here whose documentation names a command that
//! says whether somebody is signed in (read December 25, 2026). Nothing here opens
//! another program's sign-in file, starts a sign-in, opens a chat or keeps what a
//! program said about its account.
use crate::ai_chat;
use semver::Version;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy)]
enum Base {
    Roaming,
    Local,
    Profile,
}
struct Program {
    id: &'static str,
    name: &'static str,
    file: &'static str,
    /// Folders of its own installer. "/*" stands for each folder in there.
    folders: &'static [(Base, &'static str)],
    /// Other programs have the same file name. One of these words must be in the
    /// path, or in the small start file that npm writes. Empty: the name is enough.
    marks: &'static [&'static str],
}
const PROGRAMS: &[Program] = &[
    Program {
        id: "codex",
        name: "Codex",
        file: "codex",
        // The same places where the chat looks for it.
        folders: &[
            (Base::Local, "Programs/OpenAI/Codex/bin"),
            (Base::Local, "OpenAI/Codex/bin/*"),
            (Base::Profile, ".codex/packages/standalone/current/bin"),
            (Base::Profile, ".codex/packages/standalone/current"),
        ],
        marks: &[],
    },
    Program {
        id: "claude",
        name: "Claude Code",
        file: "claude",
        folders: &[],
        // The desktop app has the same file name, and starting it opens a window.
        marks: &["claude-code", "claudecode", r"\.local\bin\claude.exe"],
    },
    Program { id: "gemini", name: "Gemini CLI", file: "gemini", folders: &[], marks: &[] },
    Program {
        id: "copilot",
        name: "GitHub Copilot",
        file: "copilot",
        folders: &[],
        marks: &["github"],
    },
    Program { id: "grok", name: "Grok CLI", file: "grok", folders: &[], marks: &[] },
    Program {
        id: "opencode",
        name: "OpenCode",
        file: "opencode",
        folders: &[(Base::Profile, ".opencode/bin")],
        marks: &[],
    },
    Program {
        id: "ollama",
        name: "Ollama",
        file: "ollama",
        folders: &[(Base::Local, "Programs/Ollama")],
        marks: &[],
    },
];
/// Many programs are put here. One that was installed while Studio is open is not
/// in Studio's PATH yet.
const SHARED: &[(Base, &str)] = &[
    (Base::Roaming, "npm"),
    (Base::Profile, ".local/bin"),
    (Base::Local, "Microsoft/WinGet/Links"),
];
/// The oldest Claude Code whose documentation describes the answer that is read
/// here. An older one could take the question for a message and send it.
const CLAUDE_ANSWERS: Version = Version::new(2, 1, 268);
const PATIENCE: Duration = Duration::from_secs(10);

struct Places {
    path: Vec<PathBuf>,
    roaming: Option<PathBuf>,
    local: Option<PathBuf>,
    profile: Option<PathBuf>,
}
impl Places {
    fn here() -> Self {
        let folder = |name| std::env::var_os(name).map(PathBuf::from);
        Self {
            path: std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect(),
            roaming: folder("APPDATA"),
            local: folder("LOCALAPPDATA"),
            profile: folder("USERPROFILE"),
        }
    }
    fn below(&self, (base, rest): &(Base, &str)) -> Vec<PathBuf> {
        let base = match base {
            Base::Roaming => &self.roaming,
            Base::Local => &self.local,
            Base::Profile => &self.profile,
        };
        let Some(base) = base.clone() else { return vec![] };
        let (rest, each) = rest.strip_suffix("/*").map_or((*rest, false), |rest| (rest, true));
        let folder = rest.split('/').fold(base, |p, part| p.join(part));
        if !each {
            return vec![folder];
        }
        std::fs::read_dir(folder).into_iter().flatten().flatten().take(32).map(|e| e.path()).collect()
    }
    /// The real file of a program, or None.
    fn find(&self, program: &Program) -> Option<PathBuf> {
        let known = program.folders.iter().chain(SHARED).flat_map(|f| self.below(f));
        let ends: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        known
            .chain(self.path.iter().cloned())
            .filter(|folder| usable(folder))
            .flat_map(|folder| ends.iter().map(move |end| (folder.clone(), *end)))
            .map(|(folder, end)| folder.join(format!("{}{end}", program.file)))
            .filter_map(|path| real(&path))
            .find(|path| program.proven(path))
    }
    fn look(&self) -> Vec<&'static Program> {
        PROGRAMS.iter().filter(|p| self.find(p).is_some()).collect()
    }
}
impl Program {
    fn proven(&self, path: &Path) -> bool {
        let has = |text: &str| {
            let text = text.to_lowercase().replace('/', r"\");
            self.marks.iter().any(|m| text.contains(m))
        };
        self.marks.is_empty() || has(&path.to_string_lossy()) || start_file(path).is_some_and(|t| has(&t))
    }
}
/// The few lines that npm writes to start a program.
fn start_file(path: &Path) -> Option<String> {
    let script = path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("exe"));
    let small = std::fs::metadata(path).is_ok_and(|f| f.len() <= 16_384);
    (script && small).then(|| std::fs::read_to_string(path).ok())?
}
/// Only folders on a disk of this PC. A network folder can be slow, and what is in
/// it belongs to somebody else.
fn usable(folder: &Path) -> bool {
    folder.is_absolute() && (!cfg!(windows) || on_a_disk(folder)) && !protected(folder)
}
fn on_a_disk(path: &Path) -> bool {
    matches!(path.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}
/// Windows keeps the programs of its store here. They may only be started from the
/// start menu, and the links in this folder can open the store itself.
fn protected(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
}
fn real(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let real = std::fs::canonicalize(path).ok().filter(|p| usable(p))?;
    match real.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => Some(PathBuf::from(plain)),
        None => Some(real),
    }
}

/// Starts a program with fixed words and gives back whether it ended well and what
/// it wrote.
type Run<'a> = &'a dyn Fn(&Path, &[&str]) -> Result<(bool, String), String>;
fn run(path: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let mut command = Command::new(path);
    command.args(args);
    // A program reads the settings of the folder it is started in, and Windows also
    // looks for other programs there. Nobody but Windows writes into this one.
    if let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p| p.is_absolute()) {
        command.current_dir(windows.join("System32"));
    }
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_none_or(private) {
            command.env_remove(name);
        }
    }
    command.env("NoDefaultCurrentDirectoryInExePath", "1").env("DISABLE_AUTOUPDATER", "1");
    ai_chat::bounded_answer(command, PATIENCE)
}
/// Keys and other addresses from the surroundings. With them the answer would be
/// about the key and not about the person's sign-in.
fn private(name: &str) -> bool {
    let name = name.to_uppercase();
    ["_KEY", "_TOKEN", "_SECRET", "_PASSWORD", "_BASE_URL"].iter().any(|end| name.ends_with(end))
        || name.starts_with("LOGICCUT_")
}

/// What a program said about its version, until its file changes.
struct Known {
    path: PathBuf,
    size: u64,
    changed: SystemTime,
    version: Version,
}
static KNOWN: Mutex<Vec<Known>> = Mutex::new(vec![]);
fn version(path: &Path, run: Run) -> Option<Version> {
    let file = std::fs::metadata(path).ok()?;
    let (size, changed) = (file.len(), file.modified().ok()?);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known().iter().find(|k| k.path == path && k.size == size && k.changed == changed) {
        return Some(k.version.clone());
    }
    let (good, said) = run(path, &["--version"]).ok()?;
    let version = good.then(|| said.split_whitespace().find_map(|w| Version::parse(w).ok()))??;
    let mut known = known();
    known.retain(|k| k.path != path);
    known.push(Known { path: path.into(), size, changed, version: version.clone() });
    Some(version)
}
/// Whether somebody is signed in to Claude Code, or None when it did not say.
fn signed_in(path: &Path, run: Run) -> Option<bool> {
    if version(path, run)? < CLAUDE_ANSWERS {
        return None;
    }
    let (good, said) = run(path, &["auth", "status"]).ok()?;
    // The answer also has the address of the person. Only this one word is read.
    let method = serde_json::from_str::<Value>(&said).ok()?["authMethod"].as_str()?.to_owned();
    match (good, method.as_str()) {
        (true, "none") | (false, _) => Some(false),
        (true, _) => Some(true),
    }
}

/// One question at a time, however often a button is pressed.
static ASKING: Mutex<()> = Mutex::new(());
fn request(places: &Places, op: &str, args: &Value, run: Run, ollama: &dyn Fn() -> Option<usize>) -> Result<Value, String> {
    match op {
        "look" => {
            let found = places.look();
            let rows: Vec<_> = found.iter().map(|p| json!({"id":p.id,"name":p.name})).collect();
            Ok(json!({"programs":rows}))
        }
        "check" => {
            let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
            match args["id"].as_str().unwrap_or("") {
                "claude" => {
                    let program = PROGRAMS.iter().find(|p| p.id == "claude");
                    let path = program.and_then(|p| places.find(p));
                    Ok(json!({"id":"claude","signed_in":path.and_then(|p| signed_in(&p, run))}))
                }
                "ollama" => {
                    let models = ollama();
                    Ok(json!({"id":"ollama","running":models.is_some(),"models":models.unwrap_or(0)}))
                }
                _ => Err("Studio cannot check this program.".into()),
            }
        }
        _ => Err("Unknown account action.".into()),
    }
}
/// Not part of `Phase6::request`, so the local control server never gets here.
#[tauri::command]
pub async fn studio_accounts(window: tauri::Window, op: String, args: Option<Value>) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("Open Accounts in the main window.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let start = |path: &Path, args: &[&str]| {
            if ai_chat::own::network_off() {
                return Err("Programs are not started in verification mode.".into());
            }
            run(path, args)
        };
        request(&Places::here(), &op, &args.unwrap_or(Value::Null), &start, &ai_chat::own::ollama_models)
    })
    .await
    .map_err(|_| "Studio could not finish that. Try again.".to_string())?
}

#[cfg(test)]
mod tests;
