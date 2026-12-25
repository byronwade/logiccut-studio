//! Local base-color maps from embedded GLB buffer views. Only an image
//! with a supported signature, finite dimensions and a verified byte count
//! is handed to the viewport or Blender. No image filenames come from GLB.
use super::*;

const MAX_IMAGES: usize = 16;
const MAX_GROUPS: usize = 96;
const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_ASSET: usize = 16 * 1024 * 1024;
const MAX_PIXELS: usize = 24 * 1024 * 1024;
const TOO_LARGE:&str="Use up to 16 embedded PNG or JPEG images, 4096 pixels per side, 8 MiB each and 16 MiB combined.";
const INVALID: &str = "Use an embedded PNG or JPEG base-color map with valid UVs.";
const UV: &str = "coordinates.f32";

#[derive(Default)]
pub(super) struct Surface {
    pub(super) coords: Vec<[f32; 2]>,
    pub(super) groups: Vec<Value>,
    images: Vec<Image>,
    size: Budget,
}
struct Image {
    source: usize,
    meta: Value,
    data: Vec<u8>,
}

fn jpeg(data: &[u8]) -> Result<(usize, usize)> {
    if !data.starts_with(b"\xff\xd8") || !data.ends_with(b"\xff\xd9") {
        return Err(INVALID.into());
    }
    let mut cursor = 2;
    let mut size = None;
    let word = |n: usize| u16::from_be_bytes([data[n], data[n + 1]]) as usize;
    for _ in 0..4096 {
        if cursor + 4 > data.len() || data[cursor] != 0xff {
            return Err(INVALID.into());
        }
        let marker = data[cursor + 1];
        if marker == 0xff {
            cursor += 1;
            continue;
        }
        let len = word(cursor + 2);
        if len < 2 || cursor + len + 2 > data.len() {
            return Err(INVALID.into());
        }
        if marker == 0xda {
            return size.ok_or(INVALID.into());
        }
        if (0xc0..=0xc3).contains(&marker) {
            if len < 8 || size.is_some() || data[cursor + 4] != 8 {
                return Err(INVALID.into());
            }
            size = Some((word(cursor + 7), word(cursor + 5)));
        }
        cursor += 2 + len;
    }
    Err(INVALID.into())
}
fn png(data: &[u8]) -> Result<(usize, usize)> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || data.len() < 45
        || !data.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Err(INVALID.into());
    }
    let word = |n: usize| u32::from_be_bytes(data[n..n + 4].try_into().unwrap()) as usize;
    let mut i = 33;
    let mut pixels = false;
    while i + 12 <= data.len() {
        let n = word(i);
        if n > data.len() - i - 12 {
            return Err(INVALID.into());
        }
        match &data[i + 4..i + 8] {
            b"IHDR" | b"acTL" | b"fcTL" | b"fdAT" => return Err(INVALID.into()),
            b"IDAT" => pixels = true,
            _ => (),
        }
        i += n + 12;
    }
    if i != data.len() || !pixels {
        return Err(INVALID.into());
    }
    Ok((word(16), word(20)))
}
#[derive(Default)]
struct Budget {
    bytes: usize,
    pixels: usize,
}
impl Budget {
    fn inspect(&mut self, mime: &str, bytes: &[u8]) -> Result<(usize, usize)> {
        if bytes.len() > MAX_IMAGE || self.bytes + bytes.len() > MAX_ASSET {
            return Err(TOO_LARGE.into());
        }
        let (w, h) = match mime {
            "image/png" => png(bytes)?,
            "image/jpeg" => jpeg(bytes)?,
            _ => return Err(INVALID.into()),
        };
        if w == 0 || h == 0 || w > 4096 || h > 4096 || self.pixels + w * h > MAX_PIXELS {
            return Err(TOO_LARGE.into());
        }
        self.bytes += bytes.len();
        self.pixels += w * h;
        Ok((w, h))
    }
}

