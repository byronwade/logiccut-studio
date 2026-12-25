//! Collect a project with everything it needs into one folder that works anywhere, and check it again later.
use crate::{
    disk, ff, flag, list, local_path, names, number, only_keys,
    probe::{self, extension, listed, Progress, IMAGE},
    project::{Project, Source, FORMAT},
    render, round, text, threads, trim, Result,
};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

const ARCHIVE: &str = "logiccut.archive/1";
const PROOF_HEIGHT: u32 = 270;
/// Cuts closer than this share one file.
const GAP: f64 = 5.;

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn ffmpeg_version() -> String {
    let out = ff::command("ffmpeg").arg("-version").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    out.split_whitespace().nth(2).unwrap_or("unknown").to_owned()
}

/// Drop where things were on this PC, and anything that only made sense while it was open.
fn portable(v: &Value) -> Value {
    const PRIVATE: &[&str] = &["grant", "path", "url", "secret", "token", "thumb", "peaks", "offline", "poster"];
    match v {
        Value::Object(o) => o.iter().filter(|(k, _)| !PRIVATE.contains(&k.to_lowercase().as_str())).map(|(k, v)| (k.clone(), portable(v))).collect::<Map<_, _>>().into(),
        Value::Array(a) => a.iter().map(portable).collect(),
        v => v.clone(),
    }
}

/// Copy, read the copy back, and make sure the source stayed still. Returns the hash.
fn copy_checked(from: &Path, to: &Path) -> Result<String> {
    let fail = |e: std::io::Error| format!("Cannot copy {}: {e}", from.display());
    let before = disk::stamp(from).map_err(fail)?;
    let hash = disk::copy_new(from, to).map_err(fail)?;
    if disk::stamp(from).map_err(fail)? != before {
        return Err(format!("{} changed during the copy. Wait until it is finished and try again.", from.display()));
    }
    if disk::hash_file(to).map_err(fail)? != hash {
        return Err(format!("The copy of {} does not match. Check the destination drive.", from.display()));
    }
    Ok(hash)
}

/// One stored file and the span of the original it holds.
struct Stored {
    file: String,
    span: Option<(f64, f64, trim::Cut)>,
}

struct Builder<'a> {
    root: &'a Path,
    threads: usize,
    entries: Vec<Value>,
    count: usize,
}

