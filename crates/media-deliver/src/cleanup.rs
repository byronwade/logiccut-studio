//! Find copies, unused media and old cache files, show what would move, and move it somewhere it can come back from.
//! Nothing here deletes, replaces or copies a file. A move is one rename on the same drive, so it is either done or not.
use crate::{
    deliver, disk::{self, Stamp}, flag, list, local_path, media_file, names, number, only_keys,
    probe::{extension, listed, Progress, AUDIO, IMAGE, VIDEO},
    project::{Project, Source},
    round, text, Result,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

const JOURNAL: &str = "moves.jsonl";
const HOLDING: &str = "LogicCut holding";
const NOTE: &str = "Studio moved these files here during a cleanup. Nothing was deleted.\r\n\
To put them back, open the cleanup in Studio and choose Restore. moves.jsonl lists where each file came from.\r\n";
/// Cameras expect these folders to stay as they are.
const CARDS: &[&str] = &["dcim", "private", "bdmv", "avchd", "contents", "clip", "xdroot"];
const CARD: &str = "part of a camera card folder";
const ARCHIVED: &str = "part of a finished project archive";
const DELIVERED: &str = "a finished delivery";
const LOST: &str = "it has the name of a file a project is missing, so it may be that file after a move. Relink it first";
const PROJECTS: &str = "json lcmovie prproj drp xml fcpxml otio edl aep blend veg kdenlive";

struct Found {
    path: PathBuf,
    /// The one true spelling, lower case, for comparing.
    key: PathBuf,
    stamp: Stamp,
    /// Why it has to stay, whatever else is true of it.
    guard: Option<&'static str>,
    online: bool,
}

fn key(path: &Path) -> PathBuf {
    disk::real(path).unwrap_or_else(|| path.to_path_buf()).to_string_lossy().to_lowercase().into()
}

fn is_media(path: &Path) -> bool {
    let e = extension(path);
    listed(&e, VIDEO) || listed(&e, AUDIO) || listed(&e, IMAGE)
}

/// Why everything below this folder belongs together.
fn guard(folder: &Path) -> Option<&'static str> {
    if folder.file_name().is_some_and(|n| CARDS.contains(&n.to_string_lossy().to_lowercase().as_str())) {
        Some(CARD)
    } else {
        ["manifest.json", "manifest.sha256"].iter().all(|n| folder.join(n).is_file()).then_some(ARCHIVED)
    }
}

/// A folder to search: how people spell it, and its one true spelling.
struct Top {
    shown: PathBuf,
    real: PathBuf,
}

/// Every regular file below a folder. Links are never followed and holding folders are never searched.
fn walk(top: &Top, files: &mut Vec<Found>, skipped: &mut Vec<Value>) {
    if top.real.ancestors().any(|f| f.join(JOURNAL).is_file()) {
        return skipped.push(json!({"path": top.shown, "reason": "It is inside a cleanup folder"}));
    }
    // The search may start inside a card or an archive.
    let mut folders = vec![(top.shown.clone(), key(&top.real), top.real.ancestors().find_map(guard))];
    while let Some((folder, place, held)) = folders.pop() {
        if folder.join(JOURNAL).is_file() {
            continue;
        }
        let entries = match fs::read_dir(&folder) {
            Ok(e) => e,
            Err(e) => {
                skipped.push(json!({"path": folder, "reason": format!("Cannot read this folder: {e}")}));
                continue;
            }
        };
        for entry in entries.flatten() {
            let (Ok(kind), path) = (entry.file_type(), entry.path()) else { continue };
            let key = place.join(entry.file_name().to_string_lossy().to_lowercase());
            if path.to_str().is_none() {
                skipped.push(json!({"path": path.to_string_lossy(), "reason": "Its name holds a broken character, so it was left alone"}));
            } else if kind.is_symlink() {
                skipped.push(json!({"path": path, "reason": "Link"}));
            } else if kind.is_dir() {
                let held = held.or_else(|| guard(&path));
                folders.push((path, key, held));
            } else if let Ok(meta) = entry.metadata() {
                files.push(Found { key, path, stamp: disk::stamp_of(&meta), guard: held, online: disk::online_only(&meta) });
            }
        }
    }
}

/// The first and last parts, which settles most files that only happen to be the same size.
fn ends(path: &Path, bytes: u64) -> std::io::Result<Vec<u8>> {
    const PART: u64 = 64 << 10;
    let (mut f, mut out) = (File::open(path)?, Vec::new());
    Read::by_ref(&mut f).take(PART).read_to_end(&mut out)?;
    if bytes > PART {
        f.seek(SeekFrom::Start(bytes.saturating_sub(PART).max(PART)))?;
        f.take(PART).read_to_end(&mut out)?;
    }
    Ok(out)
}

/// The same edit under another name: titles and ids do not count, media and timing do.
fn sequence(p: &Project, known: &mut HashMap<*const Project, String>) -> String {
    if let Some(s) = known.get(&(p as *const _)) {
        return s.clone();
    }
    let tracks: Vec<&Value> = p.movie["tracks"].as_array().unwrap().iter().collect();
    let number = |id: &Value| tracks.iter().position(|t| t["id"] == *id);
    let strip = |v: &Value| {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            ["id", "name", "color", "label", "link", "group"].iter().for_each(|k| { o.remove(*k); });
        }
        v
    };
    let mut clips: Vec<String> = p.clips().iter().map(|c| {
        let mut v = strip(c);
        v["track"] = json!(number(&c["track"]));
        if let Some(id) = c["asset"].as_str() {
            v["asset"] = match p.paths.get(id) {
                Some(Source::File(f)) => json!(key(f)),
                Some(Source::Project(n)) => json!(sequence(n, known)),
                None => json!(id),
            };
        }
        v.to_string()
    }).collect();
    clips.sort_unstable();
    let whole = json!([p.movie["rate"], p.movie["width"], p.movie["height"], tracks.iter().map(|t| strip(t)).collect::<Vec<_>>(), clips]);
    let short = disk::hex(Sha256::new_with_prefix(whole.to_string()));
    known.insert(p, short.clone());
    short
}

