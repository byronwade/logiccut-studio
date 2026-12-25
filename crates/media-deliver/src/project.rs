//! A project list: one movie, where its media is, and everything else it needs. Projects may use other projects.
use crate::{local_path, media_file, only_keys, probe::Ratio, Result};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Component, Path, PathBuf},
    rc::Rc,
};

pub const FORMAT: &str = "logiccut.project/1";
const MOVIE: &str = "logiccut.movie/1";
const LARGEST: u64 = 48 << 20;
const DEEPEST: usize = 8;
/// More than a year of frames at any rate. Larger numbers are damage.
const LONGEST: u64 = 10_000_000_000;

pub enum Source {
    File(PathBuf),
    Project(Rc<Project>),
}

/// A LUT, font, caption file, or a whole folder such as an image sequence.
pub struct Extra {
    pub id: String,
    pub role: String,
    pub path: PathBuf,
}

pub struct Project {
    /// The project file it was read from, if any.
    pub file: Option<PathBuf>,
    pub movie: Value,
    pub paths: BTreeMap<String, Source>,
    pub extras: Vec<Extra>,
    /// Levels of projects from here down, counting this one.
    depth: usize,
}

/// Project files being read, and those already read. One file is read once, however often it is used.
#[derive(Default)]
struct Reading {
    open: Vec<PathBuf>,
    done: HashMap<PathBuf, Rc<Project>>,
}

/// The part of a file one clip uses, in seconds from the start of that file.
pub struct Use {
    pub asset: String,
    pub clip: usize,
    pub from: f64,
    pub to: f64,
}