impl Builder<'_> {
    fn name(&mut self, folder: &str, source: &Path) -> String {
        self.count += 1;
        let stem = names::safe(&source.file_stem().unwrap_or_default().to_string_lossy());
        let ext = names::safe(&extension(source));
        let dot = if ext.is_empty() { "" } else { "." };
        format!("{folder}/{:04}-{}{dot}{ext}", self.count, names::shorten(&stem, 60))
    }

    fn whole(&mut self, folder: &str, source: &Path, role: &str, note: Option<String>) -> Result<String> {
        let file = self.name(folder, source);
        let hash = copy_checked(source, &self.root.join(&file))?;
        let bytes = fs::metadata(source).map_err(|e| e.to_string())?.len();
        self.entries.push(json!({"file": file, "role": role, "bytes": bytes, "sha256": hash, "trimmed": false,
            "original": {"name": source.file_name().unwrap().to_string_lossy(), "bytes": bytes, "sha256": hash}, "kept_whole_because": note}));
        Ok(file)
    }

    fn media(&mut self, source: &Path, uses: &[(f64, f64)], handles: Option<f64>) -> Result<Vec<Stored>> {
        let Some(handles) = handles.filter(|_| !listed(&extension(source), IMAGE)) else {
            return Ok(vec![Stored { file: self.whole("media", source, "media", None)?, span: None }]);
        };
        match self.pieces(source, uses, handles) {
            Ok(found) => Ok(found),
            // Anything that cannot be cut without doubt is kept whole.
            Err(why) => Ok(vec![Stored { file: self.whole("media", source, "media", Some(why))?, span: None }]),
        }
    }

    fn pieces(&mut self, source: &Path, uses: &[(f64, f64)], handles: f64) -> Result<Vec<Stored>> {
        let info = probe::read(source)?;
        if uses.is_empty() {
            return Err("No clip uses it".into());
        }
        if let Some(why) = trim::obstacle(source, &info) {
            return Err(why);
        }
        let mut wide: Vec<(f64, f64)> = uses.iter().map(|u| ((u.0 - handles).max(0.), (u.1 + handles).min(info.duration))).collect();
        wide.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut spans: Vec<(f64, f64)> = Vec::new();
        for (from, to) in wide {
            match spans.last_mut() {
                Some(last) if from <= last.1 + GAP => last.1 = last.1.max(to),
                _ => spans.push((from, to)),
            }
        }
        if spans.iter().map(|s| s.1 - s.0 + 2.).sum::<f64>() > info.duration * 0.9 {
            return Err("Nearly all of it is used".into());
        }
        let keys = trim::keyframes(source, &info)?;
        let before = disk::stamp(source).map_err(|e| e.to_string())?;
        let mut made = Vec::new();
        let undo = |made: &[Stored], e: String| {
            made.iter().for_each(|s: &Stored| { let _ = fs::remove_file(self.root.join(&s.file)); });
            e
        };
        for (from, to) in spans {
            self.count += 1;
            let stem = names::safe(&source.file_stem().unwrap_or_default().to_string_lossy());
            let file = format!("media/{:04}-{}.{}", self.count, names::shorten(&stem, 60), extension(source));
            match trim::cut(source, &info, &keys, (from, to), &self.root.join(&file), self.threads) {
                Ok(cut) => made.push(Stored { file, span: Some((from, to, cut)) }),
                Err(e) => {
                    let _ = fs::remove_file(self.root.join(&file));
                    return Err(undo(&made, e));
                }
            }
        }
        let read = |p: &Path| disk::hash_file(p).map_err(|e| format!("Cannot read {}: {e}", p.display()));
        let original = read(source)?;
        if disk::stamp(source).map_err(|e| e.to_string())? != before {
            return Err(undo(&made, "It changed while it was being read".into()));
        }
        for s in &made {
            let path = self.root.join(&s.file);
            let (from, to, cut) = s.span.as_ref().unwrap();
            self.entries.push(json!({"file": s.file, "role": "media", "bytes": fs::metadata(&path).map_err(|e| e.to_string())?.len(), "sha256": read(&path)?,
                "trimmed": true, "holds": {"from": round(*from), "to": round(*to), "starts_at": cut.shift, "duration": round(cut.duration)}, "start_timecode": cut.timecode,
                "original": {"name": source.file_name().unwrap().to_string_lossy(), "bytes": before.bytes, "sha256": original, "duration": round(info.duration)}}));
        }
        Ok(made)
    }

    /// Copy a LUT, font or caption, or everything in a folder such as an image sequence.
    fn extra(&mut self, source: &Path, role: &str) -> Result<String> {
        if source.is_file() {
            return self.whole("files", source, role, None);
        }
        self.count += 1;
        let top = format!("files/{:04}-{}", self.count, names::shorten(&names::safe(&source.file_name().unwrap_or_default().to_string_lossy()), 60));
        let mut folders = vec![source.to_path_buf()];
        while let Some(folder) = folders.pop() {
            let inside = |p: &Path| format!("{top}/{}", slashes(p.strip_prefix(source).unwrap())).trim_end_matches('/').to_owned();
            fs::create_dir_all(self.root.join(inside(&folder))).map_err(|e| e.to_string())?;
            for entry in fs::read_dir(&folder).map_err(|e| format!("Cannot read {}: {e}", folder.display()))? {
                let entry = entry.map_err(|e| e.to_string())?;
                let kind = entry.file_type().map_err(|e| e.to_string())?;
                if kind.is_dir() {
                    folders.push(entry.path());
                } else if kind.is_file() {
                    let file = inside(&entry.path());
                    let hash = copy_checked(&entry.path(), &self.root.join(&file))?;
                    let bytes = entry.metadata().map_err(|e| e.to_string())?.len();
                    self.entries.push(json!({"file": file, "role": role, "bytes": bytes, "sha256": hash, "trimmed": false,
                        "original": {"name": entry.file_name().to_string_lossy(), "bytes": bytes, "sha256": hash}}));
                } else {
                    return Err(format!("{} is a link. Replace it with the real file.", entry.path().display()));
                }
            }
        }
        Ok(top)
    }
}

