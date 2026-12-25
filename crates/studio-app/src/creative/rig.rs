//! Local-only armature inspection and handoff. The picker yields a ticket,
//! never an artist path supplied by an assistant or the HTML editor.
use super::{
    artist, companion, direct, id, path, plain_file, read, render, safe_dir, Task, ACTIVE, OFFLINE,
    STORAGE,
};
use crate::StudioResult as Result;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use uuid::Uuid;

pub(super) const SOURCE: &str = include_str!("../../../../scripts/studio_blender_rigs.py");
const ROLES: [&str; 16] = [
    "root", "chest", "head", "upper.L", "upper.R", "lower.L", "lower.R", "thigh.L", "thigh.R",
    "shin.L", "shin.R", "hand.L", "hand.R", "foot.L", "foot.R", "antenna",
];
const TRUST: &str = "Review a trusted, packed Blender file first.";
const MAPPING: &str = "Choose one armature and a different valid bone for each joint.";
const PROBE:&str="Could not read this character. Save a packed Blender copy without linked assets and try again.";
static SCANNING: AtomicBool = AtomicBool::new(false);

pub(super) fn scanning() -> bool {
    SCANNING.load(Ordering::Acquire)
}
struct ProbeLease;
impl Drop for ProbeLease {
    fn drop(&mut self) {
        SCANNING.store(false, Ordering::Release);
    }
}

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 255 && !s.chars().any(char::is_control)
}

pub(super) fn mapping(args: &Value, recipe: &Value) -> Result<Option<Value>> {
    let m = &args["retarget"];
    if m.is_null() {
        return Ok(None);
    }
    if args["artist"] != true || args["trusted"] != true {
        return Err(TRUST.into());
    }
    if !matches!(recipe["subject"].as_str(), Some("rig2d" | "rig3d"))
        || !recipe["sequence"].as_array().is_some_and(|a| !a.is_empty())
    {
        return Err("Build a character performance before applying it to an artist rig.".into());
    }
    let data = m.as_object().ok_or(MAPPING)?;
    if data
        .keys()
        .any(|k| !matches!(k.as_str(), "preset" | "armature" | "bones" | "framing"))
        || m.get("preset")
            .is_some_and(|v| !matches!(v.as_str(), Some("auto" | "studio" | "humanoid")))
        || m.get("framing")
            .is_some_and(|v| !matches!(v.as_str(), Some("studio" | "scene")))
        || m.get("armature")
            .is_some_and(|v| !v.as_str().is_some_and(valid_name))
    {
        return Err(MAPPING.into());
    }
    if let Some(overrides) = m.get("bones") {
        let mut names = HashSet::new();
        for (role, raw) in overrides.as_object().ok_or(MAPPING)? {
            let name = raw.as_str().ok_or(MAPPING)?;
            let idx = ROLES.iter().position(|&r| r == role).ok_or(MAPPING)?;
            if name.is_empty() && idx >= 11 {
                continue;
            }
            if !valid_name(name) || !names.insert(name) {
                return Err(MAPPING.into());
            }
        }
    }
    Ok(Some(m.clone()))
}

