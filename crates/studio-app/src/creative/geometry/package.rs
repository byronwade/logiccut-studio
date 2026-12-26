//! A portable set stores the validated recipe, normalized geometry and local
//! material data in fixed binary sections. No archive entry can name a file.
//! An import validates all sections before creating new local assets.
use super::super::recipe;
use super::*;
use flate2::{bufread::GzDecoder, write::GzEncoder, Compression};
use std::{collections::HashSet, io::BufReader};

const MAGIC: &[u8; 8] = b"LCSET001";
const CAP: usize = SCENE_BYTES + 8 * 1024 * 1024;
const HEADER: usize = 6 * 1024 * 1024;
const BAD_SET: &str = "This animation set is incomplete or incompatible with this version.";
const TOO_BIG: &str = "Split this set into smaller shots before sharing.";
const CANNOT_WRITE: &str =
    "Could not write the file. Choose another location or check available space.";
const OPEN_SET: &str = "Choose a local LogicCut animation set.";
static SOURCE: Mutex<Option<(Uuid, PathBuf, Instant)>> = Mutex::new(None);

fn chunk(sink: &mut impl Write, data: &[u8]) -> Result<()> {
    sink.write_all(&(data.len() as u32).to_le_bytes())
        .and_then(|_| sink.write_all(data))
        .map_err(|_| CANNOT_WRITE.into())
}
fn section(reader: &mut impl Read, cost: &mut usize, max: usize) -> Result<Vec<u8>> {
    let mut size = [0; 4];
    reader.read_exact(&mut size).map_err(|_| BAD_SET)?;
    let size = u32::from_le_bytes(size) as usize;
    if size == 0 || size > max {
        return Err(BAD_SET.into());
    }
    *cost = cost.checked_sub(size).ok_or(TOO_BIG)?;
    let mut data = vec![0u8; size];
    reader.read_exact(&mut data).map_err(|_| BAD_SET)?;
    Ok(data)
}
fn model_ids(recipe: &Value) -> Result<Vec<Uuid>> {
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    for entry in recipe["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["shape"] == "mesh")
    {
        let k = id(&entry["asset"])?;
        if seen.insert(k) {
            list.push(k);
        }
    }
    Ok(list)
}
fn write_set(storage: &Path, recipe: &Value, mut file: impl Write) -> Result<usize> {
    let keys = model_ids(recipe)?;
    let mut cost = SCENE_BYTES;
    let mut descriptors = Vec::new();
    for &k in &keys {
        let (dir, m) =
            metadata(storage, k).map_err(|_| "Relink the missing model before saving the set.")?;
        let mut item = json!({"id":k});
        for field in [
            "format",
            "dimensions",
            "maxSize",
            "up",
            "fullVertices",
            "fullTriangles",
            "sha256",
            "surface",
        ] {
            item[field] = m[field].clone();
        }
        appearance::verify(&dir, &m)?;
        descriptors.push((dir, item));
    }
    let list: Vec<_> = descriptors.iter().map(|(_, v)| v).collect();
    let header =
        serde_json::to_vec(&json!({"recipe":recipe,"models":list})).map_err(|_| BAD_SET)?;
    if header.len() > HEADER {
        return Err(TOO_BIG.into());
    }
    file.write_all(MAGIC).map_err(|_| CANNOT_WRITE)?;
    let mut out = GzEncoder::new(file, Compression::fast());
    chunk(&mut out, &header)?;
    for (dir, info) in descriptors {
        let mut copy = |name: &str, limit: usize, digest: &Value| -> Result<()> {
            let data = bounded(&plain_file(&dir, name)?, limit)?;
            cost = cost.checked_sub(data.len()).ok_or(TOO_BIG)?;
            if *digest != sha(&data) {
                return Err(BAD_SET.into());
            }
            chunk(&mut out, &data)
        };
        copy(BLOB, LIMIT, &info["sha256"])?;
        let surface = &info["surface"];
        if !surface.is_null() {
            copy("coordinates.f32", VERTICES * 8, &surface["uvSha256"])?;
            for (i, image) in surface["images"]
                .as_array()
                .ok_or(BAD_SET)?
                .iter()
                .enumerate()
            {
                copy(&format!("base-{i}.data"), 8 * 1024 * 1024, &image["sha256"])?;
            }
        }
    }
    out.finish().map_err(|_| CANNOT_WRITE)?;
    Ok(keys.len())
}

fn unpack(raw: &[u8], meta: &Value) -> Result<Mesh> {
    if raw.len() < 16 || &raw[..8] != b"LCMESH01" || meta["sha256"] != sha(raw) {
        return Err(BAD_SET.into());
    }
    let word = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    let n = word(8) as usize;
    let count = word(12) as usize;
    if !(3..=VERTICES).contains(&n)
        || count > FACES
        || 16 + n * 36 + count * 12 != raw.len()
        || meta["fullVertices"] != n
        || meta["fullTriangles"] != count
    {
        return Err(BAD_SET.into());
    }
    let read = |i: usize| -> Point {
        std::array::from_fn(|axis| f32::from_bits(word(16 + i * 12 + axis * 4)))
    };
    let mut mesh = Mesh::default();
    for i in 0..n {
        let p = read(i);
        let normal = read(i + n);
        let color = read(i + n * 2);
        if p.iter().any(|v| v.abs() > 0.501)
            || !(0.5..=1.5).contains(&dot(normal, normal))
            || color.iter().any(|v| !(0.0..=1.0).contains(v))
        {
            return Err(BAD_SET.into());
        }
        mesh.point(p, normal, color)?;
    }
    for i in 0..count {
        let base = 16 + n * 36 + i * 12;
        let face = [word(base), word(base + 4), word(base + 8)];
        if face.iter().any(|v| *v as usize >= n) {
            return Err(BAD_SET.into());
        }
        let [a, b, c] = face;
        mesh.tri(a, b, c)?;
    }
    if mesh.t.len() != count {
        return Err(BAD_SET.into());
    }
    Ok(mesh)
}
struct Model {
    key: Uuid,
    mesh: Mesh,
    signature: String,
    format: String,
    dimensions: Point,
    size: f32,
    y_up: bool,
}
fn read_set(storage: &Path, mut src: impl Read) -> Result<Value> {
    let mut magic = [0u8; 8];
    src.read_exact(&mut magic).map_err(|_| BAD_SET)?;
    if &magic != MAGIC {
        return Err(BAD_SET.into());
    }
    let mut reader = GzDecoder::new(BufReader::new(src.take((CAP + 1) as u64)));
    let mut header_limit = HEADER;
    let header: Value = serde_json::from_slice(&section(&mut reader, &mut header_limit, HEADER)?)
        .map_err(|_| BAD_SET)?;
    allowed(&header, "recipe models")?;
    let mut recipe = recipe::validate(header["recipe"].clone())?;
    let expected = model_ids(&recipe)?;
    let models = header["models"]
        .as_array()
        .filter(|v| v.len() == expected.len())
        .ok_or(BAD_SET)?;
    let mut budget = SCENE_BYTES;
    let mut restored = Vec::new();
    for (m, k) in models.iter().zip(expected) {
        allowed(
            m,
            "id format dimensions maxSize up fullVertices fullTriangles sha256 surface",
        )?;
        if m["id"] != k.to_string() {
            return Err(BAD_SET.into());
        }
        let format = m["format"]
            .as_str()
            .filter(|v| matches!(*v, "obj" | "ply" | "glb"))
            .ok_or(BAD_SET)?
            .to_owned();
        let y_up = match m["up"].as_str() {
            Some("Y") => true,
            Some("Z") => false,
            _ => return Err(BAD_SET.into()),
        };
        let dimensions: Point =
            serde_json::from_value(m["dimensions"].clone()).map_err(|_| BAD_SET)?;
        let size = dimensions.into_iter().fold(0f32, f32::max);
        if !(1e-8..=2e8).contains(&size)
            || dimensions.iter().any(|v| !v.is_finite() || *v < 0.)
            || m["maxSize"].as_f64().map(|v| v as f32) != Some(size)
        {
            return Err(BAD_SET.into());
        }
        let mut mesh = unpack(&section(&mut reader, &mut budget, LIMIT)?, m)?;
        mesh.surface = appearance::restore(&m["surface"], mesh.p.len(), mesh.t.len(), |limit| {
            section(&mut reader, &mut budget, limit)
        })?;
        restored.push(Model {
            key: k,
            mesh,
            signature: signature(m)?,
            format,
            dimensions,
            size,
            y_up,
        });
    }
    let mut tail = [0u8; 1];
    if reader.read(&mut tail).map_err(|_| BAD_SET)? != 0
        || reader.into_inner().read(&mut tail).map_err(|_| BAD_SET)? != 0
    {
        return Err(BAD_SET.into());
    }
    let models = safe_dir(storage, "models")?;
    let mut mapping = HashMap::new();
    let mut reused = 0;
    let mut remapped = 0;
    let mut active = Vec::new();
    for asset in restored {
        let mut k = asset.key;
        let mut install_new = true;
        if models
            .join(k.to_string())
            .try_exists()
            .map_err(|_| STORAGE)?
        {
            if info(storage, k).is_ok_and(|v| v["signature"] == asset.signature)
                && load(storage, k).is_ok()
            {
                reused += 1;
                install_new = false;
            } else {
                k = Uuid::new_v4();
                remapped += 1;
            }
        }
        if install_new {
            install(
                storage,
                k,
                asset.mesh,
                &asset.format,
                "Scene model",
                asset.y_up,
                asset.dimensions,
                asset.size,
                false,
            )?;
        }
        mapping.insert(asset.key, k);
        active.push(k);
    }
    for item in recipe
        .get_mut("objects")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter(|o| o["shape"] == "mesh")
    {
        let k = id(&item["asset"])?;
        item["asset"] = json!(mapping.get(&k).ok_or(BAD_SET)?);
    }
    Ok(json!({"recipe":recipe,"models":active,"reused":reused,"remapped":remapped}))
}

#[cfg(windows)]
pub(in super::super) fn dialog(
    owner: usize,
    open: bool,
    extension: &str,
) -> Result<Option<PathBuf>> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_DONTADDTORECENT,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    if std::env::args().any(|arg| arg == "--verify-ui" || arg == "--serve-ui") {
        return Err("File dialogs are disabled during verification.".into());
    }
    let (title, label, name) = match extension {
        "blend" if !open => (
            "Save editable Blender scene",
            "Blender scenes",
            "Scene.blend",
        ),
        "glb" if !open => ("Export animated GLB", "Binary glTF scenes", "Scene.glb"),
        "wav" if !open => ("Save isolated dialogue", "Wave audio", "Dialogue.wav"),
        "lcset" if open => ("Open an animation set", "LogicCut animation sets", ""),
        "lcset" => (
            "Save an animation set",
            "LogicCut animation sets",
            "Scene.lcset",
        ),
        _ => return Err(OPEN_SET.into()),
    };
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let filter = wide(&format!("{label}\0*.{extension}\0"));
    let title = wide(title);
    let ext = wide(extension);
    let mut file = vec![0u16; 32768];
    if !open {
        for (slot, v) in file.iter_mut().zip(name.encode_utf16()) {
            *slot = v;
        }
    }
    let mut state = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        nFilterIndex: 1,
        Flags: OFN_DONTADDTORECENT
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if open {
                OFN_FILEMUSTEXIST
            } else {
                OFN_OVERWRITEPROMPT
            },
        ..Default::default()
    };
    // SAFETY: the synchronous common dialog borrows these buffers and
    // returns before any backing storage is released.
    let selected = unsafe {
        if open {
            GetOpenFileNameW(&mut state)
        } else {
            GetSaveFileNameW(&mut state)
        }
    };
    if selected == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err(OPEN_SET.into())
        };
    }
    let n = file.iter().position(|v| *v == 0).ok_or(OPEN_SET)?;
    let path = PathBuf::from(String::from_utf16(&file[..n]).map_err(|_| OPEN_SET)?);
    if !path.is_absolute()
        || path.to_string_lossy().starts_with(['\\', '/'])
        || !path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.eq_ignore_ascii_case(extension))
    {
        return Err(OPEN_SET.into());
    }
    let parent = path.parent().ok_or(OPEN_SET)?;
    if (open || path.try_exists().map_err(|_| OPEN_SET)?) && !direct(parent, &path, false) {
        return Err(OPEN_SET.into());
    }
    Ok(Some(path))
}
#[cfg(not(windows))]
pub(in super::super) fn dialog(
    _owner: usize,
    _open: bool,
    _extension: &str,
) -> Result<Option<PathBuf>> {
    Err("Local animation set dialogs are currently available on Windows.".into())
}
fn selected(owner: usize) -> Result<Value> {
    let Some(file) = dialog(owner, true, "lcset")? else {
        return Ok(Value::Null);
    };
    if fs::metadata(&file).map_err(|_| OPEN_SET)?.len() > CAP as u64 {
        return Err(TOO_BIG.into());
    }
    let ticket = Uuid::new_v4();
    let name = label(&file);
    *SOURCE.lock().map_err(|_| STORAGE)? = Some((ticket, file, Instant::now()));
    Ok(json!({"ticket":ticket,"name":name}))
}
fn emit(path: &Path, write: impl FnOnce(&mut File) -> Result<usize>) -> Result<Value> {
    emit_limit(path, CAP as u64, write)
}
pub(in super::super) fn emit_limit(
    path: &Path,
    limit: u64,
    write: impl FnOnce(&mut File) -> Result<usize>,
) -> Result<Value> {
    let dir = path.parent().ok_or(CANNOT_WRITE)?;
    let pending = dir.join(format!(".logiccut-{}.part", Uuid::new_v4()));
    let mut target = File::create_new(&pending).map_err(|_| CANNOT_WRITE)?;
    let result = (|| -> Result<Value> {
        let count = write(&mut target)?;
        target.sync_all().map_err(|_| CANNOT_WRITE)?;
        let bytes = target.metadata().map_err(|_| CANNOT_WRITE)?.len();
        drop(target);
        if bytes > limit {
            return Err(TOO_BIG.into());
        }
        if !direct(dir, &pending, false) {
            return Err(CANNOT_WRITE.into());
        }
        fs::rename(&pending, path).map_err(|_| CANNOT_WRITE)?;
        let name = path.file_name().ok_or(CANNOT_WRITE)?.to_string_lossy();
        Ok(json!({"saved":true,"name":name,"models":count,"bytes":bytes}))
    })();
    if result.is_err() && direct(dir, &pending, false) {
        let _ = fs::remove_file(pending);
    }
    result
}
pub(super) fn route(storage: &Path, action: &str, args: &Value, owner: usize) -> Result<Value> {
    match action {
        "pick_set" => {
            allowed(args, "")?;
            selected(owner)
        }
        "save_set" => {
            allowed(args, "recipe")?;
            let recipe = recipe::validate(args["recipe"].clone())?;
            let Some(file) = dialog(owner, false, "lcset")? else {
                return Ok(Value::Null);
            };
            let _guard = DECODER.lock().map_err(|_| STORAGE)?;
            emit(&file, |out| write_set(storage, &recipe, out))
        }
        "import_set" => {
            allowed(args, "ticket")?;
            let ticket = id(&args["ticket"])?;
            let file = {
                let mut state = SOURCE.lock().map_err(|_| STORAGE)?;
                if !state
                    .as_ref()
                    .is_some_and(|(id, _, at)| *id == ticket && at.elapsed().as_secs() <= 1800)
                {
                    return Err(OPEN_SET.into());
                }
                state.take().ok_or(OPEN_SET)?.1
            };
            let _guard = DECODER.lock().map_err(|_| STORAGE)?;
            if !direct(file.parent().ok_or(OPEN_SET)?, &file, false) {
                return Err(OPEN_SET.into());
            }
            let input = File::open(file).map_err(|_| OPEN_SET)?;
            if input.metadata().map_err(|_| OPEN_SET)?.len() > CAP as u64 {
                return Err(TOO_BIG.into());
            }
            read_set(storage, input)
        }
        "save_stem" => {
            allowed(args, "id actor")?;
            let library = safe_dir(storage, "shots")?;
            let dir = path(&library, id(&args["id"])?)?;
            let job = read(&dir, "job.json")?;
            let actor = args["actor"]
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 40
                        && s.bytes().all(|b| b == b'-' || b.is_ascii_alphanumeric())
                })
                .ok_or(BAD_SET)?;
            if job["state"] != "ready"
                || !job["stems"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|v| v["actor"] == actor))
            {
                return Err("Choose the recorded dialogue from a finished shot.".into());
            }
            let clip = bounded(
                &plain_file(&dir, &format!("actor-{actor}.wav"))?,
                2 * 1024 * 1024,
            )?;
            if !clip.starts_with(b"RIFF") || clip.get(8..12) != Some(b"WAVE") {
                return Err(BAD_SET.into());
            }
            let Some(file) = dialog(owner, false, "wav")? else {
                return Ok(Value::Null);
            };
            emit(&file, |out| {
                out.write_all(&clip).map_err(|_| CANNOT_WRITE)?;
                Ok(0)
            })
        }
        _ => Err(OPEN_SET.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{image_glb, pack_glb, sample_ply};
    use super::*;

    #[test]
    fn portable_set_roundtrip_preserves_uv_rig_sequence_and_reuses_ids() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let (doc, bin) = image_glb();
        let glb = store(
            first.path(),
            &pack_glb(&doc, &bin),
            "glb",
            "Original private filename",
            true,
        )
        .unwrap();
        let ply = store(first.path(), &sample_ply(), "ply", "Color grid", false).unwrap();
        let v = recipe::validate(json!({"subject":"objects","objects":[
            {"id":"desk","shape":"mesh","asset":glb["id"]},
            {"shape":"mesh","asset":ply["id"],"parent":"desk"},
            {"shape":"mesh","asset":glb["id"],"position":[1,0,0]}],
            "actors":[{"id":"host","sequence":[{"id":"turn","action":"bow","start":1,"end":6}]}]
        }))
        .unwrap();
        let mut packed = Vec::new();
        assert_eq!(write_set(first.path(), &v, &mut packed).unwrap(), 2);
        let loaded = read_set(second.path(), packed.as_slice()).unwrap();
        assert_eq!(loaded["recipe"], v);
        assert_eq!(loaded["models"], json!([glb["id"], ply["id"]]));
        assert_eq!(loaded["remapped"], 0);
        let model = load(second.path(), id(&glb["id"]).unwrap()).unwrap();
        assert_eq!(model["positions"], glb["positions"]);
        assert_eq!(model["appearance"], glb["appearance"]);
        assert_eq!(model["indices"], glb["indices"]);
        assert_ne!(model["name"], glb["name"]);
        let again = read_set(second.path(), packed.as_slice()).unwrap();
        assert_eq!(again["reused"], 2);
        let file = second
            .path()
            .join("models")
            .join(glb["id"].as_str().unwrap())
            .join(BLOB);
        fs::write(&file, b"modified").unwrap();
        let changed = read_set(second.path(), packed.as_slice()).unwrap();
        assert_eq!(changed["remapped"], 1);
        assert_eq!(changed["reused"], 1);
        let list = &changed["recipe"]["objects"];
        assert_ne!(list[0]["asset"], glb["id"]);
        assert_eq!(list[0]["asset"], list[2]["asset"]);
        assert_eq!(fs::read(file).unwrap(), b"modified");
    }

    #[test]
    fn corrupted_or_oversize_sets_fail_before_registering_assets() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        let model = store(from.path(), &sample_ply(), "ply", "Locked", false).unwrap();
        let v = recipe::validate(
            json!({"subject":"objects","objects":[{"shape":"mesh","asset":model["id"]}]}),
        )
        .unwrap();
        let mut packed = Vec::new();
        write_set(from.path(), &v, &mut packed).unwrap();
        let n = packed.len();
        let mut broken = packed.clone();
        broken[n - 5] ^= 1;
        for bytes in [&packed[..n - 3], broken.as_slice(), &packed[..5]] {
            assert!(read_set(to.path(), bytes).is_err());
            assert!(!to.path().join("models").exists());
        }
        let mut budget = 100;
        assert!(section(&mut u32::MAX.to_le_bytes().as_slice(), &mut budget, 200).is_err());
        let mut out = packed;
        out.push(1);
        assert!(read_set(to.path(), out.as_slice()).is_err());
        assert!(!to.path().join("models").exists());
    }
}
