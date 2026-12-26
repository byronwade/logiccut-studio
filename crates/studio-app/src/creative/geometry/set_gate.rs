//! Main-window adapter for immutable, data-only set revisions.
//! No generic path, caller-selected executable, URL or Python text is accepted.
use super::{
    allowed, bounded, check_file, direct, id, package, path, plain_file, read, safe_dir, save, sha,
    store_blob, DECODER, LIMIT, PICK, SELECTED, STORAGE,
};
use crate::StudioResult as Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    time::Duration,
};
use uuid::Uuid;

const FORMAT: &str = "logiccut/scene-gate/1";
const UNAVAILABLE: &str =
    "This set could not be validated. Use a self-contained, uncompressed GLB 2.0.";
const STALE: &str = "This set changed. Open its current version before editing.";
const FULL: &str = "This set has reached its revision budget. Save a new GLB copy to continue.";
const COPY: &str = "Choose a new GLB filename on local storage.";
const HISTORY: usize = 256;
/// What the editor's 3D view can hold. The worker reports which one a set passes.
const DETAIL: [(&str, u64, &str); 5] = [
    ("layers", 4096, "layers"),
    ("surfaces", 1400, "surfaces"),
    ("vertices", 750_000, "vertices"),
    ("triangles", 1_000_000, "triangles"),
    ("bytes", 16 * 1024 * 1024, "MB of mesh data"),
];
const CAP: u64 = 512 * 1024 * 1024;
const REQUEST: usize = 192 * 1024;
const WORKER: &str = concat!(
    include_str!("../../../../../scripts/studio_editable_set.py"),
    "\n",
    include_str!("../../../../../scripts/studio_set_view.py"),
    "\n",
    include_str!("../../../../../scripts/studio_set_gate.py")
);

/// Say "too big" only when the worker's numbers agree with a known limit.
fn refusal(report: &Value) -> String {
    let found = (report["ok"] == false && report["code"] == "set_too_detailed")
        .then(|| DETAIL.iter().find(|(kind, ..)| report["kind"] == *kind))
        .flatten();
    let (Some((kind, limit, words)), Some(count)) = (found, report["count"].as_u64()) else {
        return UNAVAILABLE.into();
    };
    if count <= *limit || report["limit"] != json!(limit) {
        return UNAVAILABLE.into();
    }
    let (count, limit) = if *kind == "bytes" {
        const MB: u64 = 1024 * 1024;
        // Round up, so a set just over the limit never reads as fitting.
        (count.div_ceil(MB), limit / MB)
    } else {
        (count, *limit)
    };
    format!(
        "This set is too detailed for the editor. It has {} {words}, and the editor can show {}. Simplify the model and export it again.",
        grouped(count),
        grouped(limit)
    )
}
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
}

fn checked_ancestors(file: &Path) -> Result<()> {
    let raw = file.to_string_lossy();
    if !file.is_absolute()
        || raw.starts_with("//")
        || raw.starts_with('\\')
        || raw.chars().any(char::is_control)
        || file
            .components()
            .any(|x| matches!(x, Component::ParentDir | Component::CurDir))
        || file
            .file_name()
            .is_none_or(|s| s.to_string_lossy().contains(':'))
    {
        return Err(UNAVAILABLE.into());
    }
    for dir in file.ancestors().skip(1) {
        let m = fs::symlink_metadata(dir).map_err(|_| UNAVAILABLE)?;
        if !m.is_dir() || m.is_symlink() {
            return Err(UNAVAILABLE.into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err(UNAVAILABLE.into());
            }
        }
    }
    Ok(())
}
fn consume(ticket: Uuid) -> Result<Vec<u8>> {
    let file = {
        let mut selected = SELECTED.lock().map_err(|_| PICK)?;
        if !selected
            .as_ref()
            .is_some_and(|(id, _, at)| *id == ticket && at.elapsed().as_secs() <= 1800)
        {
            return Err(PICK.into());
        }
        selected.take().ok_or(PICK)?.1
    };
    checked_ancestors(&file)?;
    if check_file(&file)? != "glb" || !direct(file.parent().ok_or(PICK)?, &file, false) {
        return Err(UNAVAILABLE.into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        // Reparse handles are rejected. Deny writes and deletion while reading.
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    let fp = options.open(&file).map_err(|_| PICK)?;
    let meta = fp.metadata().map_err(|_| PICK)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(PICK.into());
        }
    }
    if !meta.is_file() || meta.len() > LIMIT as u64 || meta.len() < 28 {
        return Err(UNAVAILABLE.into());
    }
    let mut bytes = Vec::new();
    fp.take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PICK)?;
    if bytes.len() as u64 != meta.len() || !bytes.starts_with(b"glTF\x02\0\0\0") {
        return Err(UNAVAILABLE.into());
    }
    Ok(bytes)
}