impl Surface {
    pub(super) fn attach(&mut self, source: usize, mime: &str, data: &[u8]) -> Result<usize> {
        if let Some(slot) = self.images.iter().position(|im| im.source == source) {
            return Ok(slot);
        }
        if self.images.len() >= MAX_IMAGES {
            return Err(TOO_LARGE.into());
        }
        let (w, h) = self.size.inspect(mime, data)?;
        let i = self.images.len();
        let meta = json!({"width":w,"height":h,"mime":mime,"bytes":data.len(),"sha256":sha(data)});
        self.images.push(Image {
            source,
            meta,
            data: data.to_vec(),
        });
        Ok(i)
    }
    pub(super) fn write(&self, dir: &Path, model: &mut Value) -> Result<()> {
        model["textured"] = json!(!self.images.is_empty());
        if self.images.is_empty() {
            return Ok(());
        }
        if self.groups.is_empty()
            || self.groups.len() > MAX_GROUPS
            || model["fullVertices"] != self.coords.len()
        {
            return Err(INVALID.into());
        }
        let mut data = Vec::with_capacity(self.coords.len() * 8);
        for f in self.coords.iter().flatten() {
            data.extend(f.to_le_bytes());
        }
        store_blob(&dir.join(UV), &data)?;
        let mut images = Vec::new();
        for (idx, img) in self.images.iter().enumerate() {
            store_blob(&dir.join(format!("base-{idx}.data")), &img.data)?;
            images.push(img.meta.clone());
        }
        model["surface"] = json!({
            "uvSha256":sha(&data),"groups":self.groups,"images":images,
            "imageBytes":self.size.bytes,"pixels":self.size.pixels
        });
        Ok(())
    }
    pub(super) fn push_group(&mut self, group: Value) -> Result<()> {
        if self.groups.len() < MAX_GROUPS {
            self.groups.push(group)
        } else if !self.images.is_empty() {
            return Err("Use at most 96 textured sections per model.".into());
        }
        Ok(())
    }
}

fn coords(dir: &Path, surface: &Value, n: usize) -> Result<Vec<u8>> {
    if !(3..=VERTICES).contains(&n) {
        return Err(INVALID.into());
    }
    let size = n * 8;
    let raw = bounded(&plain_file(dir, UV)?, size)?;
    if raw.len() != size || surface["uvSha256"] != sha(&raw) {
        return Err(INVALID.into());
    }
    Ok(raw)
}

fn images<F>(dir: &Path, surface: &Value, mut accept: F) -> Result<usize>
where
    F: FnMut(usize, &str, &[u8]) -> Result<()>,
{
    let items = surface["images"]
        .as_array()
        .filter(|list| !list.is_empty() && list.len() <= MAX_IMAGES)
        .ok_or(INVALID)?;
    let mut budget = Budget::default();
    for (idx, img) in items.iter().enumerate() {
        let raw = bounded(&plain_file(dir, &format!("base-{idx}.data"))?, MAX_IMAGE)?;
        let mime = img["mime"].as_str().ok_or(INVALID)?;
        let (w, h) = budget.inspect(mime, &raw)?;
        if img["width"] != w
            || img["height"] != h
            || img["bytes"] != raw.len()
            || img["sha256"] != sha(&raw)
        {
            return Err(INVALID.into());
        }
        accept(idx, if mime == "image/png" { "png" } else { "jpg" }, &raw)?;
    }
    Ok(budget.bytes + budget.pixels * 4)
}
pub(super) fn payload(dir: &Path, model: &mut Value, n: usize) -> Result<()> {
    let Some(surface) = model.as_object_mut().ok_or(BAD)?.remove("surface") else {
        return Ok(());
    };
    if model["simplified"] == true {
        return Ok(());
    }
    let uv = coords(dir, &surface, n)?;
    let mut view = surface.clone();
    view["uv"] = Value::String(STANDARD.encode(uv));
    images(dir, &surface, |i, _, bytes| {
        view["images"][i]["data"] = Value::String(STANDARD.encode(bytes));
        Ok(())
    })?;
    model["appearance"] = view;
    Ok(())
}
pub(super) fn verify(dir: &Path, model: &Value) -> Result<()> {
    if model["textured"] == true {
        let surface = &model["surface"];
        let n = model["fullVertices"].as_u64().ok_or(BAD)? as usize;
        coords(dir, surface, n)?;
        images(dir, surface, |_, _, _| Ok(()))?;
    }
    Ok(())
}

