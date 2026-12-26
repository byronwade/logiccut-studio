//! Bounded Stanford PLY reader, including the image-to-depth grid written by
//! Studio. Extra attributes are consumed according to the header.
use super::*;

enum Body<'a> {
    Text(std::str::SplitWhitespace<'a>),
    Bytes(&'a [u8], bool),
}
#[derive(Clone, Copy)]
enum Scalar {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    F64,
}
use Scalar::*;
impl Scalar {
    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "uchar" | "uint8" => U8,
            "char" | "int8" => I8,
            "ushort" | "uint16" => U16,
            "short" | "int16" => I16,
            "uint" | "uint32" => U32,
            "int" | "int32" => I32,
            "float" | "float32" => F32,
            "double" | "float64" => F64,
            _ => return Err(BAD.into()),
        })
    }
    fn color(self, f: f64) -> f32 {
        let scale = match self {
            U8 => 255.,
            U16 => 65535.,
            _ if f > 1. => 255.,
            _ => 1.,
        };
        srgb((f / scale) as f32)
    }
}
fn next<const N: usize>(buf: &mut &[u8], be: bool) -> Result<[u8; N]> {
    let mut chunk: [u8; N] = buf.get(..N).ok_or(BAD)?.try_into().map_err(|_| BAD)?;
    *buf = &buf[N..];
    if be {
        chunk.reverse();
    }
    Ok(chunk)
}
impl Body<'_> {
    fn number(&mut self, s: Scalar) -> Result<f64> {
        let n: f64 = match self {
            Self::Text(tokens) => tokens.next().ok_or(BAD)?.parse().map_err(|_| BAD)?,
            Self::Bytes(bytes, big) => match s {
                U8 => u8::from_le_bytes(next(bytes, *big)?) as f64,
                I8 => i8::from_le_bytes(next(bytes, *big)?) as f64,
                U16 => u16::from_le_bytes(next(bytes, *big)?) as f64,
                I16 => i16::from_le_bytes(next(bytes, *big)?) as f64,
                U32 => u32::from_le_bytes(next(bytes, *big)?) as f64,
                I32 => i32::from_le_bytes(next(bytes, *big)?) as f64,
                F32 => f32::from_le_bytes(next(bytes, *big)?) as f64,
                F64 => f64::from_le_bytes(next(bytes, *big)?),
            },
        };
        if !n.is_finite() {
            return Err(BAD.into());
        }
        Ok(n)
    }
    fn count(&mut self, s: Scalar, max: u32) -> Result<u32> {
        let n = self.number(s)?;
        if n < 0. || n > max as f64 || n.fract() != 0. {
            return Err(BAD.into());
        }
        Ok(n as u32)
    }
}

struct Element<'a> {
    kind: &'a str,
    n: usize,
    attrs: Vec<(&'a str, Scalar, Option<Scalar>)>,
}
pub(super) fn parse(bytes: &[u8]) -> Result<Mesh> {
    let mut header = Vec::new();
    let mut start = 0;
    for line in bytes[..bytes.len().min(64 * 1024)].split_inclusive(|&b| b == 10) {
        let s = std::str::from_utf8(line).map_err(|_| BAD)?.trim();
        start += line.len();
        if s == "end_header" {
            break;
        }
        header.push(s);
    }
    let Some(prefix) = bytes.get(..start) else {
        return Err(BAD.into());
    };
    if header.first() != Some(&"ply")
        || !(prefix.ends_with(b"end_header\n") || prefix.ends_with(b"end_header\r\n"))
    {
        return Err(BAD.into());
    }
    let mut elements: Vec<Element<'_>> = Vec::new();
    let mut format = None;
    let mut vertex = false;
    for line in header.iter().skip(1) {
        let tokens: Vec<_> = line.split_whitespace().collect();
        match tokens.as_slice() {
            [] | ["comment", ..] | ["obj_info", ..] => (),
            ["format", value, "1.0"] if format.is_none() => format = Some(*value),
            ["element", kind, count] => {
                let n = count.parse::<usize>().map_err(|_| BAD)?;
                if elements.len() >= 32 || n > FACES {
                    return Err(LARGE.into());
                }
                if *kind == "vertex" {
                    if n > VERTICES {
                        return Err(LARGE.into());
                    }
                    if vertex {
                        return Err(BAD.into());
                    }
                    vertex = true;
                }
                elements.push(Element {
                    kind,
                    n,
                    attrs: Vec::new(),
                });
            }
            ["property", ..] => {
                let props = &mut elements.last_mut().ok_or(BAD)?.attrs;
                if props.len() >= 128 {
                    return Err(BAD.into());
                }
                props.push(match tokens.as_slice() {
                    ["property", "list", len, s, name] => {
                        (*name, Scalar::parse(s)?, Some(Scalar::parse(len)?))
                    }
                    ["property", s, name] => (*name, Scalar::parse(s)?, None),
                    _ => return Err(BAD.into()),
                });
            }
            _ => return Err(BAD.into()),
        }
    }
    let data = &bytes[start..];
    let mut src = match format {
        Some("ascii") => Body::Text(
            std::str::from_utf8(data)
                .map_err(|_| BAD)?
                .split_whitespace(),
        ),
        Some("binary_little_endian") => Body::Bytes(data, false),
        Some("binary_big_endian") => Body::Bytes(data, true),
        _ => return Err(BAD.into()),
    };
    let mut result = Mesh::default();
    let mut ids = Vec::new();
    for block in elements {
        if block.attrs.is_empty() {
            return Err(BAD.into());
        }
        for _ in 0..block.n {
            let (mut p, mut normal, mut color) = ([f32::NAN; 3], EMPTY, WHITE);
            ids.clear();
            for &(name, t, len) in &block.attrs {
                if let Some(kind) = len {
                    let count = src.count(kind, 4096)?;
                    if block.kind == "face" && matches!(name, "vertex_indices" | "vertex_index") {
                        for _ in 0..count {
                            ids.push(src.count(t, VERTICES as u32)?);
                        }
                    } else {
                        for _ in 0..count {
                            src.number(t)?;
                        }
                    }
                } else {
                    let raw = src.number(t)?;
                    let value = raw as f32;
                    if block.kind == "vertex" {
                        match name {
                            "x" => p[0] = value,
                            "y" => p[1] = value,
                            "z" => p[2] = value,
                            "nx" => normal[0] = value,
                            "ny" => normal[1] = value,
                            "nz" => normal[2] = value,
                            "r" | "red" | "diffuse_red" => color[0] = t.color(raw),
                            "g" | "green" | "diffuse_green" => color[1] = t.color(raw),
                            "b" | "blue" | "diffuse_blue" => color[2] = t.color(raw),
                            _ => (),
                        }
                    }
                }
            }
            match block.kind {
                "vertex" => {
                    result.point(p, normal, color)?;
                }
                "face" => result.polygon(&ids)?,
                _ => (),
            }
        }
    }
    Ok(result)
}
