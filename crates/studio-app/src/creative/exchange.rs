//! Explicit desktop Save As for generated animation. Never render an imported
//! file, open the saved Blender project or launch any external editor here.
use super::{
    checkpoint, companion, direct, geometry, id, path, plain_file, preview, read, recipe, render,
    rig, save, Task, ACTIVE, OFFLINE, STORAGE, WORKER,
};
use crate::StudioResult as Result;
use ring::digest::{Context, SHA256};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};
use uuid::Uuid;

const SCRIPT: &str = include_str!("../../../../scripts/studio_blender_exchange.py");
const VERSION: &str = "logiccut/generated/1";
const LARGE: u64 = 1024 * 1024 * 1024;
const AUDIO: u64 = 2 * 1024 * 1024;
const CHOOSE:&str="Select a finished Studio-generated render. Quick Takes and imported Blender files cannot be exchanged.";
const CHANGED: &str =
    "The saved source, model or dialogue has changed. Render another take before exporting.";
const BAD_GLB: &str =
    "Blender could not make a self-contained animated GLB. Save an editable Blender scene instead.";
const BAD_SIZE: &str = "This scene exceeds the 1 GiB exchange limit. Split it into smaller shots.";
const CANNOT_WRITE: &str =
    "Could not finish the scene copy. Choose another location and check available space.";

fn hex(digest: ring::digest::Digest) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn identity(v: &Value) -> Result<String> {
    let bytes = serde_json::to_vec(v).map_err(|_| STORAGE)?;
    Ok(hex(ring::digest::digest(&SHA256, &bytes)))
}
fn transfer(file: &Path, mut out: impl Write, max: u64) -> Result<Value> {
    let mut f = File::open(file).map_err(|_| CHANGED)?;
    let len = f.metadata().map_err(|_| CHANGED)?.len();
    if len < 32 || len > max {
        return Err(BAD_SIZE.into());
    }
    let mut digest = Context::new(&SHA256);
    let mut buf = vec![0u8; 256 * 1024];
    let mut bytes = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|_| CHANGED)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > len {
            return Err(CHANGED.into());
        }
        digest.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|_| CANNOT_WRITE)?;
    }
    if len != bytes {
        return Err(CHANGED.into());
    }
    Ok(json!({"sha256":hex(digest.finish()),"bytes":bytes}))
}
fn guides(recipe: &Value) -> Vec<String> {
    let mut names = vec!["dialogue.wav".to_owned()];
    for actor in recipe["actors"].as_array().into_iter().flatten() {
        if let Some(key) = actor["id"].as_str() {
            names.push(format!("actor-{key}.wav"));
        }
    }
    names
}
pub(super) fn seal(task: &Task, v: &Value, models: &Value, stems: &Value) -> Result<()> {
    let mut audio = json!({});
    for name in guides(v) {
        if task.dir.join(&name).try_exists().map_err(|_| STORAGE)? {
            let file = plain_file(&task.dir, &name)?;
            audio[&name] = transfer(&file, io::sink(), AUDIO)?;
        }
    }
    let scene = transfer(&plain_file(&task.dir, "shot.blend")?, io::sink(), LARGE)?;
    save(
        &task.dir,
        "exchange.json",
        &json!({
            "version":VERSION,"id":task.id,"recipe":identity(v)?,"models":models,
            "scene":scene,"audio":audio,"stems":stems,
        }),
    )
}

struct Source {
    key: Uuid,
    dir: PathBuf,
    recipe: Value,
    info: Value,
    manifest: Value,
}
fn source(library: &Path, key: Uuid, glb: bool) -> Result<Source> {
    let dir = path(library, key)?;
    let job = read(&dir, "job.json")?;
    let info = &job["info"];
    if job["id"] != json!(key)
        || job["type"] != "render"
        || job["state"] != "ready"
        || job["standin"] == true
        || job["artist"] != false
        || !job["retarget"].is_null()
        || info["source"] != "studio"
        || info["exchange"] != true
    {
        return Err(CHOOSE.into());
    }
    if glb && info["glb"] != true {
        return Err("Use a mesh with up to 1.5 million imported vertices and 3 million triangles, or save a Blender scene.".into());
    }
    let manifest = read(&dir, "exchange.json")?;
    if manifest["version"] != VERSION
        || manifest["id"] != json!(key)
        || manifest["recipe"] != identity(&job["recipe"])?
        || !manifest["models"].is_object()
        || !manifest["audio"].is_object()
    {
        return Err(CHANGED.into());
    }
    let v = recipe::validate(job["recipe"].clone())?;
    plain_file(&dir, "shot.blend")?;
    plain_file(&dir, render::output_name(&v))?;
    Ok(Source {
        key,
        dir,
        recipe: v,
        info: info.clone(),
        manifest,
    })
}
fn copy_scene(src: &Source, to: &Path) -> Result<Value> {
    let file = plain_file(&src.dir, "shot.blend")?;
    geometry::package::emit_limit(to, LARGE, |out| {
        if transfer(&file, out, LARGE)? != src.manifest["scene"] {
            return Err(CHANGED.into());
        }
        Ok(src.info["imports"].as_u64().unwrap_or(0) as usize)
    })
}

