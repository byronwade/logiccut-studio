//! Geometry-only import. External tools, URI loading, Python, OBJ materials
//! on disk and Blender's general-purpose importers are never invoked.
mod appearance;
mod glb;
mod obj;
pub(super) mod package;
mod ply;
pub(super) mod set_gate;
use super::{direct, id, path, plain_file, read, safe_dir, save, Task, STORAGE};
use crate::StudioResult as Result;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};
use uuid::Uuid;

type Point = [f32; 3];
const EMPTY: Point = [0.; 3];
const WHITE: Point = [1.; 3];
const LIMIT: usize = 128 * 1024 * 1024;
const VERTICES: usize = 1_500_000;
const FACES: usize = 3_000_000;
const LARGE:&str="This model is too large. Use a file under 128 MiB with up to 1.5 million vertices and 3 million triangles.";
const BAD: &str = "The model has incomplete or unsupported geometry.";
const PICK: &str = "Choose an OBJ, PLY or self-contained GLB on this computer.";
const FORMAT: &str = "logiccut/geometry/1";
const BLOB: &str = "geometry.lcm";
static SELECTED: Mutex<Option<(Uuid, PathBuf, Instant)>> = Mutex::new(None);
static DECODER: Mutex<()> = Mutex::new(());

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: Point) -> Point {
    let n = dot(a, a).sqrt();
    if n < 1e-14 || !n.is_finite() {
        [0., 0., 1.]
    } else {
        a.map(|v| v / n)
    }
}
fn srgb(v: f32) -> f32 {
    let x = v.clamp(0., 1.);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[derive(Default)]
struct Mesh {
    surface: appearance::Surface,
    p: Vec<Point>,
    n: Vec<Point>,
    c: Vec<Point>,
    t: Vec<[u32; 3]>,
}
impl Mesh {
    fn point(&mut self, p: Point, n: Point, c: Point) -> Result<u32> {
        if self.p.len() >= VERTICES {
            return Err(LARGE.into());
        }
        if p.iter()
            .chain(n.iter())
            .chain(c.iter())
            .any(|x| !x.is_finite() || x.abs() > 1.0e8)
        {
            return Err(BAD.into());
        }
        let id = self.p.len() as u32;
        self.p.push(p);
        self.n.push(n);
        self.c.push(c.map(|v| v.clamp(0., 1.)));
        Ok(id)
    }
    fn tri(&mut self, a: u32, b: u32, c: u32) -> Result<()> {
        if self.t.len() >= FACES {
            return Err(LARGE.into());
        }
        if a != b && b != c && a != c {
            self.t.push([a, b, c]);
        }
        Ok(())
    }
    fn polygon(&mut self, indices: &[u32]) -> Result<()> {
        if indices.len() < 3 || indices.len() > 4096 {
            return Err(BAD.into());
        }
        for edge in indices[1..].windows(2) {
            self.tri(indices[0], edge[0], edge[1])?;
        }
        Ok(())
    }
    fn finish(&mut self, y_up: bool) -> Result<(Point, f32)> {
        if self.p.len() < 3 {
            return Err(BAD.into());
        }
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &mut self.p {
            if y_up {
                *p = [p[0], -p[2], p[1]];
            }
            for j in 0..3 {
                lo[j] = lo[j].min(p[j]);
                hi[j] = hi[j].max(p[j]);
            }
        }
        let size = sub(hi, lo);
        let gain = size.into_iter().fold(0f32, f32::max);
        if gain < 1e-8 {
            return Err(BAD.into());
        }
        for p in &mut self.p {
            for j in 0..3 {
                p[j] = (p[j] - lo[j] - size[j] * 0.5) / gain;
            }
        }
        let mut normals = vec![EMPTY; self.p.len()];
        for ids in &self.t {
            let [a, b, c] = ids.map(|i| i as usize);
            if a >= self.p.len() || b >= self.p.len() || c >= self.p.len() {
                return Err(BAD.into());
            }
            let norm = cross(sub(self.p[b], self.p[a]), sub(self.p[c], self.p[a]));
            for k in [a, b, c] {
                for j in 0..3 {
                    normals[k][j] += norm[j]
                }
            }
        }
        for (i, p) in self.n.iter_mut().enumerate() {
            *p = unit(if dot(*p, *p) < 1e-12 {
                normals[i]
            } else if y_up {
                [p[0], -p[2], p[1]]
            } else {
                *p
            });
        }
        Ok((size, gain))
    }
    fn pack(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.p.len() * 36 + self.t.len() * 12);
        out.extend(b"LCMESH01");
        out.extend((self.p.len() as u32).to_le_bytes());
        out.extend((self.t.len() as u32).to_le_bytes());
        for attr in [&self.p, &self.n, &self.c] {
            for f in attr.iter().flatten() {
                out.extend(f.to_le_bytes())
            }
        }
        for i in self.t.iter().flatten() {
            out.extend(i.to_le_bytes())
        }
        out
    }
}