struct Need {
    /// Every file any project uses, with the title of one that does.
    files: HashMap<PathBuf, String>,
    folders: Vec<PathBuf>,
    /// The same files by their number on the drive, so another name for one counts too.
    same: HashSet<(u64, u64)>,
}

impl Need {
    fn by(&self, f: &Found) -> Option<&str> {
        self.files.get(&f.key).map(String::as_str)
            .or_else(|| self.folders.iter().any(|d| f.key.starts_with(d)).then_some("a project"))
    }
}

struct Move<'a> {
    file: &'a Found,
    kind: &'static str,
    reason: String,
    twin: Option<&'a Found>,
    hash: Option<String>,
}

fn stem(p: &Path) -> String {
    let base = Path::new(p.file_stem().unwrap_or_default());
    // Both clip.xmp and clip.mp4.xmp belong to clip.mp4.
    let base = if !is_media(p) && is_media(base) { Path::new(base.file_stem().unwrap_or_default()) } else { base };
    base.to_string_lossy().to_lowercase()
}

/// Which numbered run of pictures a file belongs to, such as shot_0001.png.
fn run_of(p: &Path) -> Option<(PathBuf, String)> {
    let ext = extension(p);
    let name = p.file_stem()?.to_string_lossy().to_lowercase();
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (listed(&ext, IMAGE) && base.len() < name.len()).then(|| (p.parent().unwrap_or(p).to_path_buf(), format!("{base}#.{ext}")))
}

fn facts(f: &Found) -> Value {
    json!({"path": f.path, "bytes": f.stamp.bytes, "modified": f.stamp.modified})
}