// A bounded GLB 2 container. External URI references would make the saved
// copy incomplete. The JSON and binary chunks must cover the whole file.
fn validate_glb(file: &Path, info: &Value) -> Result<Value> {
    let mut f = File::open(file).map_err(|_| BAD_GLB)?;
    let n = f.metadata().map_err(|_| BAD_GLB)?.len();
    if n > LARGE {
        return Err(BAD_SIZE.into());
    }
    let mut head = [0u8; 20];
    f.read_exact(&mut head).map_err(|_| BAD_GLB)?;
    let u32_at =
        |bytes: &[u8], i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as u64;
    let len = u32_at(&head, 12);
    if &head[..4] != b"glTF"
        || u32_at(&head, 4) != 2
        || u32_at(&head, 8) != n
        || !(4..=32 * 1024 * 1024).contains(&len)
        || len % 4 != 0
        || len + 28 > n
        || &head[16..] != b"JSON"
    {
        return Err(BAD_GLB.into());
    }
    let mut json = vec![0; len as usize];
    f.read_exact(&mut json).map_err(|_| BAD_GLB)?;
    let meta: Value = serde_json::from_slice(&json).map_err(|_| BAD_GLB)?;
    let mut bin = [0u8; 8];
    f.read_exact(&mut bin).map_err(|_| BAD_GLB)?;
    let bytes = u32_at(&bin, 0);
    let count = |field: &str| meta[field].as_array().map_or(0, Vec::len);
    let buffer = &meta["buffers"][0];
    let size = buffer["byteLength"].as_u64().ok_or(BAD_GLB)?;
    if meta["asset"]["version"] != "2.0"
        || count("buffers") != 1
        || buffer.get("uri").is_some()
        || bytes == 0
        || bytes % 4 != 0
        || bytes + len + 28 != n
        || &bin[4..] != b"BIN\0"
        || size > bytes
        || bytes - size > 3
        || count("meshes") == 0
        || count("cameras") == 0
        || count("nodes") == 0
        || (info["actors"].as_u64().unwrap_or(0) > 0 && count("skins") == 0)
        || (info["textured"].as_u64().unwrap_or(0) > 0 && count("images") == 0)
        || (info["placements"].as_u64().unwrap_or(0) > 0 && count("animations") == 0)
    {
        return Err(BAD_GLB.into());
    }
    let views = meta["bufferViews"].as_array().ok_or(BAD_GLB)?;
    for view in views {
        let offset = view["byteOffset"].as_u64().unwrap_or(0);
        let length = view["byteLength"].as_u64().ok_or(BAD_GLB)?;
        if view["buffer"] != 0 || length == 0 || offset > size || length > size - offset {
            return Err(BAD_GLB.into());
        }
    }
    for image in meta["images"].as_array().into_iter().flatten() {
        if image.get("uri").is_some()
            || !matches!(image["mimeType"].as_str(), Some("image/png" | "image/jpeg"))
            || image["bufferView"]
                .as_u64()
                .is_none_or(|i| i >= views.len() as u64)
        {
            return Err(BAD_GLB.into());
        }
    }
    Ok(
        json!({"models":count("meshes"),"animations":count("animations"),
              "skins":count("skins"),"images":count("images"),"cameras":count("cameras")}),
    )
}