const PROXY: &str = "viewport.lcm";
const MAX_VIEW_POINTS: usize = 110_592;
const MAX_VIEW_FACES: usize = 200_000;
const SCENE_BYTES: usize = 256 * 1024 * 1024;

impl Mesh {
    /// A picture-based surface is a regular grid. Validate topology first,
    /// then resample in image space instead of collapsing fine texture into
    /// a handful of world-space voxels. Keep winding and silhouette edges.
    fn grid_preview(&self) -> Option<Mesh> {
        let head = self.t.get(..2)?;
        let max = *head.iter().flatten().max()? as usize;
        let cols = max.checked_sub(1)?;
        if cols < 2 || !self.p.len().is_multiple_of(cols) {
            return None;
        }
        let rows = self.p.len() / cols;
        if rows < 2 || self.t.len() != 2 * (cols - 1) * (rows - 1) {
            return None;
        }
        let corners = [0, 1, cols as u32, cols as u32 + 1];
        if !corners
            .iter()
            .all(|j| head.iter().flatten().any(|v| v == j))
        {
            return None;
        }
        if !head.iter().flatten().all(|j| corners.contains(j)) {
            return None;
        }
        for (cell, pair) in self.t.chunks_exact(2).enumerate() {
            let offset = (cell + cell / (cols - 1)) as u32;
            if pair[0] != head[0].map(|n| n + offset) || pair[1] != head[1].map(|n| n + offset) {
                return None;
            }
        }
        let budget = MAX_VIEW_POINTS.min(MAX_VIEW_FACES / 2);
        let ratio = (budget as f64 / self.p.len() as f64).sqrt();
        let width = ((cols as f64 * ratio) as usize).clamp(2, budget / 2);
        let height = ((rows as f64 * ratio) as usize).clamp(2, budget / width);
        let mut out = Mesh::default();
        for y in 0..height {
            let fy = (y * (rows - 1)) as f64 / (height - 1) as f64;
            let row = (fy as usize).min(rows - 2);
            let vy = (fy - row as f64) as f32;
            for x in 0..width {
                let fx = (x * (cols - 1)) as f64 / (width - 1) as f64;
                let col = (fx as usize).min(cols - 2);
                let vx = (fx - col as f64) as f32;
                let i = row * cols + col;
                let sample = |data: &[Point]| -> Point {
                    std::array::from_fn(|j| {
                        let a = data[i][j] * (1. - vx) + data[i + 1][j] * vx;
                        let b = data[i + cols][j] * (1. - vx) + data[i + cols + 1][j] * vx;
                        a * (1. - vy) + b * vy
                    })
                };
                out.p.push(sample(&self.p));
                out.c.push(sample(&self.c));
                out.n.push(unit(sample(&self.n)));
                if x + 1 < width && y + 1 < height {
                    let start = y * width + x;
                    for &face in head {
                        out.t.push(face.map(|n| {
                            let v = n as usize;
                            (start + v / cols * width + v % cols) as u32
                        }));
                    }
                }
            }
        }
        Some(out)
    }