/// Only finite numeric controls and known operations reach the private proposal file.
fn proposal(changes: Option<&Value>) -> Result<Vec<u8>> {
    if let Some(rows) = changes {
        let rows = rows
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 128)
            .ok_or(UNAVAILABLE)?;
        for item in rows {
            let fields = match item["kind"].as_str() {
                Some("transform") => "kind node path value",
                Some("key") => "kind node clip path seconds value",
                Some("lens") => "kind node vertical_fov",
                Some("material") => "kind node primitive rgba roughness metallic",
                Some("light") => "kind node rgb intensity",
                _ => return Err(UNAVAILABLE.into()),
            };
            allowed(item, fields)?;
            let value = item.as_object().ok_or(UNAVAILABLE)?;
            if value.len() != fields.split_whitespace().count() {
                return Err(UNAVAILABLE.into());
            }
            for (field, control) in value {
                let valid = match field.as_str() {
                    "kind" => true,
                    "node" | "clip" | "primitive" => control.as_u64().is_some_and(|n| n < 8192),
                    "path" => matches!(
                        control.as_str(),
                        Some("translation" | "rotation" | "scale" | "weights")
                    ),
                    "rgb" | "rgba" | "value" => control.as_array().is_some_and(|v| {
                        !v.is_empty() && v.len() <= 64 && v.iter().all(Value::is_number)
                    }),
                    _ => control.is_number(),
                };
                if !valid {
                    return Err(UNAVAILABLE.into());
                }
            }
        }
    }
    let request = json!({"schema":FORMAT,"operation":if changes.is_some(){"revise"}else{"inspect"},
"changes":changes.cloned().unwrap_or(json!([]))});
    let data = serde_json::to_vec(&request).map_err(|_| UNAVAILABLE)?;
    if data.len() > REQUEST {
        return Err(UNAVAILABLE.into());
    }
    Ok(data)
}

struct Workspace {
    parent: PathBuf,
    dir: PathBuf,
}
impl Workspace {
    fn new(parent: &Path) -> Result<Self> {
        let dir = parent.join(format!("set-work-{}", Uuid::new_v4().simple()));
        fs::create_dir(&dir).map_err(|_| STORAGE)?;
        if !direct(parent, &dir, true) {
            return Err(STORAGE.into());
        }
        let result = Self {
            parent: parent.to_owned(),
            dir,
        };
        crate::security::private_path(&result.dir, true)?;
        Ok(result)
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        if !direct(&self.parent, &self.dir, true) {
            return;
        }
        for leaf in ["source.glb", "proposal.json", "branch.glb"] {
            if let Ok(file) = plain_file(&self.dir, leaf) {
                let _ = fs::remove_file(file);
            }
        }
        let _ = fs::remove_dir(&self.dir);
    }
}

fn python(root: &Path) -> Result<PathBuf> {
    let bin = root.join("bin");
    let runtime = bin.join("python");
    if direct(root, &bin, true) && direct(&bin, &runtime, true) {
        return plain_file(&runtime, "python.exe");
    }
    // Release builds only ever run the bundled Python. A debug build from a
    // checkout has none, so it uses the developer's own.
    if cfg!(debug_assertions) && root.join("crates/studio-app/Cargo.toml").is_file() {
        return Ok(crate::logiccut_bridge::python());
    }
    Err(UNAVAILABLE.into())
}

/// The desktop check replaces only the two file dialogs. Everything after
/// them, including the ticket, worker, locks and copy rules, is the real code.
pub(super) fn fixture_enabled(storage: &Path) -> bool {
    super::super::rig::fixture_for(
        storage,
        "LOGICCUT_VERIFY_SET",
        ".verify-set",
        b"logiccut/set-check/1",
    )
}
pub(super) fn fixture_pick(storage: &Path) -> Result<Value> {
    let dir = safe_dir(storage, "set-fixture")?;
    if dir.join("cancel").is_file() {
        return Ok(Value::Null);
    }
    let file = plain_file(&dir, "Source.glb")?;
    let ticket = Uuid::new_v4();
    *SELECTED.lock().map_err(|_| PICK)? = Some((ticket, file, std::time::Instant::now()));
    Ok(json!({"ticket":ticket,"name":"Source","format":"glb"}))
}
/// Copies never land inside the library, so the check saves beside it.
fn fixture_target(storage: &Path) -> Result<PathBuf> {
    let name = storage.file_name().ok_or(COPY)?.to_string_lossy();
    Ok(storage
        .with_file_name(format!("{name}-exports"))
        .join("Scene.glb"))
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    node: usize,
    primitive: usize,
    clip: usize,
    path: String,
    offset: usize,
}