// A one-shot export owns this directory exclusively. Remove only files this
// operation created. Never follow links or walk arbitrary subdirectories.
struct Export(Task);
impl Drop for Export {
    fn drop(&mut self) {
        let task = &self.0;
        if let Ok(mut slot) = ACTIVE.lock() {
            if slot
                .as_ref()
                .is_some_and(|(key, c)| *key == task.id && Arc::ptr_eq(c, &task.cancel))
            {
                *slot = None;
            }
        }
        if !direct(&task.storage, &task.dir, true) {
            return;
        }
        if let Ok(entries) = fs::read_dir(&task.dir) {
            for entry in entries.flatten().take(2048) {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let target = entry.path();
                if (matches!(
                    name.as_ref(),
                    "scene.glb"
                        | "worker.py"
                        | "request.json"
                        | "progress.json"
                        | "cast.json"
                        | "poses.json"
                        | "dialogue.wav"
                ) || name.starts_with("asset-")
                    || name.starts_with("actor-"))
                    && direct(&task.dir, &target, false)
                {
                    let _ = fs::remove_file(target);
                }
            }
        }
        for name in ["frames", "passes", "sandbox"] {
            let dir = task.dir.join(name);
            if !direct(&task.dir, &dir, true) {
                continue;
            }
            if name == "sandbox" {
                for folder in ["config", "scripts", "extensions"] {
                    let child = dir.join(folder);
                    if direct(&dir, &child, true) {
                        if folder == "extensions" {
                            // Blender 5 creates a compatibility probe in its
                            // private profile even in factory/offline mode.
                            let cache = child.join(".cache");
                            if direct(&child, &cache, true) {
                                if let Ok(file) = plain_file(&cache, "compat.dat") {
                                    let _ = fs::remove_file(file);
                                }
                                let _ = fs::remove_dir(cache);
                            }
                        }
                        let _ = fs::remove_dir(child);
                    }
                }
            }
            let _ = fs::remove_dir(dir);
        }
        let _ = fs::remove_dir(&task.dir);
    }
}