    /// Spatially consolidate large scans for the viewport. The full arrays
    /// are retained independently for the artist source and final renderer.
    fn proxy(&self) -> Option<Mesh> {
        if self.p.len() <= MAX_VIEW_POINTS && self.t.len() <= MAX_VIEW_FACES {
            return None;
        }
        if self.t.is_empty() {
            let mut preview = Mesh::default();
            for index in 0..MAX_VIEW_POINTS {
                let i = index * (self.p.len() - 1) / (MAX_VIEW_POINTS - 1);
                preview.p.push(self.p[i]);
                preview.n.push(self.n[i]);
                preview.c.push(self.c[i]);
            }
            return Some(preview);
        }
        if let Some(grid) = self.grid_preview() {
            return Some(grid);
        }
        let mut preview = Mesh::default();
        let mut table = HashMap::new();
        let mut redirect = Vec::with_capacity(self.p.len());
        let mut count = Vec::new();
        for (i, point) in self.p.iter().enumerate() {
            let key = point.map(|v| ((v + 0.5) * 48.).clamp(0., 47.) as u8);
            let target = *table.entry(key).or_insert_with(|| {
                let index = preview.p.len();
                preview.p.push(EMPTY);
                preview.n.push(EMPTY);
                preview.c.push(EMPTY);
                count.push(0u32);
                index
            });
            redirect.push(target as u32);
            count[target] += 1;
            for (j, &value) in point.iter().enumerate() {
                preview.p[target][j] += value;
                preview.n[target][j] += self.n[i][j];
                preview.c[target][j] += self.c[i][j];
            }
        }
        for (i, n) in count.into_iter().enumerate() {
            preview.n[i] = unit(preview.n[i]);
            for j in 0..3 {
                preview.p[i][j] /= n as f32;
                preview.c[i][j] /= n as f32;
            }
        }
        let mut seen = std::collections::HashSet::new();
        for &face in &self.t {
            let [a, b, c] = face.map(|i| redirect[i as usize]);
            if a == b || b == c || a == c {
                continue;
            }
            let mut key = [a, b, c];
            key.sort_unstable();
            if seen.insert(key) {
                preview.t.push([a, b, c]);
            }
            if preview.t.len() > MAX_VIEW_FACES {
                break;
            }
        }
        if preview.t.is_empty() || preview.t.len() > MAX_VIEW_FACES {
            let mut sampled = Mesh::default();
            let mut ids = HashMap::new();
            for face in self
                .t
                .iter()
                .step_by(self.t.len().div_ceil(MAX_VIEW_POINTS / 3))
            {
                sampled.t.push(face.map(|a| {
                    *ids.entry(a).or_insert_with(|| {
                        let i = a as usize;
                        let idx = sampled.p.len() as u32;
                        sampled.p.push(self.p[i]);
                        sampled.n.push(self.n[i]);
                        sampled.c.push(self.c[i]);
                        idx
                    })
                }));
            }
            return Some(sampled);
        }
        Some(preview)
    }
}
fn sha(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn store_blob(file: &Path, data: &[u8]) -> Result<()> {
    let mut fp = File::create_new(file).map_err(|_| STORAGE)?;
    fp.write_all(data)
        .and_then(|_| fp.sync_all())
        .map_err(|_| STORAGE.into())
}
fn bounded(file: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let fp = File::open(file).map_err(|_| PICK)?;
    let size = fp.metadata().map_err(|_| PICK)?.len();
    if size > limit as u64 {
        return Err(LARGE.into());
    }
    fp.take(size + 1).read_to_end(&mut data).map_err(|_| PICK)?;
    if data.len() as u64 != size {
        return Err(PICK.into());
    }
    Ok(data)
}
fn geometry_payload(dir: &Path, mut meta: Value, data: &[u8]) -> Result<Value> {
    if data.len() < 16 || &data[..8] != b"LCMESH01" {
        return Err(BAD.into());
    }
    let n = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let count = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    if n > MAX_VIEW_POINTS || count > MAX_VIEW_FACES || data.len() != 16 + n * 36 + count * 12 {
        return Err(BAD.into());
    }
    meta["vertices"] = json!(n);
    meta["triangles"] = json!(count);
    for (index, name) in ["positions", "normals", "colors"].iter().enumerate() {
        let offset = 16 + index * n * 12;
        meta[*name] = Value::String(STANDARD.encode(&data[offset..offset + n * 12]));
    }
    meta["indices"] = Value::String(STANDARD.encode(&data[16 + n * 36..]));
    appearance::payload(dir, &mut meta, n)?;
    Ok(meta)
}

fn store(storage: &Path, data: &[u8], ext: &str, name: &str, y_up: bool) -> Result<Value> {
    import_at(storage, data, ext, name, y_up, Uuid::new_v4())
}
fn import_at(
    storage: &Path,
    data: &[u8],
    ext: &str,
    name: &str,
    y_up: bool,
    key: Uuid,
) -> Result<Value> {
    let mut mesh = match ext {
        "ply" => ply::parse(data)?,
        "obj" => obj::parse(data)?,
        "glb" => glb::parse(data)?,
        _ => return Err(PICK.into()),
    };
    let (dimensions, max_size) = mesh.finish(y_up)?;
    install(
        storage, key, mesh, ext, name, y_up, dimensions, max_size, true,
    )
}
#[allow(clippy::too_many_arguments)]
fn install(
    storage: &Path,
    key: Uuid,
    mesh: Mesh,
    ext: &str,
    name: &str,
    y_up: bool,
    dimensions: Point,
    max_size: f32,
    viewport: bool,
) -> Result<Value> {
    let preview = mesh.proxy();
    let models = safe_dir(storage, "models")?;
    let dir = models.join(key.to_string());
    fs::create_dir(&dir).map_err(|_| STORAGE)?;
    if !direct(&models, &dir, true) {
        return Err(STORAGE.into());
    }
    let raw = mesh.pack();
    let bytes = raw.len();
    let digest = sha(&raw);
    store_blob(&dir.join(BLOB), &raw)?;
    let simple = preview.is_some();
    let view = if let Some(mesh) = preview {
        drop(raw);
        let data = mesh.pack();
        store_blob(&dir.join(PROXY), &data)?;
        data
    } else {
        raw
    };
    let mut meta = json!({
        "schema":FORMAT,"id":key,"name":name,"format":ext,"dimensions":dimensions,
        "maxSize":max_size,"fullVertices":mesh.p.len(),"fullTriangles":mesh.t.len(),
        "up":if y_up{"Y"}else{"Z"},"simplified":simple,
        "bytes":bytes,"sha256":digest,"viewportSha256":if simple{sha(&view)}else{digest.clone()}
    });
    mesh.surface.write(&dir, &mut meta)?;
    save(&dir, "model.json", &meta)?;
    if !viewport {
        return Ok(meta);
    }
    geometry_payload(&dir, meta, &view)
}
fn metadata(storage: &Path, k: Uuid) -> Result<(PathBuf, Value)> {
    let folder = safe_dir(storage, "models")?;
    let dir = path(&folder, k)?;
    let meta = read(&dir, "model.json")?;
    if meta["id"] != k.to_string() || meta["schema"] != FORMAT {
        return Err(BAD.into());
    }
    Ok((dir, meta))
}
fn signature(model: &Value) -> Result<String> {
    let data = json!([
        model["sha256"],
        model["surface"],
        model["dimensions"],
        model["up"]
    ]);
    Ok(sha(&serde_json::to_vec(&data).map_err(|_| BAD)?))
}
fn info(storage: &Path, k: Uuid) -> Result<Value> {
    let (dir, meta) = metadata(storage, k)?;
    let data = bounded(&plain_file(&dir, BLOB)?, LIMIT)?;
    if meta["sha256"] != sha(&data) || meta["bytes"] != data.len() {
        return Err(BAD.into());
    }
    drop(data);
    appearance::verify(&dir, &meta)?;
    let mut item = json!({"id":k,"signature":signature(&meta)?,"textured":meta["textured"]==true});
    for field in [
        "format",
        "dimensions",
        "maxSize",
        "fullVertices",
        "fullTriangles",
        "up",
        "simplified",
    ] {
        item[field] = meta[field].clone();
    }
    Ok(item)
}
fn load(storage: &Path, k: Uuid) -> Result<Value> {
    let (dir, meta) = metadata(storage, k)?;
    let name = if meta["simplified"] == true {
        PROXY
    } else {
        BLOB
    };
    let data = bounded(
        &plain_file(&dir, name)?,
        16 + MAX_VIEW_POINTS * 36 + MAX_VIEW_FACES * 12,
    )?;
    if meta["viewportSha256"] != sha(&data) {
        return Err(BAD.into());
    }
    geometry_payload(&dir, meta, &data)
}

/// The worker receives numeric geometry only. Identity is fixed at import,
/// revalidated per job, never inferred from a project-supplied path.
pub(super) fn stage(task: &Task, recipe: &Value) -> Result<Value> {
    let mut models = json!({});
    let mut imported: HashMap<Uuid, usize> = HashMap::new();
    let mut budget = SCENE_BYTES;
    for item in recipe["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["shape"] == "mesh")
    {
        super::checkpoint(task)?;
        let key = id(&item["asset"])?;
        let packed = if let Some(n) = imported.get(&key) {
            *n
        } else {
            let (dir, meta) = metadata(&task.storage, key)
                .map_err(|_| "Import this model again before rendering.")?;
            let data = bounded(&plain_file(&dir, BLOB)?, LIMIT)?;
            if meta["sha256"] != sha(&data) || meta["bytes"] != data.len() {
                return Err("The model changed. Import it again before rendering.".into());
            }
            store_blob(&task.dir.join(format!("asset-{key}.lcm")), &data)?;
            let cost = data.len() + appearance::stage(&dir, &meta, task, key)?;
            models[key.to_string()] = json!(signature(&meta)?);
            imported.insert(key, cost);
            cost
        };
        budget = budget
            .checked_sub(packed)
            .ok_or("Split this set into shots with less than 256 MiB of geometry.")?;
    }
    Ok(models)
}

fn allowed(v: &Value, fields: &str) -> Result<()> {
    if !v
        .as_object()
        .is_some_and(|d| d.keys().all(|k| fields.split_whitespace().any(|f| k == f)))
    {
        return Err(PICK.into());
    }
    Ok(())
}
fn check_file(file: &Path) -> Result<String> {
    if !file.is_absolute()
        || file.to_string_lossy().starts_with("//")
        || (cfg!(windows) && file.to_string_lossy().starts_with('\\'))
        || file.to_string_lossy().chars().any(char::is_control)
    {
        return Err(PICK.into());
    }
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .ok_or(PICK)?
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "obj" | "glb" | "ply") {
        return Err(PICK.into());
    }
    let meta = fs::symlink_metadata(file).map_err(|_| PICK)?;
    if !meta.is_file() || meta.is_symlink() {
        return Err(PICK.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(PICK.into());
        }
    }
    if meta.len() > LIMIT as u64 {
        return Err(LARGE.into());
    }
    Ok(ext)
}
fn label(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().chars().take(60).collect())
        .unwrap_or_else(|| "Model".into())
}
#[cfg(windows)]
fn choose(owner: usize) -> Result<Value> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    if std::env::args().any(|arg| arg == "--verify-ui" || arg == "--serve-ui") {
        return Err("The file picker is disabled during verification.".into());
    }
    let filter: Vec<_> = "3D models and scans\0*.glb;*.obj;*.ply\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<_> = "Import local geometry\0".encode_utf16().collect();
    let mut file = vec![0u16; 32768];
    let mut open = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        nFilterIndex: 1,
        Flags: OFN_DONTADDTORECENT
            | OFN_FILEMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // SAFETY: all buffers outlive the synchronous Unicode dialog.
    if unsafe { GetOpenFileNameW(&mut open) } == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(Value::Null)
        } else {
            Err(PICK.into())
        };
    }
    let n = file.iter().position(|v| *v == 0).ok_or(PICK)?;
    let path = PathBuf::from(String::from_utf16(&file[..n]).map_err(|_| PICK)?);
    let format = check_file(&path)?;
    let name = label(&path);
    let ticket = Uuid::new_v4();
    *SELECTED.lock().map_err(|_| PICK)? = Some((ticket, path, Instant::now()));
    Ok(json!({"ticket":ticket,"name":name,"format":format}))
}
#[cfg(not(windows))]
fn choose(_owner: usize) -> Result<Value> {
    Err("Importing local mesh files is currently available on Windows.".into())
}
pub(super) fn route(storage: &Path, action: &str, args: &Value, owner: usize) -> Result<Value> {
    if action == "pick_model" {
        allowed(args, "")?;
        if set_gate::fixture_enabled(storage) {
            return set_gate::fixture_pick(storage);
        }
        return choose(owner);
    }
    if matches!(action, "save_set" | "import_set" | "pick_set" | "save_stem") {
        return package::route(storage, action, args, owner);
    }
    let _guard = DECODER.lock().map_err(|_| STORAGE)?;
    match action {
        "model_info" => {
            allowed(args, "id")?;
            info(storage, id(&args["id"])?)
        }
        "model" => {
            allowed(args, "id")?;
            load(storage, id(&args["id"])?)
        }
        "import_hull" => {
            allowed(args, "data")?;
            const LIMIT_B64: usize = 18 * 1024 * 1024;
            const LIMIT_RAW: usize = LIMIT_B64 / 4 * 3;
            let encoded = args["data"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= LIMIT_B64)
                .ok_or("The scan exceeds the 18 MiB upload limit.")?;
            let bytes = STANDARD.decode(encoded).map_err(|_| BAD)?;
            if bytes.len() > LIMIT_RAW
                || !(bytes.starts_with(b"ply\nformat binary_little_endian 1.0\n")
                    || bytes.starts_with(b"ply\r\nformat binary_little_endian 1.0\r\n"))
            {
                return Err("Choose a binary Studio object scan.".into());
            }
            store(storage, &bytes, "ply", "Object scan", false)
        }
        "import_scan" => {
            allowed(args, "id")?;
            let dir = safe_dir(storage, "scans")?;
            let key = id(&args["id"])?;
            let file = plain_file(&dir, &format!("{key}.ply"))?;
            let data = bounded(&file, LIMIT)?;
            store(storage, &data, "ply", "Scene scan", false)
        }
        "import_model" | "relink_model" => {
            let destination = if action == "relink_model" {
                allowed(args, "id ticket up")?;
                let old = id(&args["id"])?;
                let folder = safe_dir(storage, "models")?;
                let exists = folder
                    .join(old.to_string())
                    .try_exists()
                    .map_err(|_| STORAGE)?;
                if exists && info(storage, old).is_ok() && load(storage, old).is_ok() {
                    return Err("This model is available. Import a new model to replace it.".into());
                }
                // Never change existing files or silently update another take.
                if exists {
                    Uuid::new_v4()
                } else {
                    old
                }
            } else {
                allowed(args, "ticket up")?;
                Uuid::new_v4()
            };
            let ticket = id(&args["ticket"])?;
            let file = {
                let mut selected = SELECTED.lock().map_err(|_| PICK)?;
                if selected
                    .as_ref()
                    .is_none_or(|(k, _, t)| *k != ticket || t.elapsed().as_secs() > 1800)
                {
                    return Err(PICK.into());
                }
                selected.take().ok_or(PICK)?.1
            };
            let ext = check_file(&file)?;
            let y_up = match args["up"].as_str() {
                Some("Y") => true,
                Some("Z") => false,
                None if args["up"].is_null() => ext != "ply",
                _ => return Err("Choose the model's up axis.".into()),
            };
            let data = bounded(&file, LIMIT)?;
            import_at(storage, &data, &ext, &label(&file), y_up, destination)
        }
        _ => Err(PICK.into()),
    }
}

#[cfg(test)]
mod tests;
