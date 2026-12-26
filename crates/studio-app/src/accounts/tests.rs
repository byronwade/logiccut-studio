//! Every program here is invented. The real ones on this PC are never looked for.
use super::*;
use std::cell::RefCell;

fn places(base: &Path) -> Places {
    let at = |name: &str| {
        let p = base.join(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    };
    Places { path: vec![at("Tools")], roaming: Some(at("Roaming")), local: Some(at("Local")), profile: Some(at("Me")) }
}
fn put(path: PathBuf, text: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}
fn named(id: &str) -> &'static Program {
    PROGRAMS.iter().find(|p| p.id == id).unwrap()
}
fn end(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}
fn never(_: &Path, _: &[&str]) -> Result<(bool, String), String> {
    panic!("nothing may be started for this")
}
fn found(places: &Places) -> Vec<String> {
    let v = request(places, "look", &Value::Null, &never, &|| panic!("nothing may be asked for this")).unwrap();
    v["programs"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn looking_finds_programs_and_starts_nothing() {
    let d = tempfile::tempdir().unwrap();
    let mut here = places(d.path());
    assert!(found(&here).is_empty());
    put(d.path().join("Tools").join(end("codex")), "");
    put(d.path().join("Local/Programs/Ollama").join(end("ollama")), "");
    put(d.path().join("Me/.opencode/bin").join(end("opencode")), "");
    assert_eq!(found(&here), ["codex", "opencode", "ollama"]);
    // A relative folder in PATH is whatever folder Studio happens to be in.
    here.path = vec![PathBuf::from("."), PathBuf::new()];
    assert_eq!(found(&here), ["opencode", "ollama"]);
}
#[test]
fn every_copy_of_codex_that_the_chat_can_use_is_found() {
    for place in ["Local/OpenAI/Codex/bin/a1", "Me/.codex/packages/standalone/current", "Me/.codex/packages/standalone/current/bin"] {
        let d = tempfile::tempdir().unwrap();
        let here = places(d.path());
        put(d.path().join(place).join(end("other")), "");
        assert!(found(&here).is_empty());
        put(d.path().join(place).join(end("codex")), "");
        assert_eq!(found(&here), ["codex"], "{place}");
    }
}
#[test]
fn a_program_of_another_maker_with_the_same_name_is_not_listed() {
    let d = tempfile::tempdir().unwrap();
    let here = places(d.path());
    // Another company also has a "copilot", and the Claude desktop app is a "claude".
    put(d.path().join("Tools").join(end("copilot")), "");
    put(d.path().join("Tools").join(end("claude")), "");
    assert!(found(&here).is_empty());
    put(d.path().join("Local/Microsoft/WinGet/Links/unused"), "");
    let mut here = here;
    here.path.push(d.path().join("Packages/GitHub.Copilot_1"));
    here.path.push(d.path().join("Packages/Anthropic.ClaudeCode_1"));
    put(d.path().join("Packages/GitHub.Copilot_1").join(end("copilot")), "");
    put(d.path().join("Packages/Anthropic.ClaudeCode_1").join(end("claude")), "");
    assert_eq!(found(&here), ["claude", "copilot"]);
}
#[cfg(windows)]
#[test]
fn the_start_file_of_npm_says_whose_program_it_is() {
    let d = tempfile::tempdir().unwrap();
    let here = places(d.path());
    let npm = d.path().join("Roaming/npm");
    put(npm.join("copilot.cmd"), "@\"%dp0%\\node_modules\\other\\copilot\" %*");
    put(npm.join("claude.cmd"), "@\"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\cli.js\" %*");
    put(npm.join("gemini.cmd"), "@echo off");
    // Without an ending it is for another system.
    put(npm.join("grok"), "#!/bin/sh");
    assert_eq!(found(&here), ["claude", "gemini"]);
    put(npm.join("copilot.cmd"), "@\"%dp0%\\node_modules\\@github\\copilot\\loader.js\" %*");
    assert_eq!(found(&here), ["claude", "gemini", "copilot"]);
}
#[test]
fn protected_and_network_folders_are_left_out() {
    let d = tempfile::tempdir().unwrap();
    let mut here = places(d.path());
    let store = d.path().join("Local/Microsoft/WindowsApps");
    put(store.join(end("codex")), "");
    here.path = vec![store];
    assert!(found(&here).is_empty());
    if cfg!(windows) {
        assert!(!usable(Path::new(r"\\server\tools")));
        assert!(usable(Path::new(r"C:\tools")));
    }
}

/// Answers like Claude Code and remembers what it was asked.
struct Stand<'a> {
    version: &'a str,
    answer: Result<(bool, String), String>,
    asked: RefCell<Vec<String>>,
}
impl Stand<'_> {
    fn check(&self, path: &Path) -> Option<bool> {
        signed_in(path, &|_, args| {
            self.asked.borrow_mut().push(args.join(" "));
            if args == ["--version"] {
                Ok((true, format!("{} (Claude Code)\r\n", self.version)))
            } else {
                self.answer.clone()
            }
        })
    }
}
fn stand(version: &str, good: bool, answer: impl ToString) -> Stand<'_> {
    Stand { version, answer: Ok((good, answer.to_string())), asked: RefCell::default() }
}
#[test]
fn the_sign_in_is_asked_only_where_the_question_is_known() {
    let d = tempfile::tempdir().unwrap();
    let file = |name: &str| put(d.path().join(name), "x");
    let yes = json!({"loggedIn":true,"authMethod":"claude.ai","email":"private@example.com"});
    let new = stand("2.1.300", true, &yes);
    let path = file("new");
    assert_eq!(new.check(&path), Some(true));
    assert_eq!(*new.asked.borrow(), ["--version", "auth status"]);
    // The version is remembered. The sign-in is asked again, because it changes.
    assert_eq!(new.check(&path), Some(true));
    assert_eq!(*new.asked.borrow(), ["--version", "auth status", "auth status"]);
    // An update is noticed.
    std::fs::write(&path, "longer").unwrap();
    new.check(&path);
    assert_eq!(new.asked.borrow().iter().filter(|a| *a == "--version").count(), 2);

    let old = stand("2.1.267", true, &yes);
    assert_eq!(old.check(&file("old")), None);
    assert_eq!(*old.asked.borrow(), ["--version"], "an old one could send the words as a message");

    for (n, (good, answer, want)) in [
        (false, json!({"loggedIn":false,"authMethod":"none"}).to_string(), Some(false)),
        (true, json!({"authMethod":"api_key"}).to_string(), Some(true)),
        (true, json!({"authMethod":"none"}).to_string(), Some(false)),
        (true, "Welcome!".into(), None),
        (true, json!({"loggedIn":true}).to_string(), None),
    ].into_iter().enumerate() {
        assert_eq!(stand("3.0.0", good, answer).check(&file(&format!("n{n}"))), want, "{n}");
    }
    let strange = Stand { version: "?", answer: Err("x".into()), asked: RefCell::default() };
    assert_eq!(strange.check(&file("strange")), None);
}
#[test]
fn nothing_private_reaches_the_page() {
    let d = tempfile::tempdir().unwrap();
    let mut here = places(d.path());
    here.path = vec![d.path().join("claude-code")];
    put(d.path().join("claude-code").join(end("claude")), "y");
    let run = |_: &Path, args: &[&str]| {
        let yes = json!({"authMethod":"claude.ai","email":"private@example.com","orgName":"Private"});
        Ok((true, if args == ["--version"] { "2.1.400".into() } else { yes.to_string() }))
    };
    let v = request(&here, "check", &json!({"id":"claude"}), &run, &|| None).unwrap();
    assert_eq!(v, json!({"id":"claude","signed_in":true}));
    let look = request(&here, "look", &Value::Null, &never, &|| None).unwrap();
    assert_eq!(look, json!({"programs":[{"id":"claude","name":"Claude Code","chat":true}]}));
}
#[test]
fn ollama_is_asked_only_for_its_models() {
    let d = tempfile::tempdir().unwrap();
    let here = places(d.path());
    let ask = |n: Option<usize>| request(&here, "check", &json!({"id":"ollama"}), &never, &|| n).unwrap();
    assert_eq!(ask(Some(3)), json!({"id":"ollama","running":true,"models":3}));
    assert_eq!(ask(None), json!({"id":"ollama","running":false,"models":0}));
    for id in ["codex", "", "../claude"] {
        assert!(request(&here, "check", &json!({"id":id}), &never, &|| panic!()).is_err());
    }
}
#[test]
fn keys_from_the_surroundings_stay_out() {
    for name in ["ANTHROPIC_API_KEY", "anthropic_auth_token", "CLAUDE_CODE_OAUTH_TOKEN", "OPENAI_BASE_URL", "LOGICCUT_AUTH_HOME"] {
        assert!(private(name), "{name}");
    }
    for name in ["PATH", "SystemRoot", "USERPROFILE", "APPDATA", "HTTPS_PROXY"] {
        assert!(!private(name), "{name}");
    }
}
/// A real child process, with a start file like the one npm writes.
#[cfg(windows)]
#[test]
fn a_start_file_is_run_without_a_window_and_read_with_its_exit_code() {
    let d = tempfile::tempdir().unwrap();
    let mut here = places(d.path());
    here.path = vec![];
    let file = d.path().join("Roaming/npm/claude.cmd");
    let answer = |out: &str, code: u8| {
        format!("@echo off\r\nrem claude-code\r\nif \"%1\"==\"--version\" (echo 2.1.400 ^(Claude Code^)& exit /b 0)\r\nif not \"%1 %2\"==\"auth status\" exit /b 9\r\necho {out}\r\nexit /b {code}\r\n")
    };
    put(file.clone(), &answer(r#"{"authMethod":"claude.ai"}"#, 0));
    let ask = || request(&here, "check", &json!({"id":"claude"}), &run, &|| None).unwrap()["signed_in"].clone();
    assert_eq!(ask(), json!(true));
    put(file, &answer(r#"{"authMethod":"none","padding":"1"}"#, 1));
    assert_eq!(ask(), json!(false));
}
#[test]
fn every_program_has_a_name_of_its_own() {
    let ids: std::collections::BTreeSet<_> = PROGRAMS.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), PROGRAMS.len());
    assert!(named("claude").marks.iter().all(|m| *m == m.to_lowercase()));
}

#[test]
fn the_chat_gets_the_program_itself_in_a_version_that_can_be_closed() {
    let d = tempfile::tempdir().unwrap();
    let mut here = places(d.path());
    assert_eq!(claude_in(&here, &never), Err(Lacks::Program));
    let mut add = |folder: &str| {
        let file = put(d.path().join(folder).join("claude-code").join(end("claude")), folder);
        here.path.push(file.parent().unwrap().into());
        real(&file).unwrap()
    };
    let (old, new) = (add("Tools"), add("Packages"));
    // An old copy beside a new one.
    let says = |version: &'static str| {
        let old = old.clone();
        move |path: &Path, args: &[&str]| {
            assert_eq!(args, ["--version"], "{}", path.display());
            Ok((true, format!("{} (Claude Code)", if path == old { "2.1.10" } else { version })))
        }
    };
    assert_eq!(claude_in(&here, &says("2.1.268")), Ok(new.clone()));
    std::fs::write(&new, "another one").unwrap();
    assert_eq!(claude_in(&here, &says("2.1.267")), Err(Lacks::Update));
    // No version was read, so nobody knows that an update would help.
    std::fs::write(&new, "and another one").unwrap();
    assert_eq!(claude_in(&here, &|_, _| Err("it does not start".into())), Err(Lacks::Answer));
    std::fs::write(&old, "and one more").unwrap();
    let wordless = |_: &Path, _: &[&str]| Ok((true, "hello".to_string()));
    assert_eq!(claude_in(&here, &wordless), Err(Lacks::Answer));
    // One of the two says nothing. An update of the other is not what helps.
    for silent in [&old, &new] {
        for (file, words) in [(&old, "still old"), (&new, "still new")] {
            std::fs::write(file, format!("{words} {}", silent.display())).unwrap();
        }
        let half = |path: &Path, _: &[&str]| Ok((true, if path == *silent { "hello" } else { "2.1.10 (Claude Code)" }.to_string()));
        assert_eq!(claude_in(&here, &half), Err(Lacks::Answer), "{}", silent.display());
    }
    // A folder is often in the path twice. A program that hangs is asked once.
    std::fs::write(&old, "the last one").unwrap();
    here.path = [here.path.clone(), here.path].concat();
    let asked = RefCell::new(0);
    let hangs = |_: &Path, _: &[&str]| {
        *asked.borrow_mut() += 1;
        Err("it took too long".to_string())
    };
    assert_eq!((claude_in(&here, &hangs), asked.into_inner()), (Err(Lacks::Answer), 2));
}
#[cfg(windows)]
#[test]
fn a_message_never_goes_through_a_start_file() {
    let run = |path: &Path, _: &[&str]| {
        assert!(path.extension().is_some_and(|e| e == "exe"), "{}", path.display());
        Ok((true, "2.1.358 (Claude Code)".to_string()))
    };
    // How npm and pnpm name the program in their start files.
    for (start, file) in [
        (r"%dp0%\node_modules", "node_modules"),
        (r"%~dp0\global\5\node_modules", "global/5/node_modules"),
        (r"%~dp0/../store/node_modules", "../store/node_modules"),
    ] {
        let d = tempfile::tempdir().unwrap();
        let here = places(d.path());
        let npm = d.path().join("Roaming/npm");
        let line = |rest: &str| format!("@\"{start}\\@anthropic-ai\\claude-code\\{rest}\"   %*");
        let chat = || request(&here, "look", &Value::Null, &never, &|| None).unwrap()["programs"][0]["chat"].clone();
        // The older package has a script, which only cmd.exe can start.
        put(npm.join("claude.cmd"), &line("cli.js"));
        assert_eq!((claude_in(&here, &never), chat()), (Err(Lacks::Update), json!(true)), "{start}");
        put(npm.join("claude.cmd"), &line(r"bin\claude.exe"));
        assert_eq!((claude_in(&here, &never), chat()), (Err(Lacks::Answer), json!(false)), "{start}");
        let whole = put(npm.join(file).join("@anthropic-ai/claude-code/bin/claude.exe"), "");
        assert_eq!((claude_in(&here, &run), chat()), (Ok(real(&whole).unwrap()), json!(true)), "{start}");
    }
    // On another drive the whole path stands there. Without its first "\\" Windows would
    // look below the current folder, so this one is on the same drive as that.
    let d = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let whole = put(other.path().join("node_modules/@anthropic-ai/claude-code/bin/claude.exe"), "");
    let text = whole.to_str().unwrap().replace('/', "\\");
    put(d.path().join("Roaming/npm/claude.cmd"), &format!("@\"{text}\"   %*"));
    assert_eq!(claude_in(&places(d.path()), &run), Ok(real(&whole).unwrap()));
}
