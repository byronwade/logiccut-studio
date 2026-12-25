//! OBJ geometry, vertex tints and split corner normals. The reader deliberately
//! ignores mtllib and image references rather than opening neighboring files.
use super::*;

fn index(value: &str, len: usize) -> Result<usize> {
    let number = value.parse::<i64>().map_err(|_| BAD)?;
    let idx = if number < 0 {
        len as i64 + number
    } else {
        number - 1
    };
    if idx < 0 || idx >= len as i64 {
        return Err(BAD.into());
    }
    Ok(idx as usize)
}
fn number(v: &str) -> Result<f32> {
    v.parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or(BAD.into())
}
pub(super) fn parse(bytes: &[u8]) -> Result<Mesh> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| BAD)?
        .trim_start_matches('\u{feff}');
    let mut model = Mesh::default();
    let mut normals = Vec::new();
    let mut ids = Vec::new();
    let mut original = Vec::new();
    let mut corners = HashMap::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        if line.len() > 1024 * 1024 {
            return Err(BAD.into());
        }
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("v") => {
                let rest = words.take(8).map(number).collect::<Result<Vec<_>>>()?;
                if rest.len() < 3 {
                    return Err(BAD.into());
                }
                let color = if rest.len() >= 6 {
                    let c = [rest[3], rest[4], rest[5]];
                    let mul = if c.iter().any(|n| *n > 1.) {
                        1. / 255.
                    } else {
                        1.
                    };
                    c.map(|s| srgb(s * mul))
                } else {
                    WHITE
                };
                original.push(model.point([rest[0], rest[1], rest[2]], EMPTY, color)?);
            }
            Some("vn") => {
                let mut value = || number(words.next().ok_or(BAD)?);
                if normals.len() >= VERTICES {
                    return Err(LARGE.into());
                }
                normals.push([value()?, value()?, value()?]);
            }
            Some("f") => {
                ids.clear();
                for corner in words {
                    if ids.len() >= 4096 {
                        return Err(BAD.into());
                    }
                    let mut pair = corner.split('/');
                    let raw = index(pair.next().ok_or(BAD)?, original.len())?;
                    let id = original[raw] as usize;
                    let _uv = pair.next();
                    let n = pair.next().filter(|s| !s.is_empty());
                    if pair.next().is_some() {
                        return Err(BAD.into());
                    }
                    let pt = if let Some(n) = n {
                        let normal = index(n, normals.len())?;
                        if let Some(&cached) = corners.get(&(id, normal)) {
                            cached
                        } else {
                            if corners.len() >= VERTICES {
                                return Err(LARGE.into());
                            }
                            let value = normals[normal];
                            let mapped = if model.n[id] == EMPTY || model.n[id] == value {
                                model.n[id] = value;
                                id as u32
                            } else {
                                model.point(model.p[id], value, model.c[id])?
                            };
                            corners.insert((id, normal), mapped);
                            mapped
                        }
                    } else {
                        id as u32
                    };
                    ids.push(pt);
                }
                model.polygon(&ids)?;
            }
            _ => (),
        }
    }
    Ok(model)
}