pub fn plan(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["folders", "projects", "caches", "cache_days", "keep", "duplicates", "unused", "min_age_minutes"])?;
    let clock = Instant::now();
    let mut progress = Progress::new(output);
    let folder = |v: &Value| -> Result<Top> {
        let p = local_path(v)?;
        if !p.is_dir() {
            return Err(format!("This folder does not exist: {}", p.display()));
        }
        if p.parent().is_none() {
            return Err("Choose a folder, not a whole drive".into());
        }
        let real = disk::real(&p).ok_or("Cannot open the folder")?;
        // A mapped drive keeps its letter, since other jobs do not accept network names.
        let plain = disk::plain(&real);
        let shown = if plain.to_str().is_none_or(|t| t.starts_with(r"\\")) { p } else { plain };
        Ok(Top { shown, real })
    };
    let folders = list(config, "folders")?.iter().map(folder).collect::<Result<Vec<_>>>()?;
    let caches = list(config, "caches")?.iter().map(folder).collect::<Result<Vec<_>>>()?;
    if folders.is_empty() && caches.is_empty() {
        return Err("Choose at least one folder to look in".into());
    }
    let days = number(config, "cache_days", 30., 0., 3650.)?;
    let age = number(config, "min_age_minutes", 60., 0., 1e6)?;
    let (duplicates, unused) = (flag(config, "duplicates", true)?, flag(config, "unused", true)?);

    // What is needed. A project that cannot be read stops everything, since its media would look unused.
    let mut need = Need { files: HashMap::new(), folders: vec![], same: HashSet::new() };
    let (mut missing, mut project_files, mut edits) = (Vec::new(), Vec::new(), BTreeMap::<String, Vec<Value>>::new());
    let given = list(config, "projects")?;
    for value in given {
        let project = Project::load(value)?;
        missing.extend(project.missing());
        for p in project.family() {
            let title = p.title().to_owned();
            if let Some(f) = &p.file {
                need.files.insert(key(f), title.clone());
                project_files.push(json!({"path": f, "sha256": disk::hash_file(f).map_err(|e| e.to_string())?}));
            }
            let files = p.paths.values().filter_map(|s| match s { Source::File(f) => Some(f), _ => None });
            let files: Vec<_> = files.collect();
            if let Some(f) = files.iter().find(|f| extension(f) == "json" && !f.is_file()) {
                return Err(format!("{title} uses another project that is missing: {}. Put it back first, or the media it uses would look unused.", f.display()));
            }
            for f in files.into_iter().chain(p.extras.iter().map(|e| &e.path)) {
                if f.is_dir() {
                    need.folders.push(key(f));
                } else {
                    need.files.insert(key(f), title.clone());
                    need.same.extend(disk::identity(f).ok().filter(|i| i.1 > 1).map(|i| i.0));
                }
            }
        }
        edits.entry(sequence(&project, &mut HashMap::new())).or_default().push(json!({"title": project.title(), "project": project.file}));
    }
    for v in list(config, "keep")? {
        let p = local_path(v)?;
        if p.is_dir() { need.folders.push(key(&p)) } else { need.files.insert(key(&p), "you chose to keep it".into()); }
    }

    let (mut files, mut skipped) = (Vec::new(), Vec::new());
    for f in folders.iter().chain(&caches) {
        walk(f, &mut files, &mut skipped);
    }
    // Folders may overlap.
    files.sort_by(|a, b| a.key.cmp(&b.key));
    files.dedup_by(|a, b| a.key == b.key);
    // What this app left beside its own work: lists of finished deliveries, and notes on proxies.
    let (mut delivered, mut proxies) = (HashSet::new(), Vec::new());
    for f in files.iter().filter(|f| extension(&f.path) == "json" && f.stamp.bytes < 1 << 20 && !f.online) {
        let Some(v) = read_json(&f.path) else { continue };
        if v["format"] == deliver::LIST {
            let made = v["files"].as_array().into_iter().flatten().filter_map(|m| m["file"].as_str());
            delivered.extend(made.map(|n| f.key.with_file_name(n.to_lowercase())).chain([f.key.clone()]));
        } else if v["preset"] == "proxy-make" && f.path.file_name().is_some_and(|n| n == "receipt.json") {
            proxies.push((f.key.clone(), v));
        }
    }
    // A file that was moved by hand looks unused until it is relinked.
    let gone: HashSet<String> = missing.iter().filter_map(|m| m["path"].as_str().or(m["name"].as_str()))
        .filter_map(|p| Some(Path::new(p).file_name()?.to_string_lossy().to_lowercase())).collect();
    for f in files.iter_mut().filter(|f| f.guard.is_none()) {
        if delivered.contains(&f.key) {
            f.guard = Some(DELIVERED);
        } else if f.path.file_name().is_some_and(|n| gone.contains(&n.to_string_lossy().to_lowercase())) {
            f.guard = Some(LOST);
        }
    }
    let now = disk::now();
    let old = |f: &Found, minutes: f64| now.saturating_sub(f.stamp.modified) as f64 / 6e10 >= minutes;
    let cached_in: Vec<PathBuf> = caches.iter().map(|c| key(&c.real)).collect();
    let cached = |f: &Found| cached_in.iter().any(|c| f.key.starts_with(c));
    let mut kept: Vec<Value> = Vec::new();
    // Repeated frames are normal in a rendered image sequence, and taking one out breaks it.
    let mut runs: HashMap<(PathBuf, String), (usize, bool)> = HashMap::new();
    for f in &files {
        if let Some(r) = run_of(&f.path) {
            let e = runs.entry(r).or_default();
            *e = (e.0 + 1, e.1 || need.by(f).is_some());
        }
    }
    let run = |f: &Found| run_of(&f.path).and_then(|r| runs.get(&r)).copied().filter(|r| r.0 >= 5 || r.1);
    let mut moves: BTreeMap<PathBuf, Move> = BTreeMap::new();

    // Cache files: proxies whose original has changed, copies that never finished, and old files in folders named as caches.
    // These come first, so nothing that has to stay is taken for a copy, and no copy is kept in favor of one that goes.
    progress.say(0., "Checking caches");
    let mut stay: HashSet<PathBuf> = HashSet::new();
    for (place, v) in &proxies {
        let (Some(name), Some(source)) = (v["proxy"]["file"].as_str().filter(|n| !n.contains(['/', '\\', ':'])), v["source"]["path"].as_str()) else { continue };
        let beside = place.with_file_name(name.to_lowercase());
        let Some(proxy) = files.binary_search_by(|x| x.key.cmp(&beside)).ok().map(|i| &files[i]) else { continue };
        let reason = match disk::stamp(source.as_ref()) {
            Err(_) => {
                kept.push(json!({"path": proxy.path, "bytes": proxy.stamp.bytes, "reason": "a proxy whose original is missing, so it may be the only copy"}));
                // The note beside it is what tells the next cleanup the same.
                stay.extend([proxy.key.clone(), place.clone()]);
                continue;
            }
            Ok(s) if v["source"]["bytes"] == s.bytes && v["source"]["modified_ms"].as_i64() == Some(s.modified / 1_000_000) => {
                if need.files.contains_key(&key(source.as_ref())) {
                    kept.push(json!({"path": proxy.path, "bytes": proxy.stamp.bytes, "reason": "an up to date proxy of a file a project uses"}));
                    stay.extend([proxy.key.clone(), place.clone()]);
                }
                continue;
            }
            Ok(_) => "A proxy made from an older version of its original",
        };
        if need.by(proxy).is_none() && proxy.guard.is_none() && old(proxy, age) && v["proxy"]["bytes"] == proxy.stamp.bytes {
            moves.insert(proxy.key.clone(), Move { file: proxy, kind: "stale cache", reason: reason.into(), twin: None, hash: None });
        }
    }
    for f in &files {
        let name = f.path.file_name().unwrap_or_default().to_string_lossy();
        if moves.contains_key(&f.key) || stay.contains(&f.key) || f.guard.is_some() || need.by(f).is_some() || !old(f, age) {
            continue;
        }
        if name.contains(".logiccut-part") {
            moves.insert(f.key.clone(), Move { file: f, kind: "stale cache", reason: "A copy or export that never finished".into(), twin: None, hash: None });
        } else if cached(f) && old(f, days * 1440.) && !listed(&extension(&f.path), PROJECTS) {
            moves.insert(f.key.clone(), Move { file: f, kind: "stale cache", reason: format!("Not changed for {days:.0} days in a folder you named as a cache"), twin: None, hash: None });
        }
    }

    // Copies: same size, then the same ends, then the same content.
    let mut hashed = 0u64;
    if duplicates {
        let mut sizes: HashMap<u64, Vec<&Found>> = HashMap::new();
        for f in files.iter().filter(|f| f.stamp.bytes > 0 && is_media(&f.path) && !moves.contains_key(&f.key)) {
            if f.online {
                skipped.push(json!({"path": f.path, "reason": "Only stored online, so it was not read"}));
            } else {
                sizes.entry(f.stamp.bytes).or_default().push(f);
            }
        }
        let mut likely: Vec<Vec<&Found>> = Vec::new();
        for (bytes, group) in sizes.into_iter().filter(|g| g.1.len() > 1) {
            let mut by: HashMap<Vec<u8>, Vec<&Found>> = HashMap::new();
            for f in group {
                match ends(&f.path, bytes) {
                    Ok(e) => by.entry(e).or_default().push(f),
                    Err(e) => skipped.push(json!({"path": f.path, "reason": format!("Cannot be read: {e}")})),
                }
            }
            likely.extend(by.into_values().filter(|g| g.len() > 1));
        }
        likely.sort_by(|a, b| a[0].key.cmp(&b[0].key));
        let total = likely.iter().map(|g| g.len()).sum::<usize>().max(1) as f64;
        let mut done = 0.;
        for group in likely {
            let mut same: BTreeMap<String, Vec<&Found>> = BTreeMap::new();
            let mut names: HashMap<(u64, u64), &Found> = HashMap::new();
            for f in group {
                progress.say(0.9 * done / total, "Comparing files");
                done += 1.;
                // Two names for one file on the drive take no extra space.
                if let Ok((id, 2..)) = disk::identity(&f.path) {
                    if let Some(first) = names.get(&id) {
                        kept.push(json!({"path": f.path, "bytes": f.stamp.bytes, "reason": "another name for the same file, so moving it frees nothing", "same_as": first.path}));
                        continue;
                    }
                    names.insert(id, f);
                }
                match disk::hash_file(&f.path) {
                    Ok(h) => same.entry(h).or_default().push(f),
                    Err(e) => skipped.push(json!({"path": f.path, "reason": format!("Cannot be read: {e}")})),
                }
                hashed += f.stamp.bytes;
            }
            for (hash, mut group) in same.into_iter().filter(|g| g.1.len() > 1) {
                // Keep the one a project uses, then one that has to stay, then the oldest, then the shortest path.
                group.sort_by_key(|f| (need.by(f).is_none(), f.guard.is_none(), !stay.contains(&f.key), cached(f), f.stamp.modified, f.path.as_os_str().len(), f.key.clone()));
                let first = group[0];
                for f in group[1..].iter().filter(|f| !stay.contains(&f.key)) {
                    let linked = disk::identity(&f.path).is_ok_and(|i| need.same.contains(&i.0));
                    let why = if let Some(by) = need.by(f) {
                        Some(format!("a copy that {by} also uses. Relink it to the other copy first"))
                    } else if linked {
                        Some("another name for a file a project uses".into())
                    } else if let Some(why) = f.guard {
                        Some(why.into())
                    } else if run(f).is_some() {
                        Some("part of an image sequence".into())
                    } else if !old(f, age) {
                        Some("changed too recently".into())
                    } else {
                        None
                    };
                    if let Some(why) = why {
                        kept.push(json!({"path": f.path, "bytes": f.stamp.bytes, "reason": why, "same_as": first.path}));
                    } else {
                        moves.insert(f.key.clone(), Move { file: f, kind: "duplicate", reason: "An exact copy of another file".into(), twin: Some(first), hash: Some(hash.clone()) });
                    }
                }
            }
        }
    }

    // Unused media only means something once the projects are known.
    let look = unused && !given.is_empty();
    if look {
        let used: HashSet<(PathBuf, String)> = files.iter().filter(|f| need.by(f).is_some()).map(|f| (f.path.parent().unwrap().to_path_buf(), stem(&f.path))).collect();
        let listed: HashSet<String> = kept.iter().filter_map(|k| k["path"].as_str().map(str::to_owned)).collect();
        for f in files.iter().filter(|f| is_media(&f.path) && !cached(f) && need.by(f).is_none()) {
            if moves.contains_key(&f.key) || listed.contains(&*f.path.to_string_lossy()) {
                continue;
            }
            let why = if let Some(why) = f.guard {
                why
            } else if used.contains(&(f.path.parent().unwrap().to_path_buf(), stem(&f.path))) {
                "it shares its name with a file a project uses, so it may belong to it"
            } else if run(f).is_some_and(|r| r.1) {
                "part of an image sequence a project uses"
            } else if disk::identity(&f.path).is_ok_and(|i| need.same.contains(&i.0)) {
                "another name for a file a project uses"
            } else if !old(f, age) {
                "changed too recently"
            } else {
                moves.insert(f.key.clone(), Move { file: f, kind: "unused", reason: "None of the projects you listed use it".into(), twin: None, hash: None });
                continue;
            };
            kept.push(json!({"path": f.path, "bytes": f.stamp.bytes, "reason": why}));
        }
        // When no copy of a file is used, none of them is the one to keep.
        let going: HashSet<PathBuf> = moves.keys().cloned().collect();
        for m in moves.values_mut().filter(|m| m.twin.is_some_and(|t| going.contains(&t.key))) {
            (m.kind, m.twin, m.reason) = ("unused", None, "None of the projects you listed use it, or its copies".into());
        }
    }

    // Side files follow the media they describe, as long as nothing else with that name stays behind.
    let mut beside: HashMap<(PathBuf, String), Vec<&Found>> = HashMap::new();
    for f in &files {
        beside.entry((f.path.parent().unwrap().to_path_buf(), stem(&f.path))).or_default().push(f);
    }
    let mut out: Vec<Value> = Vec::new();
    let mut totals: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let mut claimed: HashSet<&Path> = HashSet::new();
    for m in moves.values() {
        let near = &beside[&(m.file.path.parent().unwrap().to_path_buf(), stem(&m.file.path))];
        let alone = near.iter().filter(|f| is_media(&f.path)).all(|f| moves.contains_key(&f.key));
        let along: Vec<&&Found> = if m.kind == "stale cache" || !alone { vec![] } else {
            near.iter().filter(|f| !is_media(&f.path) && !moves.contains_key(&f.key) && need.by(f).is_none() && f.guard.is_none() && old(f, age)
                && !listed(&extension(&f.path), PROJECTS) && claimed.insert(&f.path)).collect()
        };
        let bytes = m.file.stamp.bytes + along.iter().map(|f| f.stamp.bytes).sum::<u64>();
        let t = totals.entry(m.kind).or_default();
        *t = (t.0 + 1, t.1 + bytes);
        let mut v = facts(m.file);
        v["id"] = json!(out.len() + 1);
        v["kind"] = json!(m.kind);
        v["reason"] = json!(m.reason);
        v["along"] = along.iter().map(|f| facts(f)).collect();
        if let Some(t) = m.twin {
            v["same_as"] = facts(t);
            v["sha256"] = json!(m.hash);
        }
        out.push(v);
    }
    let copies: Vec<Value> = edits.into_values().filter(|g| g.len() > 1).map(Value::from).collect();
    let mut notes = vec!["Nothing has been moved. Check the list, then apply it."];
    if look {
        notes.push("Unused means unused by the projects you listed. Add every project that might use these folders.");
    } else if unused {
        notes.push("Unused media was not looked for, because no projects were listed.");
    }
    let bytes: u64 = totals.values().map(|t| t.1).sum();
    let result = json!({"preset": "cleanup-plan", "version": 1, "folders": folders.iter().map(|f| &f.shown).collect::<Vec<_>>(), "caches": caches.iter().map(|f| &f.shown).collect::<Vec<_>>(), "projects": project_files, "projects_checked": given.len(),
        "files_seen": files.len(), "bytes_compared": hashed, "moves": out, "bytes_to_free": bytes,
        "totals": totals.iter().map(|(k, t)| (k.to_string(), json!({"files": t.0, "bytes": t.1}))).collect::<serde_json::Map<_, _>>(),
        "kept": kept, "missing_media": missing, "same_edits": copies, "skipped": skipped, "notes": notes, "seconds": round(clock.elapsed().as_secs_f64()), "original_preserved": true});
    progress.say(1., "Done");
    Ok(result)
}