fn size(path: &Path) -> u64 {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => fs::read_dir(path).into_iter().flatten().flatten().map(|e| size(&e.path())).sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn pretty(v: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(v).unwrap_or_default()
}

/// Point a movie at its stored files. Trimmed pieces move each clip's start, and one source may become several.
fn rewrite(p: &Project, stored: &BTreeMap<&Path, &[Stored]>, files: &BTreeMap<String, String>, projects: &BTreeMap<String, String>, root: &Path) -> Result<Value> {
    let mut movie = portable(&p.movie);
    let mut paths = Map::new();
    let mut extra_assets = Vec::new();
    // Where each piece of each asset went: asset id, first second, last second, new id, shift.
    let mut moves: Vec<(String, f64, f64, String, f64)> = Vec::new();
    let mut ids: BTreeSet<String> = p.assets().iter().filter_map(|a| a["id"].as_str().map(str::to_owned)).collect();
    for asset in movie["assets"].as_array_mut().unwrap() {
        let id = asset["id"].as_str().unwrap().to_owned();
        let source = match p.paths.get(&id) {
            Some(Source::Project(_)) => {
                paths.insert(id.clone(), json!(projects[&id]));
                continue;
            }
            Some(Source::File(f)) => f,
            None => continue,
        };
        let Some(pieces) = stored.get(source.as_path()) else { continue };
        let template = asset.clone();
        for (n, piece) in pieces.iter().enumerate() {
            let mut new = id.clone();
            if n > 0 {
                let mut k = n + 1;
                loop {
                    new = format!("{}-{k}", &id[..id.len().min(88)]);
                    if ids.insert(new.clone()) {
                        break;
                    }
                    k += 1;
                }
            }
            paths.insert(new.clone(), json!(piece.file));
            let Some((from, to, cut)) = &piece.span else { continue };
            moves.push((id.clone(), *from, *to, new.clone(), cut.shift));
            let mut made = template.clone();
            made["id"] = json!(new);
            made["duration"] = json!(cut.duration);
            for (key, value) in [("frames", json!(cut.frames)), ("timecode", json!(cut.timecode)), ("size", json!(size(&root.join(&piece.file))))] {
                if made.get(key).is_some() && !value.is_null() {
                    made[key] = value;
                }
            }
            // Studio tells a changed file by its size and time, and lines Matroska sound up by its start.
            if made.get("modified").is_some() {
                let time = disk::stamp(&root.join(&piece.file)).map_err(|e| e.to_string())?.modified;
                made["modified"] = json!(time.to_string());
            }
            for (row, now) in made["audio"].as_array_mut().into_iter().flatten().zip(&cut.sound) {
                for (key, value) in [("start", now.start), ("duration", now.duration.unwrap_or(cut.duration))] {
                    if row.get(key).is_some() {
                        row[key] = json!(value);
                    }
                }
            }
            if n == 0 { *asset = made } else { extra_assets.push(made) }
        }
    }
    movie["assets"].as_array_mut().unwrap().extend(extra_assets);
    for u in p.uses()? {
        let clip = &mut movie["clips"][u.clip];
        // The piece holding the clip. A clip that runs past the end of its source stops where the source did.
        if let Some((_, _, _, id, shift)) = moves.iter().find(|m| m.0 == u.asset && u.from >= m.1 - 1e-6 && u.from <= m.2 + 1e-6) {
            clip["asset"] = json!(id);
            let now = (u.from - shift).max(0.);
            clip["src"] = json!(now);
            // Studio finds when a frame was recorded by adding this to its place in the file.
            if let Some(offset) = clip["recordOffset"].as_f64() {
                clip["recordOffset"] = json!(offset + u.from - now);
            }
        } else if moves.iter().any(|m| m.0 == u.asset) {
            return Err(format!("Clip {} starts after the end of its media", u.clip + 1));
        }
    }
    let files: Vec<Value> = p.extras.iter().filter_map(|e| Some(json!({"id": e.id, "role": e.role, "path": files.get(&e.id)?}))).collect();
    Ok(json!({"format": FORMAT, "movie": movie, "paths": paths, "files": files}))
}

pub fn make(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["project", "destination", "name", "trim", "handles", "allow_missing", "proof", "threads"])?;
    let clock = Instant::now();
    let project = Project::load(&config["project"])?;
    let destination = local_path(&config["destination"])?;
    let destination = std::path::absolute(&destination).map_err(|e| e.to_string())?;
    let threads = threads(config)?;
    let handles = number(config, "handles", 1., 0., 600.)?;
    let handles = flag(config, "trim", false)?.then_some(handles);
    let proof = flag(config, "proof", true)?;
    let missing = project.missing();
    if !missing.is_empty() && !flag(config, "allow_missing", false)? {
        let names: Vec<String> = missing.iter().take(5).map(|m| m["name"].as_str().or(m["id"].as_str()).unwrap_or("?").to_owned()).collect();
        let more = if missing.len() > 5 { format!(" and {} more", missing.len() - 5) } else { String::new() };
        return Err(format!("Reconnect the missing files first: {}{more}. Nothing was archived.", names.join(", ")));
    }
    let family = project.family();

    // Every source once, with all the parts any project uses.
    let mut sources: BTreeMap<PathBuf, Vec<(f64, f64)>> = BTreeMap::new();
    let mut spelled: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for p in &family {
        let uses = p.uses()?;
        for (id, s) in &p.paths {
            let Source::File(file) = s else { continue };
            let Some(real) = disk::real(file) else { continue };
            spelled.insert(file.clone(), real.clone());
            sources.entry(real).or_default().extend(uses.iter().filter(|u| u.asset == *id).map(|u| (u.from, u.to)));
        }
    }
    fs::create_dir_all(&destination).map_err(|e| format!("Cannot create the destination: {e}"))?;
    let inside = disk::real(&destination).ok_or("Cannot open the destination")?;
    if family.iter().flat_map(|p| &p.extras).any(|e| e.path.is_dir() && disk::real(&e.path).is_some_and(|f| inside.starts_with(f))) {
        return Err("The destination cannot be inside a folder the project uses".into());
    }
    let extras: u64 = family.iter().flat_map(|p| &p.extras).map(|e| size(&e.path)).sum();
    if handles.is_none() {
        disk::need_space(&destination, sources.keys().map(|s| size(s)).sum::<u64>() + extras)?;
    }
    let wanted = names::safe(text(config, "name")?.unwrap_or(project.title()));
    let wanted = names::shorten(if wanted.is_empty() { "Project" } else { &wanted }, 80);
    let free = |n: u32| destination.join(if n == 1 { wanted.to_owned() } else { format!("{wanted} {n}") });
    // Built under another name, so a stopped job never looks like a finished archive.
    let part = (1..10000).map(|n| destination.join(format!("{wanted}.logiccut-part{n}"))).find(|p| fs::create_dir(p).is_ok())
        .ok_or("Cannot create a new folder in the destination")?;
    let mut progress = Progress::new(output);
    let built = (|| -> Result<Value> {
        for d in ["media", "files"] {
            fs::create_dir(part.join(d)).map_err(|e| e.to_string())?;
        }
        let mut b = Builder { root: &part, threads, entries: vec![], count: 0 };
        let (total, mut done) = (sources.len().max(1) as f64, 0.);
        let mut kept: BTreeMap<PathBuf, Vec<Stored>> = BTreeMap::new();
        for (real, uses) in &sources {
            progress.say(0.6 * done / total, "Copying media");
            kept.insert(real.clone(), b.media(&disk::plain(real), uses, handles)?);
            done += 1.;
        }
        // Projects may spell the same file differently, so look each spelling up.
        let stored: BTreeMap<&Path, &[Stored]> = spelled.iter().map(|(spelling, real)| (spelling.as_path(), kept[real].as_slice())).collect();
        let place = |i: usize| if i == 0 { "project.json".to_owned() } else { format!("project-{:02}.json", i + 1) };
        let mut copied: BTreeMap<PathBuf, String> = BTreeMap::new();
        for (i, p) in family.iter().enumerate() {
            let mut files = BTreeMap::new();
            for e in &p.extras {
                let Some(real) = disk::real(&e.path) else { continue };
                if !copied.contains_key(&real) {
                    let file = b.extra(&disk::plain(&real), &e.role)?;
                    copied.insert(real.clone(), file);
                }
                files.insert(e.id.clone(), copied[&real].clone());
            }
            let nested = p.paths.iter().filter_map(|(id, s)| {
                let Source::Project(child) = s else { return None };
                let at = family.iter().position(|f| std::ptr::eq(*f, &**child) || (f.file.is_some() && f.file == child.file))?;
                Some((id.clone(), place(at)))
            }).collect();
            let bytes = pretty(&rewrite(p, &stored, &files, &nested, &part)?);
            disk::write_new(&part.join(place(i)), &bytes).map_err(|e| format!("Cannot write the archive: {e}"))?;
            let hash = disk::hash_file(&part.join(place(i))).map_err(|e| e.to_string())?;
            b.entries.push(json!({"file": place(i), "role": "project", "bytes": bytes.len(), "sha256": hash, "trimmed": false, "original": null}));
        }
        let shown = if proof && missing.is_empty() {
            // The same movie from the originals and from the archive. Anything but an exact match fails.
            let before = render::render(&project, output, "original", PROOF_HEIGHT, threads, &mut |at| progress.say(0.6 + 0.2 * at, "Rendering the original"))?;
            let copy = Project::load(&json!(part.join("project.json")))?;
            let after = render::render(&copy, output, "archive", PROOF_HEIGHT, threads, &mut |at| progress.say(0.8 + 0.19 * at, "Rendering the archive"))?;
            let _ = (fs::remove_file(&before.file), fs::remove_file(&after.file));
            if (&before.video, &before.audio) != (&after.video, &after.audio) {
                return Err("The archive did not play back exactly like the project, so it was discarded. Try again without trimming.".into());
            }
            let mut v = after.describe();
            v["ffmpeg"] = json!(ffmpeg_version());
            v
        } else {
            Value::Null
        };
        let manifest = json!({"format": ARCHIVE, "title": project.title(), "trimmed": handles.is_some(), "handles": handles, "files": b.entries,
            "missing": missing.iter().map(|m| json!({"project": m["project"], "id": m["id"], "name": m["name"]})).collect::<Vec<_>>(), "reference_render": shown});
        let sums: String = b.entries.iter().map(|e| format!("{}  {}\n", e["sha256"].as_str().unwrap(), e["file"].as_str().unwrap())).collect();
        disk::write_new(&part.join("manifest.sha256"), sums.as_bytes()).and_then(|_| disk::write_new(&part.join("manifest.json"), &pretty(&manifest)))
            .map_err(|e| format!("Cannot write the archive: {e}"))?;
        Ok(manifest)
    })();
    let manifest = match built {
        Ok(m) => m,
        Err(e) => {
            // This folder was made by this job and holds only copies.
            let _ = fs::remove_dir_all(&part);
            return Err(e);
        }
    };
    let mut n = 1;
    let folder = loop {
        let to = free(n);
        match disk::rename_new(&part, &to) {
            Ok(()) => break to,
            Err(_) if to.exists() && n < 10000 => n += 1,
            Err(e) => return Err(format!("The archive is finished but could not be named: {e}. It is in {}", part.display())),
        }
    };
    progress.say(1., "Done");
    let files = manifest["files"].as_array().unwrap();
    let sum = |f: &dyn Fn(&Value) -> u64| files.iter().map(f).sum::<u64>();
    let original: BTreeMap<&str, u64> = files.iter().filter_map(|f| Some((f["original"]["sha256"].as_str()?, f["original"]["bytes"].as_u64()?))).collect();
    let whole: Vec<Value> = files.iter().filter(|f| f["kept_whole_because"].is_string()).map(|f| json!({"file": f["original"]["name"], "reason": f["kept_whole_because"]})).collect();
    Ok(json!({"preset": "archive-make", "complete": missing.is_empty(), "archive": folder, "projects": family.len(),
        "files": files.len(), "bytes": sum(&|f| f["bytes"].as_u64().unwrap_or(0)), "original_bytes": original.values().sum::<u64>(),
        "trimmed_files": files.iter().filter(|f| f["trimmed"] == true).count(), "kept_whole": whole, "missing": missing,
        "reference_render": manifest["reference_render"], "seconds": round(clock.elapsed().as_secs_f64()), "original_preserved": true}))
}

