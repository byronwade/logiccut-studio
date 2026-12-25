//! Strict, self-contained GLB 2.0 mesh loader. Buffer views may interleave
//! attributes. Transform the selected scene into model space and account for
//! mirrored nodes before baking geometry. No file, URL or extension loading.
use super::*;
use std::collections::HashSet;
const UNSUPPORTED: &str = "Export an uncompressed, embedded GLB 2.0 with triangle geometry.";
type Mat = [f32; 16];
const UNIT: Mat = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];
fn product(lhs: Mat, rhs: Mat) -> Mat {
    std::array::from_fn(|i| {
        (0..4)
            .map(|k| lhs[4 * k + i % 4] * rhs[4 * (i / 4) + k])
            .sum()
    })
}
fn vec<const N: usize>(v: &Value, default: [f32; N]) -> Result<[f32; N]> {
    if v.is_null() {
        return Ok(default);
    }
    let a = v.as_array().filter(|v| v.len() == N).ok_or(BAD)?;
    let mut out = default;
    for (i, v) in a.iter().enumerate() {
        let n = v.as_f64().ok_or(BAD)? as f32;
        if !n.is_finite() {
            return Err(BAD.into());
        }
        out[i] = n;
    }
    Ok(out)
}
fn transform(node: &Value) -> Result<Mat> {
    if !node["matrix"].is_null() {
        return vec(&node["matrix"], UNIT);
    }
    let [x, y, z, w] = vec(&node["rotation"], [0., 0., 0., 1.])?;
    if (x * x + y * y + z * z + w * w - 1.).abs() > 0.002 {
        return Err(BAD.into());
    }
    let [a, b, c] = vec(&node["scale"], WHITE)?;
    let [u, v, h] = vec(&node["translation"], EMPTY)?;
    Ok([
        a * (1. - 2. * (y * y + z * z)),
        a * 2. * (x * y + z * w),
        a * 2. * (x * z - y * w),
        0.,
        b * 2. * (x * y - z * w),
        b * (1. - 2. * (x * x + z * z)),
        b * 2. * (y * z + x * w),
        0.,
        c * 2. * (x * z + y * w),
        c * 2. * (y * z - x * w),
        c * (1. - 2. * (x * x + y * y)),
        0.,
        u,
        v,
        h,
        1.,
    ])
}
fn usize_at(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or(BAD.into())
}
fn optional(v: &Value, default: usize) -> Result<usize> {
    if v.is_null() {
        Ok(default)
    } else {
        usize_at(v)
    }
}
fn lookup<'a>(root: &'a Value, key: &str, index: usize) -> Result<&'a Value> {
    root[key]
        .as_array()
        .and_then(|a| a.get(index))
        .filter(|v| v.is_object())
        .ok_or(BAD.into())
}