impl Selection {
    fn channel(&self) -> Result<u8> {
        if self.node >= 8192
            || self.primitive >= 8192
            || self.clip >= 64
            || self.offset >= 1_000_000
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(match self.path.as_str() {
            "translation" => 1,
            "rotation" => 2,
            "scale" => 4,
            "weights" => 8,
            _ => return Err(UNAVAILABLE.into()),
        })
    }
    fn request(&self) -> Result<Vec<u8>> {
        self.channel()?;
        serde_json::to_vec(&json!({"schema":FORMAT, "operation":"controls", "changes":self}))
            .map_err(|_| UNAVAILABLE.into())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyPage {
    mode: u8,
    offset: usize,
    total: usize,
    keys: Vec<Vec<f64>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Controls {
    node: usize,
    primitive: usize,
    clip: usize,
    channel: u8,
    locked: u8,
    translation: Vec<f64>,
    rotation: Vec<f64>,
    scale: Vec<f64>,
    weights: Vec<f64>,
    material: Vec<f64>,
    lens: Vec<f64>,
    light: Vec<f64>,
    track: KeyPage,
}

impl Controls {
    fn read(raw: &Value, summary: &Value, query: &Selection) -> Result<Value> {
        let x: Self = serde_json::from_value(raw.clone()).map_err(|_| UNAVAILABLE)?;
        let layer = &summary["layers"][query.node];
        let bits = layer[1].as_u64().ok_or(UNAVAILABLE)?;
        let motion = layer[2].as_u64().ok_or(UNAVAILABLE)? as u8;
        let morphs = layer[3].as_u64().ok_or(UNAVAILABLE)? as usize;
        let parts = layer[4].as_u64().ok_or(UNAVAILABLE)? as usize;
        let has_matrix = bits & 32 != 0;
        let has_mesh = bits & 1 != 0;
        let joint = bits & 2 != 0;
        let page = &x.track;
        let width = match query.channel()? {
            1 | 4 => 3,
            2 => 4,
            8 if morphs > 0 => morphs,
            _ => return Err(UNAVAILABLE.into()),
        };
        let mut locked = if has_matrix || joint { 7 } else { motion & 7 };
        if has_matrix
            || page.mode == 3
            || page.total > 120_000
            || query.path == "weights" && page.total.saturating_mul(morphs) >= 500_000
        {
            locked |= 8;
        }
        if x.node != query.node
            || x.primitive != query.primitive
            || x.clip != query.clip
            || x.channel != query.channel()?
            || x.locked != locked
            || x.clip > summary["clips"].as_array().ok_or(UNAVAILABLE)?.len()
            || x.primitive >= parts.max(1)
            || has_mesh != (parts > 0)
            || x.translation.len() != if has_matrix { 0 } else { 3 }
            || x.rotation.len() != if has_matrix { 0 } else { 4 }
            || x.scale.len() != if has_matrix { 0 } else { 3 }
            || x.weights.len() != morphs
            || x.material.len() != if has_mesh { 7 } else { 0 }
            || x.lens.len() > 1
            || !x.lens.is_empty() && bits & 8 == 0
            || x.light.len() != if bits & 16 != 0 { 5 } else { 0 }
            || page.mode > 3
            || (page.mode == 0) != (page.total == 0)
            || page.mode != 0
                && (motion & x.channel == 0
                    || x.clip == summary["clips"].as_array().ok_or(UNAVAILABLE)?.len())
            || page.total > 1_000_000
            || page.offset != query.offset
            || page.offset >= page.total.max(1)
            || page.keys.len() != (page.total - page.offset).min(128)
        {
            return Err(UNAVAILABLE.into());
        }
        let mut last = -1.;
        for key in &page.keys {
            if key.len() != width + 1
                || !(0.0..=86400.0).contains(&key[0])
                || key[0] <= last
                || !key.iter().all(|v| v.is_finite() && v.abs() <= 1e8)
            {
                return Err(UNAVAILABLE.into());
            }
            last = key[0];
        }
        serde_json::to_value(x).map_err(|_| UNAVAILABLE.into())
    }
}

fn index(raw: &Value) -> Result<Value> {
    let counts = raw["counts"].as_object().ok_or(UNAVAILABLE)?;
    const KEYS: &str =
        "nodes layers roots joints meshes morphs clips tracks cameras lights textures";
    if counts.len() != KEYS.split_whitespace().count()
        || !KEYS
            .split_whitespace()
            .all(|k| raw["counts"][k].as_u64().is_some_and(|n| n <= 1_000_000))
    {
        return Err(UNAVAILABLE.into());
    }
    let rows = raw["layers"].as_array().ok_or(UNAVAILABLE)?;
    let clips = raw["clips"].as_array().ok_or(UNAVAILABLE)?;
    if rows.is_empty()
        || rows.len() > 8192
        || clips.len() > 64
        || raw["counts"]["nodes"] != json!(rows.len())
        || raw["counts"]["clips"] != json!(clips.len())
        || !rows.iter().enumerate().all(|(i, r)| {
            r.as_array().is_some_and(|v| {
                v.len() == 5
                    && v[0]
                        .as_i64()
                        .is_some_and(|n| n >= -1 && n < rows.len() as i64 && n != i as i64)
                    && v[1].as_u64().is_some_and(|n| n <= 63)
                    && v[2].as_u64().is_some_and(|n| n <= 15)
                    && v[3].as_u64().is_some_and(|n| n <= 64)
                    && v[4].as_u64().is_some_and(|n| n <= 8192)
            })
        })
        || !clips.iter().all(|r| {
            r.as_array().is_some_and(|v| {
                v.len() == 2
                    && v[0]
                        .as_f64()
                        .zip(v[1].as_f64())
                        .is_some_and(|(a, b)| 0.0 <= a && a <= b && b <= 86400.0)
            })
        })
    {
        return Err(UNAVAILABLE.into());
    }
    Ok(json!({"counts":counts,"layers":rows,"clips":clips}))
}

#[derive(Copy, Clone, Serialize)]
struct ViewRequest {
    clip: usize,
    geometry: bool,
}

impl ViewRequest {
    fn parse(args: &Value) -> Result<Self> {
        let clip = args["clip"]
            .as_u64()
            .filter(|n| *n < 64)
            .ok_or(UNAVAILABLE)? as usize;
        let geometry = match args.get("geometry") {
            Some(v) => v.as_bool().ok_or(UNAVAILABLE)?,
            None => true,
        };
        Ok(Self { clip, geometry })
    }
    fn request(self) -> Result<Vec<u8>> {
        serde_json::to_vec(&json!({"schema":FORMAT,"operation":"view","changes":self}))
            .map_err(|_| UNAVAILABLE.into())
    }
    fn read(self, data: Value, summary: &Value) -> Result<Value> {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        allowed(&data,"version clip geometry scene roots poses faces surfaces lenses lamps sections binds tracks ranges data")?;
        let nodes = summary["layers"].as_array().ok_or(UNAVAILABLE)?.len();
        let clips = summary["clips"].as_array().ok_or(UNAVAILABLE)?.len();
        if data["version"] != 1
            || data["clip"] != json!(self.clip)
            || self.clip >= clips.max(1)
            || data["geometry"] != self.geometry
            || nodes > 4096
        {
            return Err(UNAVAILABLE.into());
        }
        // Restrict every metadata leaf to a finite number. Scene labels, paths,
        // file references and custom names have no representation in this reply.
        let mut fields = 0usize;
        for (key, limit, min, width) in [
            ("roots", 64, 1, 4096),
            ("poses", 4096, 10, 16),
            ("faces", 4096, 2, 65),
            ("surfaces", 1400, 17, 17),
            ("lenses", 4096, 6, 6),
            ("lamps", 4096, 9, 9),
            ("sections", 1400, 8, 136),
            ("binds", 4096, 3, 514),
            ("tracks", 4096, 5, 5),
            ("ranges", 16384, 3, 3),
        ] {
            let rows = data[key].as_array().ok_or(UNAVAILABLE)?;
            if rows.len() > limit {
                return Err(UNAVAILABLE.into());
            }
            for row in rows {
                let values = row.as_array().ok_or(UNAVAILABLE)?;
                fields += values.len();
                if fields > 400_000
                    || !(min..=width).contains(&values.len())
                    || !values
                        .iter()
                        .all(|v| v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= 1e8))
                {
                    return Err(UNAVAILABLE.into());
                }
            }
        }
        let n = |key: &str| data[key].as_array().map_or(0, Vec::len);
        if nodes != n("poses")
            || data["scene"]
                .as_u64().is_none_or(|k| k >= n("roots") as u64)
            || (self.geometry && n("sections") != n("surfaces"))
            || (!self.geometry && (n("sections") > 0 || n("binds") > 0))
        {
            return Err(UNAVAILABLE.into());
        }
        let mut count = 0u64;
        for row in data["ranges"].as_array().ok_or(UNAVAILABLE)? {
            let start = row[0].as_u64().ok_or(UNAVAILABLE)?;
            let size = row[1]
                .as_u64()
                .filter(|v| (1..=4194304).contains(v))
                .ok_or(UNAVAILABLE)?;
            let width = row[2]
                .as_u64()
                .filter(|v| matches!(*v, 1 | 3 | 4 | 16))
                .ok_or(UNAVAILABLE)?;
            if start != count {
                return Err(UNAVAILABLE.into());
            }
            count += size * width;
            if count > 4194304 {
                return Err(UNAVAILABLE.into());
            }
        }
        let encoded = data["data"].as_str().ok_or(UNAVAILABLE)?;
        let bytes = count as usize * 4;
        if encoded.len() != bytes.div_ceil(3) * 4 {
            return Err(UNAVAILABLE.into());
        }
        let raw = STANDARD.decode(encoded).map_err(|_| UNAVAILABLE)?;
        if raw.len() != bytes
            || !raw.chunks_exact(4).all(|v| {
                let x = f32::from_le_bytes([v[0], v[1], v[2], v[3]]);
                x.is_finite() && x.abs() <= 1e8
            })
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(data)
    }
}

fn run(
    root: &Path,
    library: &Path,
    original: Vec<u8>,
    edits: Option<&Value>,
    query: Option<&Selection>,
    view: Option<ViewRequest>,
) -> Result<(Vec<u8>, Value)> {
    let request = match (query, edits, view) {
        (Some(q), None, None) => q.request()?,
        (None, None, Some(v)) => v.request()?,
        (None, changes, None) => proposal(changes)?,
        _ => return Err(UNAVAILABLE.into()),
    };
    let worker = python(root)?;
    let work = Workspace::new(library)?;
    store_blob(&work.dir.join("source.glb"), &original)?;
    store_blob(&work.dir.join("proposal.json"), &request)?;
    let source = sha(&original);
    let mut cmd = Command::new(worker);
    cmd.env_clear()
        .current_dir(&work.dir)
        .args(["-I", "-S", "-B", "-X", "utf8", "-"])
        .arg(&source)
        .arg(sha(&request));
    for name in ["SystemRoot", "WINDIR", "SystemDrive"] {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    cmd.env("TMP", &work.dir).env("TEMP", &work.dir);
    let max = if view.is_some() {
        24 * 1024 * 1024
    } else {
        1_048_576
    };
    let bytes =
        crate::ai_chat::bounded_output(cmd, WORKER.to_owned(), Duration::from_secs(40), max)
            .map_err(|_| UNAVAILABLE)?;
    let mut report: Value = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
    if report["ok"] != true || report["schema"] != FORMAT {
        return Err(refusal(&report));
    }
    let mut summary = index(&report)?;
    if let Some(selection) = query {
        let current = Controls::read(&report["controls"], &summary, selection)?;
        summary["controls"] = current;
    }
    if let Some(req) = view {
        let current = req.read(report["view"].take(), &summary)?;
        summary["view"] = current;
    }
    let output = if edits.is_some() {
        bounded(&plain_file(&work.dir, "branch.glb")?, LIMIT)?
    } else {
        original
    };
    if output.len() < 28
        || report["size"] != json!(output.len())
        || report["sha256"] != sha(&output)
    {
        return Err(UNAVAILABLE.into());
    }
    Ok((output, summary))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    revision: Uuid,
    parent: Option<Uuid>,
    digest: String,
    bytes: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema: String,
    id: Uuid,
    generation: Uuid,
    active: Uuid,
    history: Vec<Version>,
}
impl Document {
    fn check(&self, id: Uuid) -> Result<()> {
        if self.schema != FORMAT
            || self.id != id
            || self.history.is_empty()
            || self.history.len() > HISTORY
        {
            return Err(STALE.into());
        }
        let mut seen = HashSet::new();
        let mut sum = 0;
        for v in &self.history {
            if v.parent.is_none() != seen.is_empty()
                || v.parent.is_some_and(|p| !seen.contains(&p))
                || !seen.insert(v.revision)
                || !valid_digest(&v.digest)
                || v.bytes < 28
                || v.bytes > LIMIT as u64
            {
                return Err(STALE.into());
            }
            sum += v.bytes;
        }
        if sum > CAP || !seen.contains(&self.active) {
            return Err(STALE.into());
        }
        Ok(())
    }
    fn require(&self, generation: Uuid) -> Result<()> {
        if self.generation == generation {
            Ok(())
        } else {
            Err(STALE.into())
        }
    }
    fn load(dir: &Path, id: Uuid) -> Result<Self> {
        let data: Self = serde_json::from_value(read(dir, "set.json")?).map_err(|_| STALE)?;
        data.check(id)?;
        Ok(data)
    }
    fn head(&self, dir: &Path, revision: Uuid) -> Result<Vec<u8>> {
        let v = self
            .history
            .iter()
            .find(|v| v.revision == revision)
            .ok_or(STALE)?;
        let bytes = bounded(&plain_file(dir, &format!("{revision}.glb"))?, LIMIT)?;
        if v.bytes != bytes.len() as u64 || v.digest != sha(&bytes) {
            return Err(STALE.into());
        }
        Ok(bytes)
    }
    fn set_active(&mut self, dir: &Path, revision: Uuid) -> Result<()> {
        self.active = revision;
        self.generation = Uuid::new_v4();
        self.check(self.id)?;
        let state = serde_json::to_value(&*self).map_err(|_| STORAGE)?;
        save(dir, "set.json", &state)
    }
    fn append(&mut self, dir: &Path, data: &[u8]) -> Result<()> {
        let used: u64 = self.history.iter().map(|v| v.bytes).sum();
        if data.len() < 28
            || data.len() > LIMIT
            || used + data.len() as u64 > CAP
            || self.history.len() >= HISTORY
        {
            return Err(FULL.into());
        }
        let digest = sha(data);
        let revision = Uuid::new_v4();
        let parent = (!self.history.is_empty()).then_some(self.active);
        let filename = format!("{revision}.glb");
        let file = dir.join(&filename);
        store_blob(&file, data)?;
        self.history.push(Version {
            revision,
            parent,
            digest,
            bytes: data.len() as u64,
        });
        let result = self
            .head(dir, revision)
            .and_then(|_| self.set_active(dir, revision));
        if result.is_err() && direct(dir, &file, false) {
            let _ = fs::remove_file(file);
        }
        result
    }
    /// Changes that still fit, counting each as a full copy with a little growth.
    fn room(&self) -> usize {
        let used: u64 = self.history.iter().map(|v| v.bytes).sum();
        let each = self.history.iter().map(|v| v.bytes).max().unwrap_or(0) + 64 * 1024;
        let space = (CAP.saturating_sub(used) / each) as usize;
        HISTORY.saturating_sub(self.history.len()).min(space)
    }
    fn summary(&self, mut report: Value) -> Result<Value> {
        let status = report.as_object_mut().ok_or(UNAVAILABLE)?;
        status.insert("document".into(), json!(self.id));
        status.insert("generation".into(), json!(self.generation));
        status.insert("active".into(), json!(self.active));
        status.insert("room".into(), json!(self.room()));
        status.insert(
            "history".into(),
            json!(self
                .history
                .iter()
                .map(|v| json!({
                "revision":v.revision,"parent":v.parent
                }))
                .collect::<Vec<_>>()),
        );
        Ok(report)
    }
}

fn claim(dir: &Path) -> Result<fs::File> {
    let file = dir.join(".studio-write");
    let mut opts = fs::OpenOptions::new();
    opts.create(true).read(true).write(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0).custom_flags(0x0020_0000);
    }
    if file.exists() && !direct(dir, &file, false) {
        return Err(STORAGE.into());
    }
    let ownership = opts.open(&file).map_err(|_| STALE)?;
    #[cfg(not(windows))]
    ownership.try_lock().map_err(|_| STALE)?;
    Ok(ownership)
}

/// A new destination is mandatory. Publish as an atomic non-overwriting
/// hard link, then release the private name. FAT32 and exFAT drives have no
/// hard links, so write there directly, still without overwriting anything.
fn copy_new(file: &Path, storage: &Path, data: &[u8]) -> Result<Value> {
    copy_with(file, storage, data, |part, file| fs::hard_link(part, file))
}

fn write_new(dir: &Path, file: &Path, data: &[u8]) -> Result<()> {
    let mut out = fs::File::create_new(file).map_err(|_| COPY)?;
    let written = out.write_all(data).and_then(|_| out.sync_all());
    drop(out);
    let good = written.is_ok()
        && direct(dir, file, false)
        && bounded(file, LIMIT).is_ok_and(|saved| sha(&saved) == sha(data));
    if !good {
        let _ = fs::remove_file(file);
        return Err(COPY.into());
    }
    Ok(())
}

fn copy_with(
    file: &Path,
    storage: &Path,
    data: &[u8],
    link: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<Value> {
    checked_ancestors(file)?;
    let dir = file.parent().ok_or(COPY)?;
    if file.try_exists().map_err(|_| COPY)?
        || dir
            .canonicalize()
            .map_err(|_| COPY)?
            .starts_with(storage.canonicalize().map_err(|_| COPY)?)
        || !file
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("glb"))
    {
        return Err(COPY.into());
    }
    let part = dir.join(format!(".studio-{}.part", Uuid::new_v4()));
    let mut tmp = fs::File::create_new(&part).map_err(|_| COPY)?;
    let result = (|| -> Result<Value> {
        tmp.write_all(data)
            .and_then(|_| tmp.sync_all())
            .map_err(|_| COPY)?;
        drop(tmp);
        if !direct(dir, &part, false) || sha(&bounded(&part, LIMIT)?) != sha(data) {
            return Err(COPY.into());
        }
        match link(&part, file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(COPY.into()),
            Err(_) => write_new(dir, file, data)?,
        }
        Ok(json!({"saved":true,"bytes":data.len()}))
    })();
    if direct(dir, &part, false) {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Check that the editor can show a set before keeping a copy of it.
fn import(root: &Path, library: &Path, bytes: Vec<u8>) -> Result<Value> {
    let first = ViewRequest {
        clip: 0,
        geometry: true,
    };
    let (data, mut report) = run(root, library, bytes, None, None, Some(first))?;
    if let Some(fields) = report.as_object_mut() {
        fields.remove("view");
    }
    create_document(library, &data, report)
}

fn create_document(library: &Path, data: &[u8], report: Value) -> Result<Value> {
    let new = Uuid::new_v4();
    let dir = library.join(new.to_string());
    fs::create_dir(&dir).map_err(|_| STORAGE)?;
    if !direct(library, &dir, true) {
        return Err(STORAGE.into());
    }
    crate::security::private_path(&dir, true)?;
    let mut doc = Document {
        schema: FORMAT.to_owned(),
        id: new,
        generation: Uuid::new_v4(),
        active: new,
        history: vec![],
    };
    if let Err(e) = doc.append(&dir, data) {
        // A failed import leaves no files. This removes only an empty folder.
        let _ = fs::remove_dir(&dir);
        return Err(e);
    }
    doc.summary(report)
}

pub(in super::super) fn route(
    root: &Path,
    storage: &Path,
    action: &str,
    args: &Value,
    owner: usize,
) -> Result<Value> {
    // Reach this code only through main-window studio_shot. No HTTP or MCP.
    let fixture = fixture_enabled(storage);
    if owner == 0
        || std::env::args_os()
            .any(|a| a == "--serve-ui" || a == "--studio-mcp" || (a == "--verify-ui" && !fixture))
    {
        return Err(PICK.into());
    }
    let _guard = DECODER
        .try_lock()
        .map_err(|_| "Finish the current model operation first.")?;
    let folder = safe_dir(storage, "models")?;
    let library = safe_dir(&folder, "studio-sets")?;
    if action == "open_glb_set" {
        allowed(args, "ticket")?;
        let bytes = consume(id(&args["ticket"])?)?;
        return import(root, &library, bytes);
    }
    let fields = match action {
        "inspect_glb_set" => "document",
        "read_glb_layer" => "document generation selection",
        "read_glb_view" => "document generation clip geometry",
        "edit_glb_set" => "document generation changes",
        "restore_glb_set" | "fork_glb_set" => "document generation revision",
        "save_glb_copy" => "document generation",
        _ => return Err(UNAVAILABLE.into()),
    };
    allowed(args, fields)?;
    let doc_id = id(&args["document"])?;
    let dir = path(&library, doc_id)?;
    let _ownership = claim(&dir)?;
    let mut doc = Document::load(&dir, doc_id)?;
    if action != "inspect_glb_set" {
        doc.require(id(&args["generation"])?)?
    }
    let revision = if matches!(action, "restore_glb_set" | "fork_glb_set") {
        id(&args["revision"])?
    } else {
        doc.active
    };
    let original = doc.head(&dir, revision)?;
    let changes = (action == "edit_glb_set").then_some(&args["changes"]);
    let query = if action == "read_glb_layer" {
        Some(
            serde_json::from_value::<Selection>(args["selection"].clone())
                .map_err(|_| UNAVAILABLE)?,
        )
    } else {
        None
    };
    let view = if action == "read_glb_view" {
        Some(ViewRequest::parse(args)?)
    } else {
        None
    };
    let (data, report) = run(root, &library, original, changes, query.as_ref(), view)?;
    match action {
        "fork_glb_set" => return create_document(&library, &data, report),
        "edit_glb_set" => doc.append(&dir, &data)?,
        "restore_glb_set" => doc.set_active(&dir, revision)?,
        "save_glb_copy" => {
            let file = if fixture {
                fixture_target(storage)?
            } else if let Some(file) = package::dialog(owner, false, "glb")? {
                file
            } else {
                return Ok(Value::Null);
            };
            return copy_new(&file, storage, &data);
        }
        _ => {}
    }
    doc.summary(report)
}

#[cfg(test)]
#[path = "set_copy_tests.rs"]
mod copy_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn view_requires_bounded_numeric_metadata_and_exact_stream_lengths() {
        let req = ViewRequest::parse(&json!({"clip":0,"geometry":false})).unwrap();
        let value = json!({"version":1,"clip":0,"geometry":false,"scene":0,"roots":[[0]],
            "poses":[[0,0,0,0,0,0,1,1,1,1]],"faces":[],"surfaces":[],"lenses":[],"lamps":[],
            "sections":[],"binds":[],"tracks":[],"ranges":[[0,1,1]],"data":"AAAAAA=="});
        let summary = json!({"layers":[[-1,0,0,0,0]],"clips":[]});
        assert!(req.read(value.clone(), &summary).is_ok());
        for (name, invalid) in [
            ("path", json!("asset")),
            ("clip", json!(1)),
            ("data", json!("AAAA")),
            ("data", json!("AADAfw==")),
            ("roots", json!([["name"]])),
            ("ranges", json!([[1, 1, 1]])),
        ] {
            let mut copy = value.clone();
            copy[name] = invalid;
            assert!(req.read(copy, &summary).is_err());
        }
        assert!(ViewRequest::parse(&json!({"clip":64})).is_err());
        assert!(ViewRequest::parse(&json!({"clip":0,"geometry":"yes"})).is_err());
    }

    #[test]
    fn proposals_do_not_accept_path_or_text_controls() {
        let key = json!({"kind":"key","path":"translation","node":4,"clip":0,"seconds":0.25,"value":[1,0,2]});
        assert!(proposal(Some(&json!([key]))).is_ok());
        let mut bad = key.clone();
        bad["url"] = json!("unexpected");
        assert!(proposal(Some(&json!([bad]))).is_err());
        bad = key.clone();
        bad["node"] = json!("local.glb");
        assert!(proposal(Some(&json!([bad]))).is_err());
        assert!(proposal(Some(&json!([]))).is_err());
        assert!(proposal(Some(&Value::Array(vec![key; 129]))).is_err());
    }

    #[test]
    fn reads_have_bounded_typed_channels_without_paths_or_raw_labels() {
        let selection = json!({"node":0,"primitive":0,"clip":0,"path":"translation","offset":0});
        let query: Selection = serde_json::from_value(selection.clone()).unwrap();
        assert!(query.request().is_ok());
        let mut unknown = selection.clone();
        unknown["file"] = json!("outside");
        assert!(serde_json::from_value::<Selection>(unknown).is_err());
        for (key, bad) in [
            ("path", json!("source")),
            ("node", json!(8192)),
            ("offset", json!(1000000)),
        ] {
            let mut item = selection.clone();
            item[key] = bad;
            assert!(serde_json::from_value::<Selection>(item)
                .unwrap()
                .request()
                .is_err());
        }
        let layers = json!({"layers":[[-1,1,1,0,1]], "clips":[[0,1]]});
        let value = json!({"node":0,"primitive":0,"channel":1,"clip":0,"locked":1,
"translation":[0,0,0],"rotation":[0,0,0,1],"scale":[1,1,1],
"material":[1,0,0,1,1,0,0],"weights":[],"light":[],"lens":[],
"track":{"mode":1,"offset":0,"total":2,"keys":[[0,0,0,0],[1,1,0,0]]}});
        assert!(Controls::read(&value, &layers, &query).is_ok());
        for (key, malformed) in [
            ("label", json!("Private")),
            ("node", json!(3)),
            ("locked", json!(0)),
            ("material", json!([0])),
        ] {
            let mut bad = value.clone();
            bad[key] = malformed;
            assert!(Controls::read(&bad, &layers, &query).is_err());
        }
        for (key, malformed) in [
            ("mode", json!(3)),
            ("offset", json!(90)),
            ("total", json!(1)),
            ("keys", json!([[0, 0, 0, 0], [0, 1, 2, 3]])),
        ] {
            let mut bad = value.clone();
            bad["track"][key] = malformed;
            assert!(Controls::read(&bad, &layers, &query).is_err());
        }
    }

    #[test]
    fn revisions_are_immutable_and_undo_invalidates_stale_generation() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path();
        let id = Uuid::new_v4();
        let mut doc = Document {
            schema: FORMAT.to_owned(),
            id,
            generation: id,
            active: id,
            history: vec![],
        };
        doc.append(dir, &[1; 64]).unwrap();
        let old = doc.active;
        let generation = doc.generation;
        doc.append(dir, &[2; 80]).unwrap();
        let head = doc.active;
        assert_eq!(doc.head(dir, old).unwrap(), vec![1; 64]);
        doc.set_active(dir, old).unwrap();
        assert!(doc.require(generation).is_err());
        doc.append(dir, &[3; 32]).unwrap();
        assert_eq!(doc.history.last().unwrap().parent, Some(old));
        let loaded = Document::load(dir, id).unwrap();
        assert_eq!(loaded.head(dir, head).unwrap(), vec![2; 80]);
        assert!(loaded.head(dir, Uuid::new_v4()).is_err());
        fs::write(dir.join(format!("{old}.glb")), [4; 64]).unwrap();
        assert!(loaded.head(dir, old).is_err());
        assert!(!loaded
            .summary(json!({}))
            .unwrap()
            .to_string()
            .contains("digest"));
    }

    #[test]
    fn save_as_copy_never_overwrites_source_or_app_files() {
        let tmp = tempdir().unwrap();
        let storage = safe_dir(tmp.path(), "storage").unwrap();
        let file = tmp.path().join("approved.glb");
        fs::write(&file, b"synthetic original").unwrap();
        assert!(copy_new(&file, &storage, b"replace").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"synthetic original");
        assert!(copy_new(&storage.join("source.glb"), &storage, b"internal").is_err());
        assert!(copy_new(&tmp.path().join("other.txt"), &storage, b"suffix").is_err());
        let new = tmp.path().join("copy.glb");
        copy_new(&new, &storage, b"copied").unwrap();
        assert_eq!(fs::read(&new).unwrap(), b"copied");
        // USB sticks and camera cards often have no hard links.
        let refuse = |_: &Path, _: &Path| Err(std::io::Error::from(std::io::ErrorKind::Unsupported));
        let usb = tmp.path().join("usb.glb");
        copy_with(&usb, &storage, b"portable", refuse).unwrap();
        assert_eq!(fs::read(&usb).unwrap(), b"portable");
        // A file that appears during the save is never replaced.
        let late = tmp.path().join("late.glb");
        let appears = |_: &Path, file: &Path| {
            fs::write(file, b"someone else").unwrap();
            Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
        };
        assert!(copy_with(&late, &storage, b"mine", appears).is_err());
        assert_eq!(fs::read(&late).unwrap(), b"someone else");
        assert!(!fs::read_dir(tmp.path())
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".part")));
    }

