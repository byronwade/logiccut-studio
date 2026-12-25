use crate::{ai_chat::bounded_process, StudioResult};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, RwLock},
    time::Duration,
};
/// Studio runs Python from this folder, so only the person chooses it, in the
/// Windows file picker. No setting, assistant or page request can change it.
static FOLDER: RwLock<Option<PathBuf>> = RwLock::new(None);
pub const FOLDER_VARIABLE: &str = "LOGICCUT_PROCESSING_FOLDER";
const CHOOSE: &str = "Choose the LogicCut processing folder first. Open Settings, then Processing.";

pub fn folder() -> Option<PathBuf> {
    FOLDER.read().unwrap_or_else(|e| e.into_inner()).clone()
}
pub(crate) fn use_folder(path: Option<PathBuf>) {
    *FOLDER.write().unwrap_or_else(|e| e.into_inner()) = path;
}
/// Accept a normal folder on this computer that holds the processing tools.
pub fn check_folder(path: &Path) -> StudioResult<PathBuf> {
    const MISSING: &str = "This is not a LogicCut processing folder. Choose the lc.py file inside it.";
    let text = path.to_string_lossy();
    let plain = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
    let local = !plain.to_string_lossy().starts_with(r"\\")
        && plain.is_absolute()
        && !plain.components().any(|c| matches!(c, std::path::Component::ParentDir));
    if !local {
        return Err("Choose a folder on this computer.".into());
    }
    if !plain.join("lc.py").is_file() || !plain.join("logiccut/__init__.py").is_file() {
        return Err(MISSING.into());
    }
    Ok(plain)
}
pub fn python() -> PathBuf {
    folder()
        .into_iter()
        .flat_map(|root| [".runtime/Scripts/python.exe", ".venv/Scripts/python.exe"].map(|p| root.join(p)))
        .find(|p| p.is_file())
        .unwrap_or_else(|| crate::programs::find("python"))
}
pub fn inspect() -> Value {
    let root = folder();
    // Installation health is unrelated to Git. Probe imports without bytecode,
    // subprocess writes, or loading model weights into the Studio process.
    static READY: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);
    let ready = root.as_ref().is_some_and(|root| {
        let mut known = READY.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((path, ready)) = known.as_ref() {
            if path == root {
                return *ready;
            }
        }
        let ready = root.join("lc.py").is_file() && python().is_file() && {
            let mut command = Command::new(python());
            command.args(["-B", "-c", "import importlib.util,sys;sys.path.insert(0,sys.argv[1]);assert all(importlib.util.find_spec(m) for m in ['logiccut','numpy','scipy']);print('ready')"])
                .arg(root)
                .env("PYTHONDONTWRITEBYTECODE", "1");
            bounded_process(command, String::new(), Duration::from_secs(8)).is_ok_and(|s| s.trim() == "ready")
        };
        *known = Some((root.clone(), ready));
        ready
    });
    let has = |file: &str| root.as_ref().is_some_and(|root| root.join(file).is_file());
    json!({"path":root,"chosen":root.is_some(),"available":ready,"repo_health":if ready {"ready"} else {"unavailable"},"module_ready":ready,
        "environments":[{"name":"Runtime","available":has(".runtime/Scripts/python.exe")},{"name":"Python","available":has(".venv/Scripts/python.exe")}],
        "presets":[{"id":"crispvoice","name":"CrispVoice · −16.0 LUFS"},{"id":"speaker-switch","name":"Multi-cam · active speaker"},{"id":"silence-trim","name":"Silence / approved filler trim"}],"outputs":"Studio library / logiccut-jobs","writes_to_repo":false})
}
pub fn run(root: &Path, id: &str, preset: &str, config: Value) -> StudioResult<Value> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err("Invalid job identifier".into());
    }
    crate::security::validate_paths(&config, root)?;
    if !["crispvoice", "speaker-switch", "silence-trim", "export"].contains(&preset) {
        return Err("Unknown LogicCut preset".into());
    }
    let tools = folder();
    if preset != "export" && tools.is_none() {
        return Err(CHOOSE.into());
    }
    let output = crate::artifact_dir(root).join("logiccut-jobs").join(id);
    std::fs::create_dir_all(&output).map_err(|e| e.to_string())?;
    // Exports are self-contained. The optional external LogicCut engine
    // owns its scientific Python environment for its advanced presets.
    let embedded = root.join("bin/python/python.exe");
    let mut command = Command::new(if preset == "export" && embedded.is_file() {
        embedded
    } else {
        python()
    });
    command.env_remove(FOLDER_VARIABLE);
    if let Some(tools) = tools {
        command.env(FOLDER_VARIABLE, tools);
    }
    command
        .env("LOGICCUT_ARTIFACT_DIR", crate::artifact_dir(root))
        .arg("-B")
        .arg(root.join("scripts/logiccut_worker.py"))
        .arg(preset)
        .arg(&output)
        .arg("--json-result")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("OMP_NUM_THREADS", "1");
    let text = bounded_process(command, config.to_string(), Duration::from_secs(600))?;
    let v: Value = serde_json::from_str(text.trim())
        .map_err(|_| "LogicCut returned invalid result".to_string())?;
    if let Some(e) = v.get("error") {
        return Err(e.as_str().unwrap_or("LogicCut failed").to_string());
    }
    Ok(v)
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
    #[test]
    fn only_a_local_folder_with_the_tools_is_accepted() {
        let d = tempfile::tempdir().unwrap();
        assert!(check_folder(d.path()).is_err());
        std::fs::create_dir(d.path().join("logiccut")).unwrap();
        std::fs::write(d.path().join("lc.py"), "").unwrap();
        assert!(check_folder(d.path()).is_err());
        std::fs::write(d.path().join("logiccut/__init__.py"), "").unwrap();
        assert_eq!(check_folder(d.path()).unwrap(), d.path());
        assert_eq!(check_folder(&PathBuf::from(format!(r"\\?\{}", d.path().display()))).unwrap(), d.path());
        assert!(check_folder(Path::new("logiccut")).is_err());
        assert!(check_folder(Path::new(r"\\server\share\logiccut")).is_err());
        assert!(check_folder(&d.path().join("logiccut/..")).is_err());
    }
    #[test]
    fn unknown_preset_does_not_create_job() {
        let d = tempfile::tempdir().unwrap();
        assert!(run(d.path(), "test", "wrong", json!({})).is_err());
        assert!(!d.path().join("target").exists())
    }
}