struct Access<'a> {
    src: &'a [u8],
    width: usize,
    stride: usize,
    n: usize,
    dim: usize,
    kind: usize,
    normalized: bool,
}
impl<'a> Access<'a> {
    fn new(doc: &Value, bin: &'a [u8], reference: &Value) -> Result<Self> {
        let a = lookup(doc, "accessors", usize_at(reference)?)?;
        if a.get("sparse").is_some() {
            return Err(UNSUPPORTED.into());
        }
        let view = lookup(doc, "bufferViews", usize_at(&a["bufferView"])?)?;
        if view["buffer"] != 0 || !view["extensions"]["EXT_meshopt_compression"].is_null() {
            return Err(UNSUPPORTED.into());
        }
        let kind = usize_at(&a["componentType"])?;
        let width = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(BAD.into()),
        };
        let dim = match a["type"].as_str() {
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("SCALAR") => 1,
            _ => return Err(BAD.into()),
        };
        let n = usize_at(&a["count"])?;
        let stride = optional(&view["byteStride"], width * dim)?;
        if stride < width * dim || stride > 252 || n == 0 || n > 3 * FACES {
            return Err(BAD.into());
        }
        let offset = optional(&view["byteOffset"], 0)?;
        let stop = offset
            .checked_add(usize_at(&view["byteLength"])?)
            .ok_or(BAD)?;
        let start = offset
            .checked_add(optional(&a["byteOffset"], 0)?)
            .ok_or(BAD)?;
        let src = bin.get(start..stop).ok_or(BAD)?;
        if (n - 1) * stride + width * dim > src.len() {
            return Err(BAD.into());
        }
        Ok(Self {
            src,
            width,
            stride,
            n,
            dim,
            kind,
            normalized: a["normalized"] == true,
        })
    }
    fn value(&self, i: usize, j: usize) -> f32 {
        let data = &self.src[i * self.stride + j * self.width..];
        let (f, range) = match self.kind {
            5120 => (data[0] as i8 as f32, 127.),
            5121 => (data[0] as f32, 255.),
            5122 => (i16::from_le_bytes([data[0], data[1]]) as f32, 32767.),
            5123 => (u16::from_le_bytes([data[0], data[1]]) as f32, 65535.),
            5125 => (u32::from_le_bytes(data[..4].try_into().unwrap()) as f32, 1.),
            _ => (f32::from_le_bytes(data[..4].try_into().unwrap()), 1.),
        };
        if self.normalized {
            (f / range).max(-1.)
        } else {
            f
        }
    }
    fn point(&self, i: usize) -> Point {
        std::array::from_fn(|j| self.value(i, j))
    }
}