fn good_id(id: &str) -> bool {
    (1..=96).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A path in a project file may be relative, but can never lead out of that file's folder.
fn place(value: &Value, base: Option<&Path>) -> Result<PathBuf> {
    let text = value.as_str().ok_or("Every path in a project must be text")?;
    let relative = !text.is_empty() && !text.contains(':') && Path::new(&text.replace('\\', "/")).components().all(|c| matches!(c, Component::Normal(_)));
    match base {
        Some(base) if relative => Ok(base.join(text)),
        _ => local_path(value).map_err(|e| format!("{e}: {text}")),
    }
}

impl Project {
    /// From settings: a project written out in full, or the path of a project file.
    pub fn load(value: &Value) -> Result<Rc<Project>> {
        Self::open(value, None, &mut Reading::default())
    }

    fn open(value: &Value, base: Option<&Path>, reading: &mut Reading) -> Result<Rc<Project>> {
        let deep = "These projects are nested too deeply";
        if reading.open.len() >= DEEPEST {
            return Err(deep.into());
        }
        if value.is_object() {
            reading.open.push(PathBuf::new());
            let p = Self::read(value, base, None, reading);
            reading.open.pop();
            return p.map(Rc::new);
        }
        let path = if base.is_some() { place(value, base)? } else { media_file(value).map_err(|_| "Select an existing project file")? };
        if let Some(p) = reading.done.get(&path) {
            return if reading.open.len() + p.depth > DEEPEST { Err(deep.into()) } else { Ok(p.clone()) };
        }
        let real = path.canonicalize().map_err(|_| format!("A project is missing: {}", path.display()))?;
        if reading.open.contains(&real) {
            return Err(format!("{} uses itself through another project", path.display()));
        }
        if real.metadata().map_or(0, |m| m.len()) > LARGEST {
            return Err("This project file is too large".into());
        }
        let bytes = std::fs::read(&real).map_err(|e| format!("Cannot read the project: {e}"))?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| format!("{} is not a Studio project list", path.display()))?;
        reading.open.push(real);
        let p = Self::read(&v, path.parent(), Some(path.clone()), reading);
        reading.open.pop();
        let p = Rc::new(p.map_err(|e| if e.contains(&*path.to_string_lossy()) { e } else { format!("{}: {e}", path.display()) })?);
        reading.done.insert(path, p.clone());
        Ok(p)
    }

    fn read(v: &Value, base: Option<&Path>, file: Option<PathBuf>, reading: &mut Reading) -> Result<Project> {
        only_keys(v, &["format", "movie", "paths", "files"])?;
        if v["format"] != FORMAT || v["movie"]["format"] != MOVIE {
            return Err(format!("Choose a project list with format {FORMAT} and a movie with format {MOVIE}"));
        }
        let movie = v["movie"].clone();
        for key in ["assets", "clips", "tracks"] {
            if !movie[key].is_array() {
                return Err(format!("The movie has no list of {key}"));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for a in movie["assets"].as_array().unwrap() {
            let id = a["id"].as_str().filter(|i| good_id(i)).ok_or("Every media item needs a simple id")?;
            if !seen.insert(id) {
                return Err(format!("Two media items share the id {id}"));
            }
        }
        for (i, c) in movie["clips"].as_array().unwrap().iter().enumerate() {
            if ["at", "n"].iter().any(|k| c[*k].as_u64().is_some_and(|n| n > LONGEST)) {
                return Err(format!("Clip {} has unusable timing", i + 1));
            }
        }
        let empty = Map::new();
        let (mut paths, mut depth) = (BTreeMap::new(), 1);
        for (id, value) in v["paths"].as_object().unwrap_or(&empty) {
            if !seen.contains(id.as_str()) {
                return Err(format!("There is a path for {id}, but the movie has no such media"));
            }
            let nested = value.is_object() || value.as_str().is_some_and(|p| p.to_lowercase().ends_with(".json"));
            paths.insert(id.clone(), if nested && (value.is_object() || place(value, base)?.is_file()) {
                let p = Self::open(value, base, reading)?;
                depth = depth.max(p.depth + 1);
                Source::Project(p)
            } else {
                Source::File(place(value, base)?)
            });
        }
        let mut extras = Vec::new();
        for f in crate::list(v, "files")? {
            only_keys(f, &["id", "role", "path"])?;
            let id = f["id"].as_str().filter(|i| good_id(i)).ok_or("Every project file needs a simple id")?;
            extras.push(Extra { id: id.into(), role: f["role"].as_str().unwrap_or("other").into(), path: place(&f["path"], base)? });
        }
        let p = Project { file, movie, paths, extras, depth };
        p.uses()?;
        Ok(p)
    }

    pub fn rate(&self) -> Result<Ratio> {
        let r = &self.movie["rate"];
        r.as_str().map(str::to_owned).or_else(|| Some(r.as_i64()?.to_string())).and_then(|t| Ratio::read(&t))
            .filter(|r| (1. ..=240.).contains(&r.value())).ok_or_else(|| "The movie has no usable frame rate".into())
    }

    pub fn title(&self) -> &str {
        self.movie["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("Untitled")
    }

    pub fn clips(&self) -> &[Value] {
        self.movie["clips"].as_array().unwrap()
    }
    pub fn assets(&self) -> &[Value] {
        self.movie["assets"].as_array().unwrap()
    }

    /// What each clip reads from its media. Hidden and muted clips count, since they may be turned on again.
    pub fn uses(&self) -> Result<Vec<Use>> {
        let rate = self.rate()?.value();
        let mut found = Vec::new();
        for (i, c) in self.clips().iter().enumerate() {
            let Some(asset) = c["asset"].as_str() else { continue };
            let from = c.get("src").map_or(Some(0.), Value::as_f64);
            let speed = c.get("speed").map_or(Some(1.), Value::as_f64);
            let (Some(n), Some(_), Some(from), Some(speed)) = (c["n"].as_u64(), c["at"].as_u64(), from, speed) else {
                return Err(format!("Clip {} has unusable timing", i + 1));
            };
            if !self.assets().iter().any(|a| a["id"] == asset) {
                return Err(format!("Clip {} uses media the movie does not list", i + 1));
            }
            if n == 0 || from < 0. || !(0. ..=100.).contains(&speed) {
                return Err(format!("Clip {} has unusable timing", i + 1));
            }
            found.push(Use { asset: asset.into(), clip: i, from, to: from + n as f64 * speed / rate });
        }
        Ok(found)
    }

    /// This project and everything nested in it, once each.
    pub fn family(&self) -> Vec<&Project> {
        let mut all: Vec<&Project> = vec![self];
        let mut i = 0;
        while i < all.len() {
            let project = all[i];
            for s in project.paths.values() {
                if let Source::Project(p) = s {
                    if p.file.is_none() || !all.iter().any(|a| a.file == p.file) {
                        all.push(p);
                    }
                }
            }
            i += 1;
        }
        all
    }

    /// Everything that is not where this project says it is.
    pub fn missing(&self) -> Vec<Value> {
        let mut gone = Vec::new();
        for p in self.family() {
            let mut add = |id: &str, name: &Value, path: Option<&Path>| {
                gone.push(json!({"project": p.title(), "id": id, "name": name, "path": path}));
            };
            for a in p.assets() {
                let id = a["id"].as_str().unwrap();
                match p.paths.get(id) {
                    None => add(id, &a["name"], None),
                    Some(Source::File(f)) if !f.is_file() => add(id, &a["name"], Some(f)),
                    _ => {}
                }
            }
            for e in p.extras.iter().filter(|e| !e.path.exists()) {
                add(&e.id, &Value::from(e.role.as_str()), Some(&e.path));
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_stay_inside() {
        let base = std::env::temp_dir();
        for bad in ["../x", "a/../../x", "/x", "C:x", "\\\\server\\x", "a/./../x", ""] {
            assert!(place(&json!(bad), Some(&base)).is_err(), "{bad}");
        }
        assert_eq!(place(&json!("media/x.mp4"), Some(&base)).unwrap(), base.join("media/x.mp4"));
        assert!(place(&json!("media/x.mp4"), None).is_err());
    }
}
