use crate::{
    ai_chat::{bounded_process, run_bounded},
    StudioResult,
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
/// The editing engine is a separate program with its own Python. Only this
/// variable says where it is. Studio never searches for it.
pub const FOLDER_VARIABLE: &str = "LOGICCUT_PROCESSING_FOLDER";
const NOT_SET_UP: &str = "Editing presets are not set up on this PC. They need a separate engine that is not part of this download. If you have it, set LOGICCUT_PROCESSING_FOLDER to its folder, then open Studio again.";
const NOT_READY: &str = "Studio found the editing engine, but its Python did not start. Check the folder in LOGICCUT_PROCESSING_FOLDER, then open Studio again.";
const EXPORT_FAILED: &str = "Studio could not export this file. Exports need Python and FFmpeg on this PC. They are not part of this download.";
const EXPORT_UNKNOWN: &str =
    "Studio could not export this file. Choose another file, then try again.";
const TOO_LONG: &str =
    "This took longer than 10 minutes, the limit in this version. Try again with a shorter file.";
/// The worker stops itself after 10 minutes and says so. This is for one that can't.
const LIMIT: Duration = Duration::from_secs(640);
pub fn folder() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(FOLDER_VARIABLE)?);
    let local = path.is_absolute() && !path.to_string_lossy().starts_with(r"\\");
    (local && path.join("lc.py").is_file() && path.join("logiccut/__init__.py").is_file())
        .then_some(path)
}
pub fn python() -> PathBuf {
    folder()
        .into_iter()
        .flat_map(|root| {
            [".runtime/Scripts/python.exe", ".venv/Scripts/python.exe"].map(|p| root.join(p))
        })
        .find(|p| p.is_file())
        .unwrap_or_else(|| "python".into())
}
pub fn inspect() -> Value {
    let root = folder();
    // Installation health is unrelated to Git. Probe imports without bytecode,
    // subprocess writes, or loading model weights into the Studio process.
    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ready = root.as_ref().is_some_and(|root| *READY.get_or_init(|| {
        if !python().is_file() { return false; }
        let mut command = Command::new(python());
        command.args(["-B", "-c", "import importlib.util,sys;sys.path.insert(0,sys.argv[1]);assert all(importlib.util.find_spec(m) for m in ['logiccut','numpy','scipy']);print('ready')"])
            .arg(root)
            .env("PYTHONDONTWRITEBYTECODE", "1");
        bounded_process(command, String::new(), Duration::from_secs(8)).is_ok_and(|s| s.trim() == "ready")
    }));
    let has = |file: &str| root.as_ref().is_some_and(|root| root.join(file).is_file());
    json!({"path":root,"available":ready,"message":if root.is_some() {NOT_READY} else {NOT_SET_UP},"repo_health":if ready {"ready"} else {"unavailable"},"module_ready":ready,"python":python(),
        "environments":[{"name":"Runtime","available":has(".runtime/Scripts/python.exe")},{"name":"Python","available":has(".venv/Scripts/python.exe")}],
        "presets":[{"id":"crispvoice","name":"CrispVoice · −16.0 LUFS"},{"id":"speaker-switch","name":"Multi-cam · active speaker"},{"id":"silence-trim","name":"Silence / approved filler trim"}],"outputs":"target/logiccut-jobs","writes_to_repo":false})
}
pub fn run(root: &Path, id: &str, preset: &str, config: Value) -> StudioResult<Value> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err("Invalid job identifier".into());
    }
    crate::security::validate_paths(&config, root)?;
    if !["crispvoice", "speaker-switch", "silence-trim", "export"].contains(&preset) {
        return Err("Unknown LogicCut preset".into());
    }
    // An export only needs Python and FFmpeg. The other presets need the engine.
    if preset != "export" && folder().is_none() {
        return Err(NOT_SET_UP.into());
    }
    let output = crate::artifact_dir(root).join("logiccut-jobs").join(id);
    std::fs::create_dir_all(&output).map_err(|e| e.to_string())?;
    let mut command = Command::new(python());
    command
        .arg(root.join("scripts/logiccut_worker.py"))
        .arg(preset)
        .arg(&output)
        .env("LOGICCUT_ARTIFACT_DIR", crate::artifact_dir(root))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("OMP_NUM_THREADS", "1");
    let ended = run_bounded(command, config.to_string(), LIMIT).map_err(|error| match preset {
        "export" => EXPORT_FAILED.into(),
        _ => error,
    })?;
    if ended.timed_out {
        return Err(TOO_LONG.into());
    }
    outcome(preset, &ended.stdout)
}
/// The worker answers in JSON whether it worked or not. `words` are meant for the
/// person. Without an answer, or without the program that it calls, a tool is missing.
fn outcome(preset: &str, text: &str) -> StudioResult<Value> {
    let answer = serde_json::from_str::<Value>(text.trim()).ok();
    let Some(v) = answer.filter(Value::is_object) else {
        return Err(match preset {
            "export" => EXPORT_FAILED.into(),
            _ => NOT_READY.into(),
        });
    };
    if let Some(words) = v["words"].as_str() {
        return Err(words.into());
    }
    match v["error"].as_str() {
        None => Ok(v),
        Some(e) if preset != "export" => Err(e.into()),
        Some(e) if e.starts_with("FileNotFoundError") => Err(EXPORT_FAILED.into()),
        Some(_) => Err(EXPORT_UNKNOWN.into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_inspection_is_read_only_and_has_requested_presets() {
        let v = inspect();
        assert_eq!(v["writes_to_repo"], false);
        assert_eq!(v["presets"].as_array().unwrap().len(), 3);
    }
    /// One test, because the variable belongs to the whole process.
    #[test]
    fn the_editing_engine_is_found_only_through_its_variable() {
        let studio = tempfile::tempdir().unwrap();
        let job = uuid::Uuid::new_v4().to_string();
        std::env::remove_var(FOLDER_VARIABLE);
        assert_eq!(folder(), None);
        let v = inspect();
        assert_eq!(v["available"], false);
        assert!(v["path"].is_null());
        for word in ["not set up", "separate engine", FOLDER_VARIABLE] {
            assert!(v["message"].as_str().unwrap().contains(word), "{v}");
        }
        for preset in ["crispvoice", "speaker-switch", "silence-trim"] {
            assert_eq!(
                run(studio.path(), &job, preset, json!({})).unwrap_err(),
                NOT_SET_UP
            );
        }
        assert!(!studio.path().join("target").exists());

        let engine = tempfile::tempdir().unwrap();
        std::fs::create_dir(engine.path().join("logiccut")).unwrap();
        std::fs::write(engine.path().join("lc.py"), "").unwrap();
        std::env::set_var(FOLDER_VARIABLE, engine.path());
        assert_eq!(folder(), None, "an unfinished copy is not an engine");
        std::fs::write(engine.path().join("logiccut/__init__.py"), "").unwrap();
        assert_eq!(folder().as_deref(), Some(engine.path()));
        for elsewhere in ["logiccut", r"\\server\share\logiccut"] {
            std::env::set_var(FOLDER_VARIABLE, elsewhere);
            assert_eq!(folder(), None);
        }
        std::env::remove_var(FOLDER_VARIABLE);
    }
    #[test]
    fn an_export_without_its_tools_says_what_is_missing() {
        // This folder holds no worker, so the export cannot run on any PC.
        let studio = tempfile::tempdir().unwrap();
        let job = uuid::Uuid::new_v4().to_string();
        let text = run(studio.path(), &job, "export", json!({})).unwrap_err();
        assert!(
            text.contains("Python and FFmpeg") && !text.contains("sign-in"),
            "{text}"
        );
    }
    #[test]
    fn a_failed_export_gives_its_own_reason() {
        let fails = |preset: &str, text: &str| outcome(preset, text).unwrap_err();
        let missing = r#"{"error":"FileNotFoundError: [WinError 2]"}"#;
        for text in ["", "Python was not found", missing] {
            assert_eq!(fails("export", text), EXPORT_FAILED);
        }
        let other = fails("export", r#"{"error":"PermissionError: [WinError 5]"}"#);
        assert!(
            !other.contains("FFmpeg") && !other.contains("Error"),
            "{other}"
        );
        let full = r#"{"words":"Free some space.","error":"Plain: Free some space."}"#;
        assert_eq!(fails("export", full), "Free some space.");
        assert_eq!(fails("crispvoice", full), "Free some space.");
        assert_eq!(
            outcome("export", r#"{"output":"a.mp4"}"#).unwrap()["output"],
            "a.mp4"
        );
    }
    #[test]
    fn unknown_preset_does_not_create_job() {
        let d = tempfile::tempdir().unwrap();
        assert!(run(d.path(), "test", "wrong", json!({})).is_err());
        assert!(!d.path().join("target").exists())
    }
}