    #[test]
    fn a_set_too_big_to_show_says_so_with_numbers() {
        let over = |kind: &str, count: u64, limit: u64| {
            refusal(&json!({"ok":false,"code":"set_too_detailed","kind":kind,"count":count,"limit":limit}))
        };
        let layers = over("layers", 5000, 4096);
        assert!(layers.contains("5,000 layers") && layers.contains("4,096"));
        let mesh = over("bytes", 16 * 1024 * 1024 + 1, 16 * 1024 * 1024);
        assert!(mesh.contains("17 MB of mesh data") && mesh.contains("show 16."));
        for (kind, count, limit) in [
            ("layers", 10, 4096),
            ("layers", 5000, 9),
            ("C:/private", 5000, 4096),
        ] {
            assert_eq!(over(kind, count, limit), UNAVAILABLE);
        }
        assert_eq!(refusal(&json!({"ok":false,"code":"set_unavailable"})), UNAVAILABLE);
    }

    #[test]
    fn remaining_changes_follow_both_the_count_and_the_size() {
        let version = |bytes| Version {
            revision: Uuid::new_v4(),
            parent: None,
            digest: String::new(),
            bytes,
        };
        let doc = |history| Document {
            schema: FORMAT.into(),
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            active: Uuid::new_v4(),
            history,
        };
        assert_eq!(doc(vec![version(1000)]).room(), HISTORY - 1);
        assert_eq!(doc((0..HISTORY).map(|_| version(1000)).collect()).room(), 0);
        assert_eq!(doc(vec![version(100 * 1024 * 1024)]).room(), 4);
    }