struct Scene<'a> {
    doc: &'a Value,
    bin: &'a [u8],
    model: Mesh,
    visited: HashSet<usize>,
    remaining_indices: usize,
}
impl Scene<'_> {
    fn node(&mut self, id: usize, parent: Mat, depth: usize) -> Result<()> {
        if depth > 96 || self.visited.len() >= 8192 || !self.visited.insert(id) {
            return Err(BAD.into());
        }
        let node = lookup(self.doc, "nodes", id)?;
        let m = product(parent, transform(node)?);
        if let Some(i) = node.get("mesh") {
            self.include(usize_at(i)?, m)?
        }
        if let Some(children) = node.get("children") {
            for child in children.as_array().ok_or(BAD)? {
                self.node(usize_at(child)?, m, depth + 1)?;
            }
        }
        Ok(())
    }
    fn include(&mut self, id: usize, m: Mat) -> Result<()> {
        let obj = lookup(self.doc, "meshes", id)?;
        let a = [m[0], m[1], m[2]];
        let b = [m[4], m[5], m[6]];
        let c = [m[8], m[9], m[10]];
        let (u, v, w) = (cross(b, c), cross(c, a), cross(a, b));
        let det = dot(a, u);
        if !det.is_finite() || det.abs() < 1.0e-18 {
            return Err(BAD.into());
        }
        for part in obj["primitives"].as_array().ok_or(BAD)? {
            if !part["extensions"]["KHR_draco_mesh_compression"].is_null() {
                return Err(UNSUPPORTED.into());
            }
            let material = if let Some(v) = part.get("material") {
                let data = lookup(self.doc, "materials", usize_at(v)?)?;
                vec(&data["pbrMetallicRoughness"]["baseColorFactor"], [1.; 4])?
            } else {
                [1.; 4]
            };
            let attributes = &part["attributes"];
            let pos = Access::new(self.doc, self.bin, &attributes["POSITION"])?;
            if pos.dim != 3 || pos.n > VERTICES - self.model.p.len() {
                return Err(LARGE.into());
            }
            let attr = |key: &str| {
                attributes
                    .get(key)
                    .map(|v| Access::new(self.doc, self.bin, v))
                    .transpose()
            };
            let normal = attr("NORMAL")?;
            let color = attr("COLOR_0")?;
            if normal.as_ref().is_some_and(|a| a.n != pos.n || a.dim != 3)
                || color.as_ref().is_some_and(|a| a.n != pos.n || a.dim < 3)
            {
                return Err(BAD.into());
            }
            let base = self.model.p.len() as u32;
            let start_face = self.model.t.len() * 3;
            for i in 0..pos.n {
                let [x, y, z] = pos.point(i);
                let p = std::array::from_fn(|k| a[k] * x + b[k] * y + c[k] * z + m[12 + k]);
                let n = normal.as_ref().map_or(EMPTY, |reader| {
                    let [x, y, z] = reader.point(i);
                    std::array::from_fn(|k| (u[k] * x + v[k] * y + w[k] * z) / det)
                });
                let raw = color.as_ref().map_or(WHITE, |a| a.point(i));
                self.model
                    .point(p, n, std::array::from_fn(|k| raw[k] * material[k]))?;
            }
            let ids = part
                .get("indices")
                .map(|v| Access::new(self.doc, self.bin, v))
                .transpose()?;
            if ids.as_ref().is_some_and(|a| {
                a.dim != 1 || a.normalized || !matches!(a.kind, 5121 | 5123 | 5125)
            }) {
                return Err(BAD.into());
            }
            let n = ids.as_ref().map_or(pos.n, |i| i.n);
            // Repeated instances can reference the same long index array.
            // Count all supplied indices, even those forming zero-area faces.
            self.remaining_indices = self.remaining_indices.checked_sub(n).ok_or(LARGE)?;
            let index = |i: usize| -> Result<u32> {
                let id = ids.as_ref().map_or(i, |a| a.value(i, 0) as usize);
                if id >= pos.n {
                    return Err(BAD.into());
                }
                Ok(base + id as u32)
            };
            let mut tri = |i, j, k| {
                if det < 0. {
                    self.model.tri(index(i)?, index(k)?, index(j)?)
                } else {
                    self.model.tri(index(i)?, index(j)?, index(k)?)
                }
            };
            match optional(&part["mode"], 4)? {
                0 => (),
                4 if n % 3 == 0 => {
                    for i in (0..n).step_by(3) {
                        tri(i, i + 1, i + 2)?
                    }
                }
                5 => {
                    for i in 2..n {
                        if i % 2 == 0 {
                            tri(i - 2, i - 1, i)?
                        } else {
                            tri(i - 1, i - 2, i)?
                        }
                    }
                }
                6 => {
                    for i in 2..n {
                        tri(0, i - 1, i)?
                    }
                }
                _ => return Err(UNSUPPORTED.into()),
            }
            self.surface(part, base as usize, pos.n, start_face)?;
        }
        Ok(())
    }
}
impl Scene<'_> {
    fn surface(&mut self, part: &Value, base: usize, n: usize, first: usize) -> Result<()> {
        let count = self.model.t.len() * 3 - first;
        let material = match part.get("material") {
            Some(v) => lookup(self.doc, "materials", usize_at(v)?)?,
            None => &Value::Null,
        };
        let pbr = &material["pbrMetallicRoughness"];
        let factor = |v: &Value| -> Result<f64> {
            if v.is_null() {
                return Ok(1.);
            }
            v.as_f64()
                .filter(|v| (0.0..=1.0).contains(v))
                .ok_or(BAD.into())
        };
        let surface = &mut self.model.surface;
        let mut group = json!({"start":first,"count":count,"image":Value::Null,"wrapS":10497,"wrapT":10497,
                             "metal":factor(&pbr["metallicFactor"])?,"roughness":factor(&pbr["roughnessFactor"])?,
                             "doubleSided":material["doubleSided"]==true});
        if let Some(info) = pbr.get("baseColorTexture").filter(|_| count > 0) {
            let texture = lookup(self.doc, "textures", usize_at(&info["index"])?)?;
            let source = usize_at(&texture["source"])?;
            let img = lookup(self.doc, "images", source)?;
            let view = lookup(self.doc, "bufferViews", usize_at(&img["bufferView"])?)?;
            if view["buffer"] != 0 || view.get("byteStride").is_some() {
                return Err(BAD.into());
            }
            let start = optional(&view["byteOffset"], 0)?;
            let end = start
                .checked_add(usize_at(&view["byteLength"])?)
                .ok_or(BAD)?;
            let bytes = self.bin.get(start..end).ok_or(BAD)?;
            let slot = surface.attach(source, img["mimeType"].as_str().ok_or(BAD)?, bytes)?;
            group["image"] = json!(slot);
            if let Some(id) = texture.get("sampler") {
                let sampler = lookup(self.doc, "samplers", usize_at(id)?)?;
                for key in ["wrapS", "wrapT"] {
                    let wrap = optional(&sampler[key], 10497)?;
                    if !matches!(wrap, 10497 | 33071 | 33648) {
                        return Err(BAD.into());
                    }
                    group[key] = json!(wrap);
                }
            }
            let transform = &info["extensions"]["KHR_texture_transform"];
            let channel = optional(&transform["texCoord"], optional(&info["texCoord"], 0)?)?;
            if channel > 15 {
                return Err(UNSUPPORTED.into());
            }
            let attr = format!("TEXCOORD_{channel}");
            let reader = Access::new(self.doc, self.bin, &part["attributes"][attr.as_str()])?;
            if reader.dim != 2 || reader.n != n {
                return Err(BAD.into());
            }
            let [sx, sy] = vec(&transform["scale"], [1., 1.])?;
            let [ox, oy] = vec(&transform["offset"], [0., 0.])?;
            let (s, c) = (transform["rotation"].as_f64().unwrap_or(0.) as f32).sin_cos();
            surface.coords.resize(base, [0., 0.]);
            for i in 0..n {
                let u = reader.value(i, 0) * sx;
                let v = reader.value(i, 1) * sy;
                let uv = [c * u - s * v + ox, s * u + c * v + oy];
                if uv.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
                    return Err(BAD.into());
                }
                surface.coords.push(uv);
            }
        } else if !surface.coords.is_empty() {
            surface.coords.resize(base + n, [0., 0.]);
        }
        if count > 0 {
            surface.push_group(group)?;
        }
        Ok(())
    }
}
pub(super) fn parse(bytes: &[u8]) -> Result<Mesh> {
    if bytes.len() < 28 || &bytes[..8] != b"glTF\x02\0\0\0" {
        return Err(UNSUPPORTED.into());
    }
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    if word(8) != bytes.len() || &bytes[16..20] != b"JSON" || word(12) > 8 * 1024 * 1024 {
        return Err(BAD.into());
    }
    let pos = 20 + word(12);
    if pos + 8 > bytes.len() || &bytes[pos + 4..pos + 8] != b"BIN\0" {
        return Err(UNSUPPORTED.into());
    }
    let doc: Value = serde_json::from_slice(&bytes[20..pos]).map_err(|_| BAD)?;
    let bin = bytes
        .get(pos + 8..)
        .filter(|s| s.len() == word(pos))
        .ok_or(BAD)?;
    if !doc["buffers"].as_array().is_some_and(|a| a.len() == 1)
        || doc["buffers"][0].get("uri").is_some()
        || doc["images"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v.get("uri").is_some()))
        || doc["asset"]["version"] != "2.0"
    {
        return Err(UNSUPPORTED.into());
    }
    let n = usize_at(&doc["buffers"][0]["byteLength"])?;
    let mut scene = Scene {
        doc: &doc,
        bin: bin.get(..n).ok_or(BAD)?,
        model: Mesh::default(),
        visited: HashSet::new(),
        remaining_indices: 3 * FACES,
    };
    if doc.get("scenes").is_some() {
        let root = lookup(&doc, "scenes", optional(&doc["scene"], 0)?)?;
        for v in root["nodes"].as_array().ok_or(BAD)? {
            scene.node(usize_at(v)?, UNIT, 0)?;
        }
    } else if let Some(nodes) = doc["nodes"].as_array() {
        let mut children = HashSet::new();
        for node in nodes {
            if let Some(kids) = node["children"].as_array() {
                for v in kids {
                    children.insert(usize_at(v)?);
                }
            }
        }
        for i in 0..nodes.len() {
            if !children.contains(&i) {
                scene.node(i, UNIT, 0)?;
            }
        }
        if scene.visited.len() != nodes.len() {
            return Err(BAD.into());
        }
    } else {
        for i in 0..doc["meshes"].as_array().ok_or(BAD)?.len() {
            scene.include(i, UNIT)?;
        }
    }
    Ok(scene.model)
}
