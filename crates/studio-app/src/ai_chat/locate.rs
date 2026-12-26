//! Which Codex program Studio starts: the newest one among the places its own
//! installers use. PATH is never searched, and a program kept inside a protected
//! Windows app folder is never started, even through a link.
use semver::Version;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const NPM: &str = "npm install -g @openai/codex@latest";
const INSTALLER: &str =
    r#"powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex""#;

/// Waiting for a copy that hangs takes ten seconds. The page can ask twice in a
/// row, so for this long the answer stays the same.
const JUST_NOW: Duration = Duration::from_secs(3);
pub(super) const NOT_ANSWERING: &str = "The ChatGPT helper is slow to start. Try again in a moment.";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Runtime {
    pub path: PathBuf,
    pub version: Version,
    /// What a person types to update it.
    pub update: &'static str,
}
pub(super) fn missing() -> String {
    format!("Studio needs the Codex program to reach ChatGPT. To install it, run this in PowerShell, then try again:\n{INSTALLER}")
}
pub(super) struct Roots {
    pub appdata: Option<PathBuf>,
    pub local: Option<PathBuf>,
    pub profile: Option<PathBuf>,
    pub programs: Option<PathBuf>,
}
impl Roots {
    pub fn here() -> Self {
        let folder = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        Self {
            appdata: folder("APPDATA"),
            local: folder("LOCALAPPDATA"),
            profile: folder("USERPROFILE"),
            programs: folder("ProgramFiles"),
        }
    }
    /// Every folder an installer owns, below its Windows base folder.
    fn owned(&self) -> Vec<(&Path, &'static str)> {
        [
            (&self.appdata, "npm/node_modules/@openai"),
            (&self.programs, "nodejs/node_modules/@openai"),
            (&self.local, "Programs/OpenAI/Codex"),
            (&self.profile, ".codex/packages/standalone"),
            (&self.local, "OpenAI/Codex/bin"),
        ]
        .into_iter()
        .filter_map(|(base, rest)| Some((base.as_deref()?, rest)))
        .collect()
    }
    fn npm(&self) -> Vec<PathBuf> {
        let mut found = vec![];
        for (base, rest) in self.owned() {
            if !rest.contains("node_modules") {
                continue;
            }
            for (package, target) in [
                ("codex-win32-x64", "x86_64-pc-windows-msvc"),
                ("codex-win32-arm64", "aarch64-pc-windows-msvc"),
            ] {
                let end = format!("{package}/vendor/{target}/bin/codex.exe");
                found.push(base.join(rest).join("codex/node_modules/@openai").join(&end));
                found.push(base.join(rest).join(&end));
            }
        }
        found.retain(|p| p.is_file());
        found
    }
    fn others(&self) -> Vec<PathBuf> {
        let mut found = vec![];
        if let Some(local) = &self.local {
            found.push(local.join("Programs/OpenAI/Codex/bin/codex.exe"));
            // The ChatGPT app keeps runnable copies here, in folders that change.
            let copies = std::fs::read_dir(local.join("OpenAI/Codex/bin"));
            for entry in copies.into_iter().flatten().flatten().take(32) {
                found.push(entry.path().join("codex.exe"));
            }
        }
        if let Some(profile) = &self.profile {
            let current = profile.join(".codex/packages/standalone/current");
            found.extend([current.join("bin/codex.exe"), current.join("codex.exe")]);
        }
        found.retain(|p| p.is_file());
        found
    }
    /// The real file, if it stays inside a folder that an installer owns.
    fn trusted(&self, path: &Path) -> Option<PathBuf> {
        let real = std::fs::canonicalize(path).ok()?;
        let local_disk = matches!(real.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
        let protected = real
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"));
        if (cfg!(windows) && !local_disk) || protected {
            return None;
        }
        // Only the Windows base folder may be redirected. A link below it must
        // still end in one of these folders.
        let inside = self.owned().into_iter().any(|(base, rest)| {
            std::fs::canonicalize(base).is_ok_and(|base| {
                real.starts_with(rest.split('/').fold(base, |p, part| p.join(part)))
            })
        });
        if !inside {
            return None;
        }
        match real.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
            Some(plain) => Some(PathBuf::from(plain)),
            None => Some(real),
        }
    }
    /// The newest copy on this PC. `run` starts a program with --version. When a
    /// newer one can be there and does not answer, no older one takes its place:
    /// that one gets other settings, more can go out, and nobody would notice.
    pub fn find(&self, run: impl Fn(&Path) -> Result<String, String>) -> Result<Runtime, String> {
        let (paths, update) = self.copies();
        let mut copies: Vec<_> = paths.into_iter().map(|p| (noted_version(&p), p)).collect();
        // The ones without a note can be anything, so they are asked first.
        copies.sort_by_key(|(noted, _)| (noted.is_some(), std::cmp::Reverse(noted.clone())));
        let mut best: Option<Runtime> = None;
        let mut silent = vec![];
        for (noted, path) in copies {
            let newer = |v: &Version| best.as_ref().is_none_or(|b| *v > b.version);
            if noted.as_ref().is_some_and(|v| !newer(v)) {
                continue;
            }
            match installed_version(&path, &run) {
                Ok(version) if newer(&version) => best = Some(Runtime { path, version, update }),
                Ok(_) => {}
                Err(why) => silent.push((noted, why)),
            }
        }
        let Some(best) = best else {
            let hung = silent.iter().any(|(_, why)| matches!(why, Silent::Hung(_)));
            return Err(if hung { NOT_ANSWERING.into() } else { missing() });
        };
        let clean = super::thread::CHAT.starts_clean(&best.version);
        let can_be_newer = |(noted, _): &&(Option<Version>, Silent)| match noted {
            Some(v) => *v > best.version,
            // A copy that does not run or does not answer is often a leftover. Next to
            // one that starts clean, it must not end the chat for good.
            None => !clean,
        };
        let mut newer = silent.iter().filter(can_be_newer).peekable();
        if newer.peek().is_some() {
            // Trying again helps when it is slow. When it is broken, installing it does.
            let hung = newer.any(|(_, why)| matches!(why, Silent::Hung(_)));
            return Err(if hung { NOT_ANSWERING.into() } else { missing() });
        }
        Ok(best)
    }
    /// Every copy, and what a person types to update it.
    fn copies(&self) -> (Vec<PathBuf>, &'static str) {
        let npm = self.npm();
        let update = if npm.is_empty() { INSTALLER } else { NPM };
        let all = npm.into_iter().chain(self.others());
        let mut paths: Vec<_> = all.filter_map(|p| self.trusted(&p)).collect();
        paths.sort();
        paths.dedup();
        (paths, update)
    }
    /// `ask` starts a program and returns the version it reports.
    #[cfg(test)]
    pub fn all(&self, ask: impl Fn(&Path) -> Option<Version>) -> Vec<Runtime> {
        let (paths, update) = self.copies();
        let known = |path: PathBuf| Some(Runtime { version: ask(&path)?, path, update });
        paths.into_iter().filter_map(known).collect()
    }
}
/// The version that the installer wrote next to a copy: npm in a file, OpenAI's
/// in the name of the folder. It only tells whether a silent copy can be newer.
fn noted_version(path: &Path) -> Option<Version> {
    const FOR: [&str; 4] =
        ["-win32-x64", "-win32-arm64", "-x86_64-pc-windows-msvc", "-aarch64-pc-windows-msvc"];
    let plain = |text: &str| {
        let text = FOR.iter().find_map(|pc| text.strip_suffix(pc)).unwrap_or(text);
        Version::parse(text).ok()
    };
    path.ancestors().skip(1).take(4).find_map(|folder| {
        let package = std::fs::read(folder.join("package.json")).ok();
        let package = package.and_then(|p| serde_json::from_slice::<serde_json::Value>(&p).ok());
        let noted = package.and_then(|p| plain(p["version"].as_str()?));
        noted.or_else(|| plain(folder.file_name()?.to_str()?))
    })
}
/// Why a copy did not say its version.
#[derive(Clone, Copy)]
enum Silent {
    /// Since then. It can be well a moment later.
    Hung(Instant),
    Failed,
}
/// What one copy said when it was asked for its version, or when it hung.
struct Known {
    path: PathBuf,
    size: u64,
    changed: SystemTime,
    said: Result<Version, Silent>,
}
static KNOWN: Mutex<Vec<Known>> = Mutex::new(vec![]);
/// Asks each copy once, and again only after it changed or gave no answer.
fn installed_version(
    path: &Path,
    run: impl Fn(&Path) -> Result<String, String>,
) -> Result<Version, Silent> {
    let file = std::fs::metadata(path).map_err(|_| Silent::Failed)?;
    let (size, changed) = (file.len(), file.modified().map_err(|_| Silent::Failed)?);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let same = |k: &&Known| k.path == path && k.size == size && k.changed == changed;
    match known().iter().find(same).map(|k| &k.said) {
        Some(Ok(version)) => return Ok(version.clone()),
        Some(Err(Silent::Hung(since))) if since.elapsed() < JUST_NOW => return Err(Silent::Hung(*since)),
        _ => {}
    }
    let said = match run(path) {
        Ok(output) => version(&output).ok_or(Silent::Failed),
        Err(e) if e == super::HUNG => Err(Silent::Hung(Instant::now())),
        Err(_) => Err(Silent::Failed),
    };
    let mut known = known();
    known.retain(|k| k.path != path);
    known.push(Known { path: path.into(), size, changed, said: said.clone() });
    said
}
/// `codex --version` prints "codex-cli 0.177.1".
pub(super) fn version(output: &str) -> Option<Version> {
    output
        .lines()
        .find_map(|line| Version::parse(line.trim().strip_prefix("codex-cli ")?.trim()).ok())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    const IN_NPM: &str = "Roaming/npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe";
    /// Stand-in programs are text files that hold their version.
    fn ask(path: &Path) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }
    fn put(path: PathBuf, version: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("codex-cli {version}\n")).unwrap();
    }
    fn roots(base: &Path) -> Roots {
        let at = |name: &str| {
            let p = base.join(name);
            std::fs::create_dir_all(&p).unwrap();
            Some(p)
        };
        Roots {
            appdata: at("Roaming"),
            local: at("Local"),
            profile: at("Me"),
            programs: at("Program Files"),
        }
    }
    fn link(from: &Path, to: &Path) {
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        let windows = |p: &Path| p.to_str().unwrap().replace('/', "\\");
        let done = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J", &windows(from), &windows(to)])
            .output()
            .unwrap();
        assert!(done.status.success());
    }
    #[test]
    fn the_newest_installed_copy_is_started() {
        let d = tempfile::tempdir().unwrap();
        let r = roots(d.path());
        assert_eq!(r.find(ask).unwrap_err(), missing());
        put(d.path().join("Local/OpenAI/Codex/bin/a1/codex.exe"), "0.166.0-alpha.6");
        assert!(r.find(ask).unwrap().update.contains("install.ps1"));
        put(d.path().join(IN_NPM), "0.164.0");
        std::fs::create_dir_all(d.path().join("Local/OpenAI/Codex/bin/emptied")).unwrap();
        let found = r.find(ask).unwrap();
        assert_eq!(found.version.to_string(), "0.166.0-alpha.6");
        assert!(found.update.starts_with("npm install"));
        // An update is found without restarting Studio. Numbers, not letters, decide.
        put(d.path().join(IN_NPM), "0.1000.0");
        assert_eq!(r.find(ask).unwrap().version.minor, 1000);
    }
    #[test]
    fn official_links_work_and_protected_or_foreign_places_do_not() {
        let d = tempfile::tempdir().unwrap();
        let r = roots(d.path());
        // OpenAI's installer reaches its release through two links.
        let store = d.path().join("Me/.codex/packages/standalone");
        let release = store.join("releases/0.180.0-x86_64-pc-windows-msvc");
        put(release.join("bin/codex.exe"), "0.180.0");
        link(&store.join("current"), &release);
        link(
            &d.path().join("Local/Programs/OpenAI/Codex/bin"),
            &store.join("current/bin"),
        );
        let found = r.find(ask).unwrap();
        assert_eq!(found.version.to_string(), "0.180.0");
        assert!(!found.path.to_str().unwrap().starts_with(r"\\?\"));
        for (name, outside) in [
            ("store", "Program Files/WindowsApps/OpenAI.Codex/app"),
            ("other", "Downloads/codex"),
        ] {
            put(d.path().join(outside).join("codex.exe"), "9.0.0");
            link(
                &d.path().join("Local/OpenAI/Codex/bin").join(name),
                &d.path().join(outside),
            );
        }
        assert_eq!(r.find(ask).unwrap().version.to_string(), "0.180.0");
    }
    /// What npm writes next to its copy.
    fn note(base: &Path, version: &str) {
        let package = base.join(IN_NPM).ancestors().nth(4).unwrap().join("package.json");
        std::fs::write(package, format!(r#"{{"name":"@openai/codex","version":"{version}-win32-x64"}}"#)).unwrap();
    }
    const SLOW: &str = "The ChatGPT helper is slow to start. Try again in a moment.";
    /// Answers for stand-ins: those whose text is "hangs" or "fails" do that.
    fn run(asked: &std::cell::RefCell<Vec<String>>) -> impl Fn(&Path) -> Result<String, String> + '_ {
        |path| {
            let text = std::fs::read_to_string(path).unwrap();
            asked.borrow_mut().push(text.trim().to_owned());
            match text.trim() {
                "hangs" => Err(super::super::HUNG.into()),
                "fails" => Err("Local runtime rejected the request.".into()),
                _ => Ok(text),
            }
        }
    }
    #[test]
    fn a_new_copy_that_is_slow_is_never_replaced_by_an_older_one() {
        let d = tempfile::tempdir().unwrap();
        let r = roots(d.path());
        let new = d.path().join(IN_NPM);
        let asked = Default::default();
        put(new.clone(), "0.180.0");
        std::fs::write(&new, "hangs").unwrap();
        note(d.path(), "0.180.0");
        // The two versions of this PC. The app's copy has no note about its version.
        put(d.path().join("Local/OpenAI/Codex/bin/a1/codex.exe"), "0.166.0-alpha.6");
        assert_eq!(r.find(run(&asked)).unwrap_err(), SLOW);
        // The next message does not wait ten seconds again, and gets no older one either.
        assert_eq!(r.find(run(&asked)).unwrap_err(), SLOW);
        assert_eq!(asked.borrow().iter().filter(|t| *t == "hangs").count(), 1);
        // A moment later it is asked again.
        std::thread::sleep(Duration::from_secs(4));
        let well = |path: &Path| match std::fs::read_to_string(path).unwrap().trim() {
            "hangs" => Ok("codex-cli 0.180.0".into()),
            text => Ok(text.to_owned()),
        };
        assert_eq!(r.find(well).unwrap().version, Version::new(0, 180, 0));
        // It answered once, so a slow moment changes nothing.
        assert_eq!(r.find(run(&asked)).unwrap().version, Version::new(0, 180, 0));
    }
    #[test]
    fn an_older_copy_is_used_only_when_no_newer_one_can_be_there() {
        const APP: &str = "Local/OpenAI/Codex/bin/a1/codex.exe";
        let broken = missing();
        let broken = broken.as_str();
        // The npm copy, its note, the app's copy, and what comes out.
        for (npm, noted, app, want) in [
            // Known to be newer, and it does not even run.
            ("fails", Some("0.180.0"), "codex-cli 0.166.0-alpha.6", Err(broken)),
            ("codex-cli latest", Some("0.180.0"), "codex-cli 0.166.0-alpha.6", Err(broken)),
            // Known to be newer, and only slow.
            ("hangs", Some("0.180.0"), "codex-cli 0.166.0-alpha.6", Err(SLOW)),
            // Nobody can tell which one is newer.
            ("codex-cli 0.166.0", Some("0.166.0"), "hangs", Err(SLOW)),
            ("codex-cli 0.166.0", Some("0.166.0"), "fails", Err(broken)),
            // A leftover next to one that starts clean must not end the chat for good.
            ("codex-cli 0.180.0", Some("0.180.0"), "fails", Ok("0.180.0")),
            ("codex-cli 0.180.0", Some("0.180.0"), "hangs", Ok("0.180.0")),
            // Known to be older, so it is not even asked.
            ("hangs", Some("0.164.0"), "codex-cli 0.166.0-alpha.6", Ok("0.166.0-alpha.6")),
            ("fails", Some("0.164.0"), "codex-cli 0.166.0-alpha.6", Ok("0.166.0-alpha.6")),
            // The newest one on the PC.
            ("codex-cli 0.166.0", Some("0.166.0"), "codex-cli 0.164.0", Ok("0.166.0")),
            ("codex-cli 0.166.0", None, "codex-cli 0.164.0", Ok("0.166.0")),
            // Nothing else is there.
            ("hangs", Some("0.180.0"), "hangs", Err(SLOW)),
        ] {
            let d = tempfile::tempdir().unwrap();
            let r = roots(d.path());
            for (place, text) in [(IN_NPM, npm), (APP, app)] {
                put(d.path().join(place), "");
                std::fs::write(d.path().join(place), text).unwrap();
            }
            if let Some(version) = noted {
                note(d.path(), version);
            }
            let asked = Default::default();
            let found = r.find(run(&asked)).map(|r| r.version.to_string());
            assert_eq!(found.as_deref().map_err(String::as_str), want, "{npm} {noted:?}, {app}");
            if noted == Some("0.164.0") {
                assert_eq!(asked.borrow().len(), 1);
            }
        }
        // OpenAI's installer has the version in the name of the folder. Without it,
        // this broken one would be passed over next to one that starts clean.
        let d = tempfile::tempdir().unwrap();
        let r = roots(d.path());
        let store = d.path().join("Me/.codex/packages/standalone");
        let release = store.join("releases/0.181.0-x86_64-pc-windows-msvc");
        put(release.join("bin/codex.exe"), "");
        std::fs::write(release.join("bin/codex.exe"), "fails").unwrap();
        link(&store.join("current"), &release);
        put(d.path().join(APP), "0.180.0");
        assert_eq!(r.find(run(&Default::default())).unwrap_err(), missing());
        // Nothing runs at all: then installing it again helps.
        std::fs::remove_file(d.path().join(APP)).unwrap();
        assert_eq!(r.find(run(&Default::default())).unwrap_err(), missing());
    }
    #[test]
    fn version_text() {
        assert_eq!(
            version("WARNING: x\ncodex-cli 0.177.1\r\n").unwrap(),
            Version::new(0, 177, 1)
        );
        for bad in ["", "codex-cli", "codex-cli latest", "other 1.2.3"] {
            assert!(version(bad).is_none());
        }
    }
}