    #[test]
    fn only_the_main_window_reaches_a_set() {
        let dir = tempdir().unwrap();
        for action in [
            "open_glb_set",
            "inspect_glb_set",
            "read_glb_layer",
            "read_glb_view",
            "fork_glb_set",
            "edit_glb_set",
            "restore_glb_set",
            "save_glb_copy",
        ] {
            let result = route(dir.path(), dir.path(), action, &json!({}), 0);
            assert_eq!(result.unwrap_err(), PICK, "{action}");
            // Neither the local server nor an AI tool may name these actions.
            for source in [
                include_str!("../../control_server.rs"),
                include_str!("../../ai_chat.rs"),
                include_str!("../../../../logiccut-mcp/src/lib.rs"),
            ] {
                assert!(!source.contains(action), "{action}");
            }
        }
        assert!(!dir.path().join("models").exists());
        assert!(!fixture_enabled(dir.path()));
    }

    #[test]
    fn only_a_checkout_may_use_an_unbundled_python() {
        let dir = tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        assert!(python(&root).is_err());
        let runtime = root.join("bin/python");
        fs::create_dir_all(&runtime).unwrap();
        assert!(python(&root).is_err());
        fs::write(runtime.join("python.exe"), b"").unwrap();
        assert!(python(&root).unwrap().starts_with(&root));
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(python(&checkout).is_ok(), cfg!(debug_assertions));
    }