/// One line of the list: the record, a tab and its checksum. JSON never holds a real tab, so one tab
/// anywhere tells this list from the older kind without checksums, however else it is damaged.
fn seal(record: &Value) -> String {
    let text = record.to_string();
    format!("{text}\t{:x}\n", Sha256::digest(&text))
}

/// The record in a line, or None if so much as one character of it changed.
fn unseal(line: &[u8]) -> Option<Value> {
    let tab = line.iter().rposition(|b| *b == b'\t')?;
    let (text, sum) = (&line[..tab], &line[tab + 1..]);
    if format!("{:x}", Sha256::digest(text)).as_bytes() != sum { return None }
    serde_json::from_slice(text).ok()
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// The chosen ids, or None for all.
fn chosen(config: &Value) -> Result<Option<HashSet<u64>>> {
    if config.get("only").is_none_or(Value::is_null) {
        return Ok(None);
    }
    list(config, "only")?.iter().map(|v| v.as_u64().ok_or_else(|| "only must list ids from the plan".to_owned())).collect::<Result<_>>().map(Some)
}

pub fn apply(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["plan", "holding", "only"])?;
    let clock = Instant::now();
    let plan = read_json(&media_file(&config["plan"]).map_err(|_| "Select the receipt.json of a cleanup plan")?)
        .filter(|p| p["preset"] == "cleanup-plan" && p["version"] == 1).ok_or("This is not a cleanup plan")?;
    let only = chosen(config)?;
    for p in list(&plan, "projects")? {
        let path = p["path"].as_str().unwrap_or("");
        if disk::hash_file(path.as_ref()).ok().as_deref() != p["sha256"].as_str() {
            return Err(format!("{path} was changed after this plan was made, and may use other files now. Make a new plan."));
        }
    }
    let all = list(&plan, "moves")?;
    if let Some(wrong) = only.iter().flatten().find(|id| !all.iter().any(|m| m["id"] == **id)) {
        return Err(format!("The plan has no item {wrong}"));
    }
    let wanted: Vec<&Value> = all.iter().filter(|m| only.as_ref().is_none_or(|o| m["id"].as_u64().is_some_and(|i| o.contains(&i)))).collect();
    if wanted.is_empty() {
        return Err("There is nothing to move".into());
    }
    let top = match text(config, "holding")? {
        Some(_) => local_path(&config["holding"])?,
        None => {
            let first = plan["folders"][0].as_str().or(plan["caches"][0].as_str()).ok_or("This plan has no folder")?;
            Path::new(first).join(HOLDING)
        }
    };

    // Look at everything again. A plan may be hours old.
    let mut moving: Vec<(u64, PathBuf, Stamp)> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    let going: HashSet<&str> = wanted.iter().flat_map(|m| std::iter::once(m).copied().chain(m["along"].as_array().into_iter().flatten())).filter_map(|f| f["path"].as_str()).collect();
    let unchanged = |f: &Value| -> std::result::Result<Stamp, &'static str> {
        let path = Path::new(f["path"].as_str().ok_or("The plan is damaged")?);
        let meta = fs::symlink_metadata(path).map_err(|_| "It is no longer there")?;
        let now = disk::stamp_of(&meta);
        if !meta.is_file() {
            return Err("It is no longer an ordinary file");
        }
        if f["bytes"] != now.bytes || f["modified"] != now.modified { Err("It changed after the plan was made") } else { Ok(now) }
    };
    for m in &wanted {
        let id = m["id"].as_u64().unwrap_or(0);
        let mut skip = |f: &Value, why: &str| skipped.push(json!({"id": id, "path": f["path"], "reason": why}));
        if m["same_as"].is_object() {
            if going.contains(m["same_as"]["path"].as_str().unwrap_or("")) {
                skip(m, "The copy that was to stay is being moved as well");
                continue;
            }
            // The remaining copy is read once more, since the other one is about to go.
            let twin = Path::new(m["same_as"]["path"].as_str().unwrap_or(""));
            if unchanged(&m["same_as"]).is_err() || disk::hash_file(twin).ok().as_deref() != m["sha256"].as_str() {
                skip(m, "The copy that was to stay has changed");
                continue;
            }
        }
        match unchanged(m) {
            Err(why) => skip(m, why),
            Ok(stamp) => {
                moving.push((id, m["path"].as_str().unwrap().into(), stamp));
                for f in m["along"].as_array().into_iter().flatten() {
                    match unchanged(f) {
                        Ok(s) => moving.push((id, f["path"].as_str().unwrap().into(), s)),
                        Err(why) => skip(f, why),
                    }
                }
            }
        }
    }
    if moving.is_empty() {
        return Ok(json!({"preset": "cleanup-apply", "complete": false, "holding": null, "moved": [], "skipped": skipped, "bytes_moved": 0, "seconds": round(clock.elapsed().as_secs_f64()), "original_preserved": true}));
    }

    let fail = |e: std::io::Error| format!("Cannot create the holding folder: {e}. Nothing was moved.");
    fs::create_dir_all(&top).map_err(fail)?;
    let holding = (1..100000).map(|n| top.join(format!("Cleanup {n:03}"))).find_map(|p| match fs::create_dir(&p) {
        Ok(()) => Some(Ok(p)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
        Err(e) => Some(Err(e)),
    }).ok_or("Too many holding folders")?.map_err(fail)?;
    // The whole list is safely on the disk before the first file moves. Where each file is now can then
    // always be told by looking, however this job ends.
    let mut lines = seal(&json!({"format": "logiccut.cleanup/2", "files": moving.len()}));
    let mut targets = Vec::new();
    for (i, (id, from, stamp)) in moving.iter().enumerate() {
        // A folder for each hundred keeps folders small, and a number keeps equal names apart.
        let name = from.file_name().unwrap().to_string_lossy().into_owned();
        let short = names::shorten(&name, 120);
        let to = format!("{:04}/{:06}-{short}{}", i / 100 + 1, i + 1, if short.len() < name.len() { format!("~.{}", extension(from)) } else { String::new() });
        lines += &seal(&json!({"n": i + 1, "id": id, "from": from, "to": to, "bytes": stamp.bytes, "modified": stamp.modified}));
        targets.push(to);
    }
    disk::write_new(&holding.join(JOURNAL), lines.as_bytes()).and_then(|_| disk::write_new(&holding.join("Read me.txt"), NOTE.as_bytes())).map_err(fail)?;
    for n in 0..=(moving.len() - 1) / 100 {
        fs::create_dir(holding.join(format!("{:04}", n + 1))).map_err(fail)?;
    }

    let mut progress = Progress::new(output);
    let (mut moved, mut bytes) = (Vec::new(), 0);
    for (i, ((id, from, stamp), to)) in moving.iter().zip(&targets).enumerate() {
        progress.say(i as f64 / moving.len() as f64, "Moving files");
        if disk::stamp(from).ok() != Some(*stamp) {
            skipped.push(json!({"id": id, "path": from, "reason": "It changed just now"}));
            continue;
        }
        match disk::rename_new(from, &holding.join(to)) {
            Ok(()) => {
                bytes += stamp.bytes;
                moved.push(json!({"id": id, "from": from, "to": holding.join(to), "bytes": stamp.bytes}));
            }
            Err(e) => {
                let why = match e.raw_os_error() {
                    Some(17) | Some(18) => "It is on another drive. Choose a holding folder on that drive.".into(),
                    Some(32) | Some(33) => "Another program is using it".into(),
                    _ => format!("Windows would not move it: {e}"),
                };
                skipped.push(json!({"id": id, "path": from, "reason": why}));
            }
        }
    }
    progress.say(1., "Done");
    Ok(json!({"preset": "cleanup-apply", "complete": skipped.is_empty(), "holding": holding, "moved": moved, "skipped": skipped, "bytes_moved": bytes,
        "note": "The space is freed only when you delete the holding folder yourself.", "seconds": round(clock.elapsed().as_secs_f64()), "original_preserved": true}))
}