pub(super) fn restore<F>(meta: &Value, n: usize, faces: usize, mut take: F) -> Result<Surface>
where
    F: FnMut(usize) -> Result<Vec<u8>>,
{
    let mut restored = Surface::default();
    if meta.is_null() {
        return Ok(restored);
    }
    allowed(meta, "uvSha256 groups images imageBytes pixels")?;
    let bytes = take(n * 8)?;
    if bytes.len() != n * 8 || sha(&bytes) != meta["uvSha256"] {
        return Err(INVALID.into());
    }
    for raw in bytes.chunks_exact(8) {
        let a = f32::from_le_bytes(raw[..4].try_into().unwrap());
        let b = f32::from_le_bytes(raw[4..].try_into().unwrap());
        if !a.is_finite() || !b.is_finite() || a.abs() > 1e6 || b.abs() > 1e6 {
            return Err(INVALID.into());
        }
        restored.coords.push([a, b]);
    }
    let images = meta["images"]
        .as_array()
        .filter(|items| !items.is_empty() && items.len() <= MAX_IMAGES)
        .ok_or(INVALID)?;
    for (i, img) in images.iter().enumerate() {
        let bytes = take(MAX_IMAGE)?;
        let slot = restored.attach(i, img["mime"].as_str().ok_or(INVALID)?, &bytes)?;
        if restored.images[slot].meta != *img {
            return Err(INVALID.into());
        }
    }
    if meta["imageBytes"] != restored.size.bytes || meta["pixels"] != restored.size.pixels {
        return Err(INVALID.into());
    }
    let groups = meta["groups"]
        .as_array()
        .filter(|items| !items.is_empty() && items.len() <= MAX_GROUPS)
        .ok_or(INVALID)?;
    let mut first = 0usize;
    for props in groups {
        allowed(
            props,
            "start count image wrapS wrapT metal roughness doubleSided",
        )?;
        let count = props["count"]
            .as_u64()
            .filter(|&n| n > 0 && n % 3 == 0 && n <= faces as u64 * 3)
            .ok_or(INVALID)? as usize;
        if props["start"] != first || !props["doubleSided"].is_boolean() {
            return Err(INVALID.into());
        }
        for k in ["metal", "roughness"] {
            if !props[k].as_f64().is_some_and(|v| (0.0..=1.0).contains(&v)) {
                return Err(INVALID.into());
            }
        }
        for k in ["wrapS", "wrapT"] {
            if !matches!(props[k].as_u64(), Some(10497 | 33071 | 33648)) {
                return Err(INVALID.into());
            }
        }
        if !props["image"].is_null()
            && !props["image"]
                .as_u64()
                .is_some_and(|i| i < images.len() as u64)
        {
            return Err(INVALID.into());
        }
        restored.push_group(props.clone())?;
        first += count;
    }
    if first != faces * 3 {
        return Err(INVALID.into());
    }
    Ok(restored)
}

pub(super) fn stage(dir: &Path, model: &Value, task: &Task, key: Uuid) -> Result<usize> {
    if model["textured"] != true {
        return Ok(0);
    }
    let surface = &model["surface"];
    let n = model["fullVertices"].as_u64().ok_or(BAD)? as usize;
    let uv = coords(dir, surface, n)?;
    let p = |ext: &str| task.dir.join(format!("asset-{key}.{ext}"));
    store_blob(&p("uv"), &uv)?;
    let cost = images(dir, surface, |index, ext, bytes| {
        super::super::checkpoint(task)?;
        store_blob(&p(&format!("{index}.{ext}")), bytes)
    })?;
    save(&task.dir, &format!("asset-{key}.surface.json"), surface)?;
    Ok(cost + uv.len())
}