    /// The real worker, from import through a saved edit, on a one-triangle scene.
    #[test]
    fn a_set_survives_import_edit_restore_and_a_stale_window() {
        let dir = tempdir().unwrap();
        let library = dir.path().to_path_buf();
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let points: Vec<u8> = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let scene = json!({"asset":{"version":"2.0"},"scene":0,
            "buffers":[{"byteLength":points.len()}],
            "bufferViews":[{"buffer":0,"byteLength":points.len()}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
                "min":[0,0,0],"max":[1,1,0]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
            "scenes":[{"nodes":[0]}],
            "nodes":[{"name":"private label","mesh":0,"translation":[1,2,3]}]});
        let pack = |scene: &Value| {
            let mut scene = serde_json::to_vec(scene).unwrap();
            while !scene.len().is_multiple_of(4) {
                scene.push(b' ');
            }
            let mut glb = b"glTF\x02\0\0\0".to_vec();
            let total = 28 + scene.len() + points.len();
            glb.extend((total as u32).to_le_bytes());
            glb.extend((scene.len() as u32).to_le_bytes());
            glb.extend(b"JSON");
            glb.extend(scene);
            glb.extend((points.len() as u32).to_le_bytes());
            glb.extend(b"BIN\0");
            glb.extend(&points);
            glb
        };
        // Too many layers to show: say so every time, and keep nothing.
        let mut wide = scene.clone();
        for i in 1..4097 {
            wide["nodes"].as_array_mut().unwrap().push(json!({}));
            wide["scenes"][0]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!(i));
        }
        for _ in 0..2 {
            let refused = import(&checkout, &library, pack(&wide)).unwrap_err();
            assert!(refused.contains("4,097 layers"), "{refused}");
            assert_eq!(fs::read_dir(&library).unwrap().count(), 0);
        }
        let glb = pack(&scene);
        let made = import(&checkout, &library, glb).unwrap();
        assert!(made.get("view").is_none() && made["room"] == HISTORY - 1);
        assert!(!made.to_string().contains("private label"));
        let key = id(&made["document"]).unwrap();
        let folder = library.join(key.to_string());
        let mut doc = Document::load(&folder, key).unwrap();
        let first = doc.active;
        let stale = doc.generation;
        let change = json!([{"kind":"transform","node":0,"path":"translation","value":[4,5,6]}]);
        let original = doc.head(&folder, first).unwrap();
        let (next, _) = run(
            &checkout,
            &library,
            original.clone(),
            Some(&change),
            None,
            None,
        )
        .unwrap();
        doc.append(&folder, &next).unwrap();
        assert_ne!(doc.active, first);
        assert!(doc.require(stale).is_err());
        assert_eq!(doc.head(&folder, first).unwrap(), original);
        doc.set_active(&folder, first).unwrap();
        assert_eq!(Document::load(&folder, key).unwrap().active, first);
        // Nothing the worker used is left beside the saved set.
        assert_eq!(fs::read_dir(&library).unwrap().count(), 1);
    }
}