pub fn verify(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["archive", "proof", "threads"])?;
    let clock = Instant::now();
    let root = local_path(&config["archive"])?;
    let proof = flag(config, "proof", true)?;
    let threads = threads(config)?;
    let bytes = fs::read(root.join("manifest.json")).map_err(|_| "Select a finished archive folder. It has a manifest.json inside.")?;
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|_| "The archive list is damaged")?;
    if manifest["format"] != ARCHIVE {
        return Err("This is not a Studio archive".into());
    }
    let mut progress = Progress::new(output);
    let mut problems: Vec<Value> = Vec::new();
    let mut expected: BTreeSet<String> = ["manifest.json", "manifest.sha256"].map(String::from).into();
    let files = list(&manifest, "files")?;
    let mut checked = 0;
    for (i, f) in files.iter().enumerate() {
        progress.say(0.6 * i as f64 / files.len() as f64, "Checking files");
        let name = f["file"].as_str().ok_or("The archive list is damaged")?;
        if name.split('/').any(|p| p.is_empty() || p == ".." || p.contains([':', '\\'])) {
            return Err("The archive list points outside the archive".into());
        }
        expected.insert(name.to_lowercase());
        let problem = match disk::hash_file(&root.join(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some("missing"),
            Err(_) => Some("unreadable"),
            Ok(h) if f["sha256"] != h.as_str() => Some("changed"),
            Ok(_) => None,
        };
        match problem {
            Some(p) => problems.push(json!({"file": name, "problem": p})),
            None => checked += 1,
        }
    }
    let mut extra = Vec::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for e in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = slashes(e.path().strip_prefix(&root).unwrap());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(e.path());
            } else if !expected.contains(&name.to_lowercase()) {
                extra.push(name);
            }
        }
    }
    let mut render = json!({"status": "not run"});
    match Project::load(&json!(root.join("project.json"))) {
        Err(e) => problems.push(json!({"file": "project.json", "problem": e})),
        Ok(p) => {
            // Every path has to stay inside the archive, or it only works on the PC that made it.
            let outside = p.family().iter().flat_map(|p| p.paths.values().filter_map(|s| match s { Source::File(f) => Some(f), _ => None }).chain(p.extras.iter().map(|e| &e.path)))
                .any(|f| !f.starts_with(&root));
            if outside {
                problems.push(json!({"file": "project.json", "problem": "points outside the archive"}));
            }
            let known = manifest["missing"].as_array().map_or(0, Vec::len);
            if p.missing().len() > known {
                problems.push(json!({"file": "project.json", "problem": "uses files that are not here"}));
            }
            let want = &manifest["reference_render"];
            if proof && problems.is_empty() && want.is_object() {
                let made = render::render(&p, output, "check", want["height"].as_u64().unwrap_or(PROOF_HEIGHT as u64) as u32, threads, &mut |at| progress.say(0.6 + 0.4 * at, "Rendering"))?;
                let _ = fs::remove_file(&made.file);
                let same = want["video_sha256"] == made.video.as_str() && want["audio_sha256"] == made.audio.as_str();
                let version = ffmpeg_version();
                let other = want["ffmpeg"] != version.as_str();
                render = json!({"status": if same { "same" } else if other { "different, but this PC has another FFmpeg" } else { "different" },
                    "picture_same": want["video_sha256"] == made.video.as_str(), "sound_same": want["audio_sha256"] == made.audio.as_str(), "not_included": made.left_out});
                if !same && !other {
                    problems.push(json!({"file": null, "problem": "The movie no longer renders the same"}));
                }
            }
        }
    }
    progress.say(1., "Done");
    Ok(json!({"preset": "archive-verify", "complete": problems.is_empty() && manifest["missing"].as_array().is_none_or(Vec::is_empty), "archive": root,
        "title": manifest["title"], "files_checked": checked, "problems": problems, "unexpected_files": extra, "missing_when_made": manifest["missing"],
        "render": render, "seconds": round(clock.elapsed().as_secs_f64())}))
}