/// Contains exactly a disposable copy, the bundled reader and its report.
/// Never recurse through a path taken from the source, the UI or Blender.
struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let Some(parent) = self.0.parent() else {
            return;
        };
        if !direct(parent, &self.0, true) {
            return;
        }
        for n in ["artist.blend", "worker.py", "probe.json", "problem.json"] {
            if let Ok(file) = plain_file(&self.0, n) {
                let _ = fs::remove_file(file);
            }
        }
        let sandbox = self.0.join("sandbox");
        if direct(&self.0, &sandbox, true) {
            for n in ["config", "extensions", "scripts"] {
                let d = sandbox.join(n);
                if direct(&sandbox, &d, true) {
                    let _ = fs::remove_dir(d);
                }
            }
            let _ = fs::remove_dir(sandbox);
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn acquire() -> Result<ProbeLease> {
    let active = ACTIVE.lock().map_err(|_| STORAGE)?;
    if active.is_some() || super::preview::capturing() || SCANNING.swap(true, Ordering::AcqRel) {
        return Err("Wait for the current animation task to finish.".into());
    }
    Ok(ProbeLease)
}

/// Only a graphics-only development process with its own marked artifact
/// and WebView profile can substitute a generated fixture for the picker.
pub(super) fn fixture_enabled(storage: &Path) -> bool {
    fixture_for(
        storage,
        "LOGICCUT_VERIFY_CHARACTER",
        ".verify-character",
        b"logiccut/character-check/1",
    )
}
/// Automated desktop checks may skip a file dialog only when every condition
/// holds: test flags, an opt-in variable, a private library and its marker.
pub(super) fn fixture_for(storage: &Path, key: &str, marker: &str, stamp: &[u8]) -> bool {
    let args: Vec<String> = std::env::args().collect();
    let exe = std::env::current_exe().ok();
    fixture_checked(
        storage,
        (key, marker, stamp),
        &args,
        &|name| std::env::var_os(name),
        exe.as_deref(),
    )
}
fn fixture_checked(
    storage: &Path,
    (key, marker, stamp): (&str, &str, &[u8]),
    args: &[String],
    var: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    exe: Option<&Path>,
) -> bool {
    if !args.iter().any(|s| s == "--verify-ui")
        || !args.iter().any(|s| s == "--verify-compositor")
        || var(key).as_deref() != Some("1".as_ref())
        || var("LOGICCUT_ARTIFACT_DIR").as_deref() != Some(storage.as_os_str())
        || !storage.is_absolute()
        || var("WEBVIEW2_USER_DATA_FOLDER").as_deref() != Some(storage.join("webview").as_os_str())
        || !exe.is_some_and(|f| {
            f.parent()
                .is_some_and(|dir| !dir.join("obs-runtime/bin/64bit/obs.dll").is_file())
        })
    {
        return false;
    }
    plain_file(storage, marker).is_ok_and(|file| {
        file.metadata().is_ok_and(|m| m.len() == stamp.len() as u64)
            && fs::read(file).is_ok_and(|v| v == stamp)
    })
}
pub(super) fn fixture(storage: &Path, args: &Value) -> Result<Value> {
    if !fixture_enabled(storage) || !args.as_object().is_some_and(|o| o.is_empty()) {
        return Err(TRUST.into());
    }
    let _lease = acquire()?;
    let blender = companion::locate(storage).ok_or(OFFLINE)?;
    let base = safe_dir(storage, "character-fixtures")?;
    let k = Uuid::new_v4();
    let dir = base.join(k.to_string());
    fs::create_dir(&dir).map_err(|_| STORAGE)?;
    if !direct(&base, &dir, true) {
        return Err(STORAGE.into());
    }
    let src = safe_dir(&dir, "source")?;
    let task = Task {
        id: k,
        storage: storage.to_path_buf(),
        dir: dir.clone(),
        blender: Some(blender),
        ffmpeg: None,
        cancel: Arc::new(AtomicBool::new(false)),
    };
    File::create_new(dir.join("worker.py"))
        .and_then(|mut fp| {
            fp.write_all(include_bytes!(
                "../../../../scripts/verify_shots_fixture.py"
            ))
        })
        .map_err(|_| STORAGE)?;
    render::blender(&task, "fixture", true)?;
    let generated = plain_file(&src, "shot.blend")?;
    artist::accept_fixture(generated)
}

pub(super) fn probe(storage: &Path, library: &Path, args: &Value) -> Result<Value> {
    if args["trusted"] != true {
        return Err(TRUST.into());
    }
    if args.as_object().is_none_or(|map| {
        map.keys()
            .any(|n| !matches!(n.as_str(), "prior" | "trusted" | "original" | "ticket"))
    }) {
        return Err(TRUST.into());
    }
    let prior = if args["prior"].is_null() {
        None
    } else {
        Some(path(library, id(&args["prior"])?)?)
    };
    let selected = artist::resolve(args, prior.as_deref(), false)?;
    let blender = companion::locate(storage).ok_or(OFFLINE)?;
    let _lease = acquire()?;
    let base = safe_dir(storage, "character-probes")?;
    let k = Uuid::new_v4();
    let dir = base.join(k.to_string());
    fs::create_dir(&dir).map_err(|_| STORAGE)?;
    if !direct(&base, &dir, true) {
        return Err(STORAGE.into());
    }
    let _cleanup = Sandbox(dir.clone());
    let task = Task {
        id: k,
        storage: storage.to_path_buf(),
        dir: dir.clone(),
        blender: Some(blender),
        ffmpeg: None,
        cancel: Arc::new(AtomicBool::new(false)),
    };
    artist::copy_project(&selected, &dir.join("artist.blend"))?;
    artist::check_fixture_scope(&dir.join("artist.blend"))?;
    File::create_new(dir.join("worker.py"))
        .and_then(|mut fp| write!(fp, "{SOURCE}\ninspect_character()\n"))
        .map_err(|_| STORAGE)?;
    render::blender(&task, "probe", true)?;
    let data = read(&dir, "probe.json").map_err(|_| PROBE)?;
    if !data["rigs"].as_array().is_some_and(|r| r.len() <= 8) || !data["camera"].is_boolean() {
        return Err(PROBE.into());
    }
    Ok(data)
}
pub(super) fn issue(dir: &Path) -> Option<String> {
    let v = read(dir, "problem.json").ok()?;
    let msg=match v["code"].as_str()?{
        "packed"=>"Pack the project’s assets in Blender and save a local copy without linked libraries.",
        "ambiguous"=>"Choose one armature in the character controls before rendering.",
        "mapping"=>"Check the required bone names and the arm and leg hierarchy.",
        "constraints"=>"Bake the mapped bones to a deform rig without active drivers, constraints or NLA tracks.",
        "transform"=>"Use an upright armature with a positive uniform scale and distinct shoulders.",
        "camera"=>"Select a camera in the Blender scene or use Studio framing.",
        _=>return None,
    };
    Some(msg.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_artist_and_bounded_named_joints() {
        let recipe =
            json!({"subject":"rig3d","sequence":[{"id":"a","action":"wave","start":1,"end":12}]});
        let args = json!({"artist":true,"trusted":true,"retarget":{"preset":"humanoid","armature":"Hero","bones":{"root":"Hips","upper.R":"mixamorig:RightArm","foot.L":""}}});
        assert!(mapping(&args, &recipe).unwrap().is_some());
        let mut untrusted = args.clone();
        untrusted["trusted"] = json!(false);
        assert!(mapping(&untrusted, &recipe).is_err());
        assert!(mapping(&args, &json!({"subject":"rig3d","sequence":[]})).is_err());
        for m in [
            json!({"preset":"script"}),
            json!({"armature":"\n"}),
            json!({"path":"/bad"}),
            json!({"bones":{"root":""}}),
            json!({"bones":{"root":"Hips","chest":"Hips"}}),
            json!({"bones":{"camera":"Spine"}}),
            json!({"framing":"arbitrary"}),
            json!({"bones":{"chest":"c".repeat(256)}}),
        ] {
            let mut bad = args.clone();
            bad["retarget"] = m;
            assert!(mapping(&bad, &recipe).is_err());
        }
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;

    #[test]
    fn a_fixture_needs_every_condition() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let storage = root.join("library");
        fs::create_dir(&storage).unwrap();
        fs::write(storage.join(".mark"), b"stamp/1").unwrap();
        let exe = root.join("app/studio.exe");
        let args = ["studio", "--verify-ui", "--verify-compositor"].map(String::from);
        let vars = [
            ("KEY", std::ffi::OsString::from("1")),
            ("LOGICCUT_ARTIFACT_DIR", storage.clone().into_os_string()),
            (
                "WEBVIEW2_USER_DATA_FOLDER",
                storage.join("webview").into_os_string(),
            ),
        ];
        let check = |skip_arg: &str, skip_var: &str, exe: Option<&Path>| {
            let args: Vec<_> = args.iter().filter(|a| *a != skip_arg).cloned().collect();
            let var = |name: &str| {
                vars.iter()
                    .find(|(k, _)| *k == name && name != skip_var)
                    .map(|(_, v)| v.clone())
            };
            fixture_checked(&storage, ("KEY", ".mark", b"stamp/1"), &args, &var, exe)
        };
        assert!(check("", "", Some(&exe)));
        assert!(!check("--verify-ui", "", Some(&exe)));
        assert!(!check("--verify-compositor", "", Some(&exe)));
        for (name, _) in &vars {
            assert!(!check("", name, Some(&exe)), "{name}");
        }
        assert!(!check("", "", None));
        let obs = root.join("app/obs-runtime/bin/64bit");
        fs::create_dir_all(&obs).unwrap();
        fs::write(obs.join("obs.dll"), b"x").unwrap();
        assert!(!check("", "", Some(&exe)));
        let elsewhere = root.join("other/studio.exe");
        fs::write(storage.join(".mark"), b"stamp/2").unwrap();
        assert!(!check("", "", Some(&elsewhere)));
        fs::remove_file(storage.join(".mark")).unwrap();
        assert!(!check("", "", Some(&elsewhere)));
    }
}