/// Every file a cleanup put in its folder, as (0001/000001-name, where it is). Things Windows adds, such as Thumbs.db, are not ours.
fn held_files(holding: &Path) -> Result<Vec<(String, PathBuf)>> {
    let numbered = |name: &str, digits: usize| name.len() >= digits && name.bytes().take(digits).all(|b| b.is_ascii_digit());
    let look = |folder: &Path| -> Result<Vec<(String, PathBuf)>> {
        let fail = |e: std::io::Error| format!("Cannot look in {}: {e}. Files may still be held there.", folder.display());
        fs::read_dir(folder).map_err(fail)?.map(|e| e.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).map_err(fail)).collect()
    };
    let mut found = Vec::new();
    for (top, folder) in look(holding)?.into_iter().filter(|(n, p)| numbered(n, 4) && p.is_dir()) {
        found.extend(look(&folder)?.into_iter().filter(|(n, _)| numbered(n, 6)).map(|(n, p)| (format!("{top}/{n}"), p)));
    }
    Ok(found)
}

pub fn restore(output: &Path, config: &Value) -> Result<Value> {
    only_keys(config, &["holding", "only", "preview"])?;
    let clock = Instant::now();
    let holding = local_path(&config["holding"])?;
    let preview = flag(config, "preview", false)?;
    let only = chosen(config)?;
    let journal = fs::read(holding.join(JOURNAL))
        .map_err(|_| format!("Select one cleanup folder. It has a {JOURNAL} inside."))?;
    // A damaged line costs only its own file. Everything is read and checked before the first file moves.
    let checked = journal.contains(&b'\t');
    let journal = journal.strip_suffix(b"\n").unwrap_or(&journal);
    let mut lines = journal.split(|b| *b == b'\n').map(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if checked { unseal(line) } else { serde_json::from_slice(line).ok() }
    });
    let format = if checked { "logiccut.cleanup/2" } else { "logiccut.cleanup/1" };
    let head: Option<Value> = lines.next().flatten().filter(|v: &Value| v["format"] == format);
    let mut damaged: Vec<usize> = if head.is_none() { vec![1] } else { vec![] };
    let mut rows = Vec::new();
    for (i, line) in lines.enumerate() {
        let row = line.unwrap_or_default();
        let (Some(to), Ok(home)) = (row["to"].as_str(), local_path(&row["from"])) else { damaged.push(i + 2); continue };
        if to.contains([':', '\\']) || to.split('/').any(|p| p.is_empty() || p == "..") {
            return Err("The list of moves points outside this folder. Nothing was moved.".into());
        }
        rows.push((to.to_owned(), home, row));
    }
    if head.is_none() && rows.is_empty() && held_files(&holding)?.is_empty() {
        return Err("This is not a cleanup folder".into());
    }
    // Lines that are gone altogether. Only the first line knows how many there were.
    let wrong_rows = damaged.iter().filter(|n| **n > 1).count();
    let missing = head.as_ref().and_then(|h| h["files"].as_u64()).unwrap_or(0).saturating_sub((rows.len() + wrong_rows) as u64);
    let mut notes = Vec::new();
    if !checked && !rows.is_empty() {
        notes.push(format!("An older version of Studio made this {JOURNAL}, without checksums. Damage to a path in it cannot be noticed, so check that the files are where you expect them."));
    }
    if !damaged.is_empty() || missing > 0 {
        notes.push(format!("Part of {JOURNAL} is damaged or missing. The files it was about are listed as problems if they are still in this folder. If one is not, it was taken out earlier, so check that you have it."));
    }
    let mut progress = Progress::new(output);
    let (mut back, mut never, mut problems, mut held, mut bytes) = (Vec::new(), 0, Vec::new(), 0, 0);
    for (i, (to, home, row)) in rows.iter().enumerate() {
        progress.say(i as f64 / rows.len() as f64, "Putting files back");
        if only.as_ref().is_some_and(|o| !row["id"].as_u64().is_some_and(|id| o.contains(&id))) {
            continue;
        }
        let here = holding.join(to);
        let taken = fs::symlink_metadata(home).is_ok();
        let mut wrong = |why: &str| problems.push(json!({"path": home, "held_as": here, "reason": why}));
        if !here.is_file() {
            // Moved back already, or never moved.
            if taken { never += 1 } else { wrong("It is in neither place. Someone moved or deleted it by hand") }
            continue;
        }
        held += 1;
        if disk::stamp(&here).ok() != Some(Stamp { bytes: row["bytes"].as_u64().unwrap_or(0), modified: row["modified"].as_i64().unwrap_or(0) }) {
            wrong("It was changed while it was held, so it was left there");
        } else if taken {
            wrong("Another file now has its old name, so it was left there");
        } else if preview {
            back.push(json!(home));
        } else {
            match fs::create_dir_all(home.parent().unwrap()).and_then(|_| disk::rename_new(&here, home)) {
                Ok(()) => {
                    bytes += row["bytes"].as_u64().unwrap_or(0);
                    back.push(json!(home));
                }
                Err(e) => wrong(&format!("Windows would not move it: {e}")),
            }
        }
    }
    // The list is not enough to say that nothing is left. Look.
    let listed: HashSet<String> = rows.iter().map(|r| r.0.to_lowercase()).collect();
    let there = held_files(&holding).unwrap_or_else(|why| {
        problems.push(json!({"path": null, "held_as": holding, "reason": why}));
        vec![]
    });
    for (name, here) in there {
        if !listed.contains(&name.to_lowercase()) {
            held += 1;
            problems.push(json!({"path": null, "held_as": here.to_string_lossy(), "reason": format!("Its line in {JOURNAL} is damaged or missing, so it was left here. That file may still show where it came from, but the path can be wrong. Check it, then move the file back by hand")}));
        }
    }
    progress.say(1., "Done");
    Ok(json!({"preset": "cleanup-restore", "complete": problems.is_empty(), "preview": preview, "restored": back, "already_in_place": never,
        "problems": problems, "unreadable_lines": damaged.len(), "damaged_lines": damaged, "missing_lines": missing, "unchecked_lines": if checked { 0 } else { rows.len() }, "notes": notes, "still_held": if preview { held } else { held - back.len() }, "bytes_restored": bytes, "seconds": round(clock.elapsed().as_secs_f64()), "original_preserved": true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_torn_list_moves_nothing_and_does_not_fail() {
        let d = tempfile::tempdir().unwrap();
        let (hold, home) = (d.path().join("hold"), d.path().join("a.mov"));
        fs::create_dir(&hold).unwrap();
        fs::write(&home, "x").unwrap();
        let row = json!({"n": 1, "id": 1, "from": home, "to": "0001/000001-a.mov", "bytes": 1, "modified": 0}).to_string();
        let mut f = File::create(hold.join(JOURNAL)).unwrap();
        write!(f, "{}\n{row}\n{}", json!({"format": "logiccut.cleanup/1"}), &row[..20]).unwrap();
        let r = restore(d.path(), &json!({"holding": hold})).unwrap();
        assert_eq!((&r["complete"], &r["already_in_place"]), (&json!(true), &json!(1)), "{r}");
        assert_eq!(fs::read(&home).unwrap(), b"x");
    }

    /// Every file and folder below this one. Files come with their content.
    fn tree(top: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut all = BTreeMap::new();
        for p in fs::read_dir(top).unwrap().map(|e| e.unwrap().path()) {
            if p.is_dir() {
                all.extend(tree(&p));
                all.insert(p, None);
            } else {
                let data = fs::read(&p).unwrap();
                all.insert(p, Some(data));
            }
        }
        all
    }

    struct Lab { dir: tempfile::TempDir, root: PathBuf, hold: PathBuf, list: Vec<u8>, before: BTreeMap<PathBuf, Option<Vec<u8>>>, files: Vec<(PathBuf, PathBuf)> }

    /// Up to three files really moved to a holding folder, as (home, where it is held).
    fn moved(count: usize) -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        let homes: Vec<PathBuf> = ["day one/clip 1.mp4", "caf\u{e9}/clip 1.mp4", "day one/clip 2.mp4"].iter().take(count).map(|n| root.join(n)).collect();
        let mut moves = Vec::new();
        for (i, home) in homes.iter().enumerate() {
            fs::create_dir_all(home.parent().unwrap()).unwrap();
            fs::write(home, format!("film {i}")).unwrap();
            let s = disk::stamp(home).unwrap();
            moves.push(json!({"id": i + 1, "path": home, "bytes": s.bytes, "modified": s.modified, "along": []}));
        }
        let before = tree(&root);
        let plan = dir.path().join("plan.json");
        fs::write(&plan, json!({"preset": "cleanup-plan", "version": 1, "folders": [root], "projects": [], "moves": moves}).to_string()).unwrap();
        let a = apply(dir.path(), &json!({"plan": plan, "holding": dir.path().join("h")})).unwrap();
        assert_eq!(a["complete"], true, "{a}");
        let hold = PathBuf::from(a["holding"].as_str().unwrap());
        let files = homes.into_iter().zip(a["moved"].as_array().unwrap().iter().map(|m| m["to"].as_str().unwrap().into())).collect();
        Lab { list: fs::read(hold.join(JOURNAL)).unwrap(), dir, root, hold, before, files }
    }

    #[test]
    fn damage_to_any_byte_of_the_list_never_misplaces_a_file() {
        damage_every_byte(2, false);
    }

    #[test]
    #[ignore = "takes minutes: every kind of damage at every byte"]
    fn every_kind_of_damage_to_any_byte_never_misplaces_a_file() {
        damage_every_byte(3, true);
    }

    fn damage_every_byte(count: usize, all: bool) {
        let lab = moved(count);
        let good: Vec<&[u8]> = lab.list.strip_suffix(b"\n").unwrap().split(|b| *b == b'\n').collect();
        assert_eq!(good.len(), count + 1);
        let try_list = |list: &[u8], what: &str| {
            fs::write(lab.hold.join(JOURNAL), list).unwrap();
            let r = restore(lab.dir.path(), &json!({"holding": lab.hold})).unwrap_or_else(|e| panic!("{what}: {e}"));
            // A record counts only if its whole line is still there, letter for letter.
            let lines: Vec<&[u8]> = list.split(|b| *b == b'\n').collect();
            let held: Vec<usize> = (0..count).filter(|i| !lines.contains(&good[i + 1])).collect();
            let mut expected = lab.before.clone();
            for i in &held {
                let data = expected.remove(&lab.files[*i].0).unwrap();
                assert_eq!(fs::read(&lab.files[*i].1).ok(), data, "{what}: a file with a damaged line must stay held: {r}");
            }
            assert!(tree(&lab.root) == expected, "{what}: something is in the wrong place: {:?} {r}", tree(&lab.root).keys());
            let named: Vec<PathBuf> = r["problems"].as_array().unwrap().iter().map(|p| p["held_as"].as_str().unwrap().into()).collect();
            assert_eq!(named.len(), held.len(), "{what}: {r}");
            assert!(held.iter().all(|i| named.contains(&lab.files[*i].1)), "{what}: a held file is not named: {r}");
            assert_eq!((&r["complete"], &r["still_held"], &r["unchecked_lines"]), (&json!(held.is_empty()), &json!(held.len()), &json!(0)), "{what}: {r}");
            assert_eq!(r["notes"].as_array().unwrap().is_empty(), good.iter().all(|l| lines.contains(l)), "{what}: damage must be told: {r}");
            for (i, (home, here)) in lab.files.iter().enumerate() {
                if !held.contains(&i) { fs::rename(home, here).unwrap() }
            }
            held.len()
        };
        assert_eq!(try_list(&lab.list, "no damage"), 0);
        let windows = String::from_utf8(lab.list.clone()).unwrap().replace('\n', "\r\n");
        fs::write(lab.hold.join(JOURNAL), windows).unwrap();
        let r = restore(lab.dir.path(), &json!({"holding": lab.hold, "preview": true})).unwrap();
        assert_eq!((&r["complete"], r["restored"].as_array().unwrap().len()), (&json!(true), count), "saved again with Windows line ends: {r}");

        let (mut tried, mut caught) = (0, 0);
        for at in 0..lab.list.len() {
            let mut lost = lab.list.clone();
            lost.remove(at);
            let mut damaged = vec![(format!("byte {at} lost"), lost)];
            for other in [lab.list[at] ^ 1, b'x', b'\n', b'\t', b'"', 0, 0xff] {
                let mut list = lab.list.clone();
                list[at] = other;
                damaged.push((format!("byte {at} became {other}"), list));
            }
            damaged.push((format!("cut short at byte {at}"), lab.list[..at].to_vec()));
            if !all && lab.list[at] != b'\t' {
                // Every byte is lost once and changed once. The other kinds take turns, except where the checksum starts.
                let turn = damaged.swap_remove(2 + at % 7);
                damaged.truncate(2);
                damaged.push(turn);
            }
            for (what, list) in damaged.iter().filter(|d| d.1 != lab.list) {
                tried += 1;
                caught += (try_list(list, what) > 0) as usize;
            }
        }
        println!("{tried} damaged lists of {} bytes, {caught} of them cost a line", lab.list.len());
    }

    #[test]
    fn a_damaged_line_is_told_even_when_its_file_is_gone() {
        let lab = moved(3);
        fs::remove_file(&lab.files[1].1).unwrap();
        let lines: Vec<&str> = std::str::from_utf8(&lab.list).unwrap().lines().collect();
        for (list, damaged, missing) in [([lines[0], lines[1], &lines[2][1..], lines[3]].join("\n"), json!([3]), 0), ([lines[0], lines[1], lines[3]].join("\n"), json!([]), 1)] {
            fs::write(lab.hold.join(JOURNAL), list).unwrap();
            let r = restore(lab.dir.path(), &json!({"holding": lab.hold, "preview": true})).unwrap();
            assert_eq!((&r["damaged_lines"], &r["missing_lines"]), (&damaged, &json!(missing)), "{r}");
            assert!(r["notes"].to_string().contains("damaged or missing"), "{r}");
        }
    }

    #[test]
    fn a_list_from_before_checksums_still_restores_and_says_so() {
        let lab = moved(3);
        let old: String = std::str::from_utf8(&lab.list).unwrap().lines().map(|l| l.split('\t').next().unwrap().replace("cleanup/2", "cleanup/1") + "\n").collect();
        fs::write(lab.hold.join(JOURNAL), old).unwrap();
        let r = restore(lab.dir.path(), &json!({"holding": lab.hold})).unwrap();
        assert_eq!((&r["complete"], &r["unchecked_lines"], &r["unreadable_lines"]), (&json!(true), &json!(3), &json!(0)), "{r}");
        assert!(r["notes"][0].as_str().unwrap().contains("without checksums"), "{r}");
        assert!(tree(&lab.root) == lab.before);
    }
}