fn reserve(storage: &Path, key: Uuid) -> Result<Export> {
    let mut guard = ACTIVE.lock().map_err(|_| STORAGE)?;
    if guard.is_some() || rig::scanning() || preview::capturing() {
        return Err("Finish the current animation task before exporting.".into());
    }
    let blender = companion::locate(storage).ok_or(OFFLINE)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let dir = storage.join(format!(".exchange-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|_| STORAGE)?;
    if !direct(storage, &dir, true) {
        return Err(STORAGE.into());
    }
    let task = Task {
        id: key,
        storage: storage.to_owned(),
        cancel: cancel.clone(),
        dir,
        blender: Some(blender),
        ffmpeg: None,
    };
    *guard = Some((key, cancel));
    Ok(Export(task))
}

fn export_glb(storage: &Path, src: &Source, out: &Path) -> Result<Value> {
    let guard = reserve(storage, src.key)?;
    let task = &guard.0;
    let v = &src.recipe;
    if geometry::stage(task, v)? != src.manifest["models"] {
        return Err(CHANGED.into());
    }
    let audio = &src.manifest["audio"];
    let mut count = 0;
    for name in guides(v) {
        if let Some(expected) = audio.get(&name) {
            let original = plain_file(&src.dir, &name)?;
            let file = File::create_new(task.dir.join(&name)).map_err(|_| STORAGE)?;
            if transfer(&original, file, AUDIO)? != *expected {
                return Err(CHANGED.into());
            }
            count += 1;
        }
    }
    if audio.as_object().ok_or(CHANGED)?.len() != count {
        return Err(CHANGED.into());
    }
    // Only the validated recipe supplies actor IDs. Never convert metadata
    // into paths or pass arbitrary Blender arguments through to the worker.
    let stems: Vec<_> = v["actors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let id = a["id"].as_str()?;
            audio.get(format!("actor-{id}.wav"))?;
            Some(json!({"actor":id,"audible":false}))
        })
        .collect();
    render::motion_inputs(task, v)?;
    save(
        &task.dir,
        "request.json",
        &json!({"recipe":v,"artist":false,"exchange":true,
        "stems":stems,"threads":3,"cache":false}),
    )?;
    let mut worker = File::create_new(task.dir.join("worker.py")).map_err(|_| STORAGE)?;
    writeln!(worker, "{SCRIPT}\n{WORKER}").map_err(|_| STORAGE)?;
    drop(worker);
    render::blender(task, "exchange", false)?;
    checkpoint(task)?;
    let file = plain_file(&task.dir, "scene.glb")?;
    let details = validate_glb(&file, &src.info)?;
    let mut receipt = geometry::package::emit_limit(out, LARGE, |to| {
        transfer(&file, to, LARGE)?;
        checkpoint(task)?;
        Ok(details["models"].as_u64().unwrap_or_default() as usize)
    })?;
    for key in ["skins", "animations", "images", "cameras"] {
        receipt[key] = details[key].clone();
    }
    Ok(receipt)
}

pub(super) fn run(
    storage: &Path,
    library: &Path,
    action: &str,
    args: &Value,
    owner: usize,
) -> Result<Value> {
    if args.as_object().is_none_or(|o| o.len() != 1) {
        return Err(CHOOSE.into());
    }
    let glb = match action {
        "save_blend" => false,
        "export_glb" => true,
        _ => return Err(CHOOSE.into()),
    };
    let extension = if glb { "glb" } else { "blend" };
    let src = source(library, id(&args["id"])?, glb)?;
    let Some(file) = geometry::package::dialog(owner, false, extension)? else {
        return Ok(Value::Null);
    };
    let parent = file
        .parent()
        .ok_or(CANNOT_WRITE)?
        .canonicalize()
        .map_err(|_| CANNOT_WRITE)?;
    if parent.starts_with(library.canonicalize().map_err(|_| STORAGE)?) {
        return Err("Save your copy outside the internal shot library.".into());
    }
    let mut receipt = if glb {
        export_glb(storage, &src, &file)?
    } else {
        copy_scene(&src, &file)?
    };
    receipt["frames"] = src.info["frames"].clone();
    receipt["hasAudio"] = json!(!glb && src.info["packedAudio"].as_u64().unwrap_or_default() > 0);
    receipt["format"] = json!(extension);
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn synthetic_octahedron(storage: &Path) -> Value {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let mut data=b"ply\nformat binary_little_endian 1.0\nelement vertex 6\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 8\nproperty list uchar uint vertex_indices\nend_header\n".to_vec();
        for (point, color) in [
            ([0_f32, 0., 1.], [245_u8, 130, 30]),
            ([0., 0., -1.], [45, 115, 232]),
            ([1., 0., 0.], [10, 170, 255]),
            ([0., 1., 0.], [225, 40, 175]),
            ([-1., 0., 0.], [72, 136, 204]),
            ([0., -1., 0.], [143, 219, 87]),
        ] {
            for value in point {
                data.extend(value.to_le_bytes());
            }
            data.extend(color);
        }
        for face in [
            [0u32, 2, 3],
            [0, 3, 4],
            [0, 4, 5],
            [0, 5, 2],
            [1, 3, 2],
            [1, 4, 3],
            [1, 5, 4],
            [1, 2, 5],
        ] {
            data.push(3);
            for value in face {
                data.extend(value.to_le_bytes());
            }
        }
        geometry::route(
            storage,
            "import_hull",
            &json!({"data":STANDARD.encode(data)}),
            0,
        )
        .unwrap()
    }
    fn tone(storage: &Path, id: &str, hz: f32) -> super::super::stems::Stem {
        let file = storage.join(format!("guide-{id}.wav"));
        let mut wave = b"RIFF".to_vec();
        wave.extend(32036u32.to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16u32.to_le_bytes());
        wave.extend([1, 0, 1, 0]);
        wave.extend(16000u32.to_le_bytes());
        wave.extend(32000u32.to_le_bytes());
        wave.extend([2, 0, 16, 0]);
        wave.extend(b"data");
        wave.extend(32000u32.to_le_bytes());
        for frame in 0..16000 {
            let value = (hz * std::f32::consts::TAU * frame as f32 / 16000.).sin() * 11000.;
            wave.extend((value as i16).to_le_bytes());
        }
        fs::write(&file, wave).unwrap();
        super::super::stems::Stem {
            actor: id.to_owned(),
            audible: true,
            path: file,
            offset: 0,
            gain: 0.,
        }
    }

    /// Use temporary generated geometry, two actors and two synthetic tones.
    /// No artist inputs, account, external network, camera or picker needed.
    #[test]
    #[ignore = "Requires local Blender 5, FFmpeg and FFprobe. Run alone."]
    fn generated_blender_exchange() {
        let d = tempdir().unwrap();
        let storage = d.path();
        let model = synthetic_octahedron(storage);
        let mut v:Value=serde_json::from_str(r##"{
            "name":"Placement and handoff", "subject":"objects","width":640,"fps":12,"seconds":1,
            "transparent":false,"actors":[
                {"id":"one","name":"Shell","subject":"rig3d","color":"#00968f",
                 "sequence":[{"id":"greet","action":"wave","start":1,"end":12}],
                 "poses":[
                    {"frame":2,"position":[-1.5,0.08,0.015],"rotation":[0,0,17],"scale":0.80},
                    {"frame":11,"position":[-0.9,-0.03,0.015],"rotation":[2,-3,-27],"scale":0.73}]},
                {"id":"two","name":"Dust","subject":"rig3d","color":"#cf5734",
                 "sequence":[{"id":"return","action":"bow","start":1,"end":12}],
                 "poses":[{"frame":4,"position":[1.2,0.25,0.012],"rotation":[0,0,-17],"scale":0.81}]}
            ],
            "objects":[
                {"id":"deck","shape":"cylinder","size":[0.68,0.68,0.29],"spin":[0,0,0.125],
                 "poses":[
                    {"frame":3,"position":[-0.33,0.12,0.16],"rotation":[0,0,10],"size":[0.66,0.72,0.28]},
                    {"frame":7,"position":[0.35,0.05,0.26],"rotation":[6,-8,370],"size":[0.83,0.57,0.24],"curve":"hold"},
                    {"frame":10,"position":[0.12,0.08,0.22],"rotation":[3,0,700],"size":[0.55,0.74,0.29],"curve":"linear"}]},
                {"id":"halo","parent":"deck","shape":"ring","size":[0.91,0.91,0.7],"spin":[0,0,0.025],
                 "poses":[{"frame":6,"position":[0,0,0.78],"rotation":[90,0,0],"size":[0.99,0.99,0.70]}]},
                {"id":"crystal","parent":"deck","shape":"mesh","size":[0.73,0.73,0.73],"spin":[0,0,0.44],
                 "poses":[
                    {"frame":1,"position":[0,0,0.9],"rotation":[0,0,0],"size":[0.8,0.8,0.8],"curve":"linear"},
                    {"frame":8,"position":[0.03,-0.08,0.74],"rotation":[10,0,20],"size":[0.6,0.8,0.5]},
                    {"frame":12,"position":[-0.02,0,0.78],"rotation":[0,0,45],"size":[0.73,0.73,0.73]}]},
                {"id":"panel","shape":"plane","size":[7,3,1],"position":[0,0.7,-0.008]}
            ]
        }"##).unwrap();
        v["objects"][2]["asset"] = model["id"].clone();
        let input = super::super::Submission {
            recipe: recipe::validate(v).unwrap(),
            parent: None,
            artist: None,
            voice: None,
            preview: None,
            retarget: None,
            audible: false,
            resume: false,
            download: false,
            stems: vec![tone(storage, "one", 440.), tone(storage, "two", 660.)],
        };
        let key = Uuid::new_v4();
        let dir = super::super::safe_dir(storage, &key.to_string()).unwrap();
        let task = Task {
            id: key,
            dir,
            storage: storage.to_owned(),
            cancel: Arc::new(AtomicBool::new(false)),
            blender: companion::locate(storage),
            ffmpeg: render::ffmpeg(storage),
        };
        let info = render::run(&task, &input).unwrap();
        assert_eq!(info["packedAudio"], 2);
        assert_eq!(info["placements"], 5);
        save(
            &task.dir,
            "job.json",
            &json!({"id":key,"state":"ready","type":"render","artist":false,
            "recipe":input.recipe,"info":info}),
        )
        .unwrap();
        let src = source(storage, key, true).unwrap();
        let check = super::super::safe_dir(storage, "generated-archive-check").unwrap();
        copy_scene(&src, &check.join("Scene.blend")).unwrap();
        let receipt = export_glb(storage, &src, &check.join("Scene.glb")).unwrap();
        assert_eq!(receipt["animations"], 1);
        assert_eq!(receipt["skins"], 2);
        assert_eq!(receipt["cameras"], 1);
        assert!(!fs::read_dir(storage)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".exchange-")));
        save(
            &check,
            "verify.json",
            &json!({"scope":"studio-generated-fixture","recipe":input.recipe,"info":info}),
        )
        .unwrap();
        fs::write(
            check.join("worker.py"),
            include_str!("../../../../scripts/verify_shots_exchange.py"),
        )
        .unwrap();
        let verify = Task { dir: check, ..task };
        render::blender(&verify, "exchange", false).unwrap();
        let report = read(&verify.dir, "report.json").unwrap();
        assert_eq!(report["curves"], 45);
        assert_eq!(report["checks"], 72);
        assert_eq!(report["sounds"], 2);
        println!("Verified scene handoff {report}");
    }

    fn fixture(dir: &Path) -> (Uuid, Value) {
        let id = Uuid::new_v4();
        let root = dir.join(id.to_string());
        fs::create_dir(&root).unwrap();
        let task = Task {
            id,
            dir: root.clone(),
            storage: dir.to_owned(),
            blender: None,
            ffmpeg: None,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let recipe =
            recipe::validate(json!({"subject":"rig3d","width":640,"fps":12,"seconds":1})).unwrap();
        let job = json!({"id":id,"state":"ready","type":"render","artist":false,
            "info":{"source":"studio","exchange":true,"glb":true},"recipe":recipe});
        fs::write(root.join("shot.blend"), [0x17; 96]).unwrap();
        fs::write(root.join(render::output_name(&recipe)), [0x01; 96]).unwrap();
        save(&root, "job.json", &job).unwrap();
        seal(&task, &recipe, &json!({}), &json!([])).unwrap();
        (id, job)
    }
    #[test]
    fn generated_copy_is_atomic_and_checks_bytes() {
        let d = tempdir().unwrap();
        let (key, _) = fixture(d.path());
        let source = source(d.path(), key, false).unwrap();
        let to = d.path().join("Copy.blend");
        assert_eq!(copy_scene(&source, &to).unwrap()["bytes"], 96);
        fs::write(source.dir.join("shot.blend"), [0x04; 96]).unwrap();
        assert!(copy_scene(&source, &to).is_err());
        assert_eq!(fs::read(&to).unwrap(), vec![0x17; 96]);
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
    }
    #[test]
    fn cannot_export_artist_standin_or_altered_source() {
        let d = tempdir().unwrap();
        let (key, job) = fixture(d.path());
        assert!(source(d.path(), key, true).is_ok());
        for (field, value) in [
            ("artist", json!(true)),
            ("retarget", json!({})),
            ("standin", json!(true)),
            ("state", json!("running")),
            ("recipe", json!({"fps":30})),
        ] {
            let mut changed = job.clone();
            changed[field] = value;
            save(&d.path().join(key.to_string()), "job.json", &changed).unwrap();
            assert!(source(d.path(), key, true).is_err());
        }
        assert!(run(
            d.path(),
            d.path(),
            "save_blend",
            &json!({"id":key,"file":"bad"}),
            0
        )
        .is_err());
    }
    fn test_glb(path: &Path, v: &Value) {
        let mut bytes = serde_json::to_vec(v).unwrap();
        while !bytes.len().is_multiple_of(4) {
            bytes.push(b' ')
        }
        let mut blob = b"glTF\x02\0\0\0".to_vec();
        blob.extend((bytes.len() as u32 + 32).to_le_bytes());
        blob.extend((bytes.len() as u32).to_le_bytes());
        blob.extend(b"JSON");
        blob.extend(bytes);
        blob.extend(b"\x04\0\0\0BIN\0\0\0\0\0");
        fs::write(path, blob).unwrap();
    }
    #[test]
    fn glb_archive_requires_embedded_assets_and_complete_chunks() {
        let d = tempdir().unwrap();
        let file = d.path().join("Bundle.glb");
        let mut meta = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":4}],
            "bufferViews":[{"buffer":0,"byteLength":4}],"cameras":[{}],"nodes":[{}],"meshes":[{}]});
        test_glb(&file, &meta);
        assert_eq!(validate_glb(&file, &json!({})).unwrap()["models"], 1);
        assert!(validate_glb(&file, &json!({"actors":1})).is_err());
        assert!(validate_glb(&file, &json!({"textured":1})).is_err());
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_len(22)
            .unwrap();
        assert!(validate_glb(&file, &json!({})).is_err());
        meta["buffers"][0]["uri"] = json!("external.bin");
        test_glb(&file, &meta);
        assert!(validate_glb(&file, &json!({})).is_err());
        meta["buffers"][0].as_object_mut().unwrap().remove("uri");
        meta["images"] = json!([{"uri":"external.png"}]);
        test_glb(&file, &meta);
        assert!(validate_glb(&file, &json!({})).is_err());
        meta["images"] = json!([]);
        meta["bufferViews"][0]["byteLength"] = json!(5);
        test_glb(&file, &meta);
        assert!(validate_glb(&file, &json!({})).is_err());
    }
}
