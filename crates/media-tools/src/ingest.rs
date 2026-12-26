//! Copy cards or files, resume after an interruption, and prove each copy by reading it back.
use crate::{files::{exact, hide, rename_new}, local_path, locate, plain, Originals, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    ffi::OsStr,
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

const PART: &str = ".logiccut-part";
const BLOCK: usize = 1 << 20;
#[cfg(windows)]
const HIDDEN: u32 = 2;

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Fill the buffer unless the file ends first.
fn block(file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buffer.len() {
        match file.read(&mut buffer[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

pub fn hash_file(path: &Path) -> std::io::Result<String> {
    hash_open(&mut File::open(path)?)
}

fn hash_open(file: &mut File) -> std::io::Result<String> {
    let (mut hash, mut buffer) = (Sha256::new(), vec![0; BLOCK]);
    loop {
        let n = block(file, &mut buffer)?;
        if n == 0 {
            return Ok(hex(hash));
        }
        hash.update(&buffer[..n]);
    }
}

struct Copied {
    hash: String,
    bytes: u64,
    resumed: u64,
    existing: bool,
}

/// Open the unfinished copy for this target, new or left by an interrupted run. Unfinished
/// copies carry the hidden mark, so a finished file that only has such a name is never touched.
fn open_part(target: &Path) -> Result<(File, PathBuf)> {
    let mut name = target.file_name().unwrap().to_owned();
    name.push(PART);
    for i in 1..100 {
        let part = target.with_file_name(&name);
        let mut open = OpenOptions::new();
        open.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            // Create it hidden. Others may read or rename it, but only one copy can write.
            match open.create(true).truncate(false).attributes(HIDDEN).share_mode(1 | 4).open(&part) {
                Ok(file) if file.metadata().is_ok_and(|m| m.file_attributes() & HIDDEN != 0) => return Ok((file, part)),
                Ok(_) => {}
                Err(e) if e.raw_os_error() == Some(32) => {
                    return Err("Another copy is writing this file now. Wait for it to finish, then try again.".into())
                }
                Err(e) if e.kind() == ErrorKind::PermissionDenied && part.exists() => {}
                Err(e) => return Err(format!("Cannot write the copy: {e}")),
            }
        }
        #[cfg(not(windows))]
        match open.create_new(true).open(&part) {
            Ok(file) => return Ok((file, part)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Cannot write the copy: {e}")),
        }
        name = target.file_name().unwrap().to_owned();
        name.push(format!("{PART}-{}", i + 1));
    }
    Err("Too many unfinished copies of this file are in the destination".into())
}

/// Accept a file that is already in place only if it is a second copy with the same content.
fn check_existing(source: &Path, target: &Path, hash: &str) -> Result<()> {
    if !target.is_file() || hash_file(target).map_err(|e| plain(target, &e))? != hash {
        return Err("A different file already has this name. Nothing was replaced.".into());
    }
    if same_file::is_same_file(source, target).map_err(|e| format!("Cannot compare the files: {e}"))? {
        return Err("The destination holds this same file, not a second copy. Choose another folder.".into());
    }
    Ok(())
}

fn copy(source: &Path, target: &Path, job: &Path) -> Result<Copied> {
    let fail = |what: &str| { let what = what.to_owned(); move |e: std::io::Error| format!("{what}: {e}") };
    let folder = target.parent().unwrap();
    fs::create_dir_all(folder).map_err(fail("Cannot create the folder"))?;
    let own = ["manifest.sha256", "receipt.json"].iter().any(|n| target.file_name().unwrap().eq_ignore_ascii_case(n));
    if own && fs::canonicalize(folder).map_err(fail("Cannot open the folder"))? == job {
        return Err("The job folder needs this name for its own record. Choose another destination.".into());
    }
    let before = fs::metadata(source).map_err(|e| plain(source, &e))?;
    if target.exists() {
        let hash = hash_file(source).map_err(|e| plain(source, &e))?;
        check_existing(source, target, &hash)?;
        return Ok(Copied { hash, bytes: before.len(), resumed: 0, existing: true });
    }
    let mut from = File::open(source).map_err(|e| plain(source, &e))?;
    let (mut to, part) = open_part(target)?;
    let (mut hash, mut a, mut b) = (Sha256::new(), vec![0; BLOCK], vec![0; BLOCK]);
    let (mut bytes, mut resumed, mut matching) = (0u64, 0u64, true);
    loop {
        let n = block(&mut from, &mut a).map_err(|e| plain(source, &e))?;
        if n == 0 {
            break;
        }
        hash.update(&a[..n]);
        // Keep whatever an interrupted copy already wrote, as long as it still matches.
        if matching {
            let m = block(&mut to, &mut b[..n]).map_err(fail("Cannot read the partial copy"))?;
            matching = m == n && a[..n] == b[..n];
            if matching {
                resumed += n as u64;
            } else {
                to.set_len(bytes).and_then(|_| to.seek(SeekFrom::Start(bytes))).map_err(fail("Cannot write the copy"))?;
            }
        }
        if !matching {
            to.write_all(&a[..n]).map_err(fail("Cannot write the copy"))?;
        }
        bytes += n as u64;
    }
    to.set_len(bytes).and_then(|_| to.sync_all()).map_err(fail("Cannot finish the copy"))?;
    let after = fs::metadata(source).map_err(|e| plain(source, &e))?;
    if after.len() != bytes || before.len() != bytes || after.modified().ok() != before.modified().ok() {
        return Err("The source changed during the copy. Try again.".into());
    }
    if let Ok(time) = before.modified() {
        let _ = to.set_modified(time);
    }
    // The file stays open, and so closed to other writers, until it has its final name.
    let hash = hex(hash);
    if to.rewind().and_then(|_| hash_open(&mut to)).map_err(fail("Cannot read the copy back"))? != hash {
        let _ = fs::remove_file(&part);
        return Err("The copy does not match its source. It was discarded.".into());
    }
    hide(&part, false).map_err(fail("Cannot finish the copy"))?;
    if let Err(e) = rename_new(&part, target) {
        if !target.exists() {
            let _ = hide(&part, true);
            return Err(format!("Cannot name the finished copy: {e}"));
        }
        // Another job finished this name first.
        let _ = fs::remove_file(&part);
        check_existing(source, target, &hash)?;
        return Ok(Copied { hash, bytes, resumed, existing: true });
    }
    Ok(Copied { hash, bytes, resumed, existing: false })
}

/// What a folder holds, sorted by name. Links and anything unreadable are reported and passed over.
#[derive(Default)]
struct Found {
    files: Vec<PathBuf>,
    empty: Vec<PathBuf>,
    skipped: Vec<Value>,
}

impl Found {
    fn skip(&mut self, path: &Path, reason: String) {
        self.skipped.push(json!({"source": text(path), "reason": reason}));
    }

    fn walk(&mut self, dir: &Path) {
        let mut entries = match fs::read_dir(dir).and_then(|d| d.collect::<std::io::Result<Vec<_>>>()) {
            Ok(entries) => entries,
            Err(e) => return self.skip(dir, plain(dir, &e)),
        };
        if entries.is_empty() {
            self.empty.push(dir.into());
        }
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => self.walk(&entry.path()),
                Ok(kind) if kind.is_file() => self.files.push(entry.path()),
                Ok(_) => self.skip(&entry.path(), "Link".into()),
                Err(e) => self.skip(&entry.path(), plain(&entry.path(), &e)),
            }
        }
    }
}

/// A path for people and for JSON. Characters that are not valid text show as a replacement mark.
fn text(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

pub fn run(output: &Path, config: &Value) -> Result<Value> {
    let destination = local_path(&config["destination"])?;
    let sources = config["sources"].as_array().filter(|s| !s.is_empty()).ok_or("Select files or folders to copy")?;
    let real = |p: &Path| fs::canonicalize(p).map_err(|e| format!("Cannot open {}: {e}", text(p)));
    let (mut root, job) = (locate(&destination)?, real(output)?);
    // Check every source before anything is written.
    let (mut work, mut folders, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    for value in sources {
        let source = exact(&local_path(value)?);
        let actual = real(&source)?;
        if actual.is_file() {
            let name = PathBuf::from(source.file_name().ok_or("Select a file")?);
            work.push((source, name));
            continue;
        }
        if root.starts_with(&actual) || actual.starts_with(&root) {
            return Err("The destination and the source cannot contain each other".into());
        }
        if job.starts_with(&actual) {
            return Err("The job folder cannot be inside the source".into());
        }
        let mut found = Found::default();
        found.walk(&source);
        // A whole card has no folder name, so its contents go straight in.
        let top = source.file_name().map(PathBuf::from).unwrap_or_default();
        let place = |p: PathBuf| {
            let relative = top.join(p.strip_prefix(&source).unwrap_or(OsStr::new("").as_ref()));
            (p, relative)
        };
        work.extend(found.files.into_iter().map(place));
        folders.extend(found.empty.into_iter().map(place));
        skipped.extend(found.skipped);
    }
    let originals = Originals::of(work.iter().map(|w| &w.0));
    let mut manifest = File::create_new(output.join("manifest.sha256")).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => "This job folder already holds a manifest. Use a new one.".into(),
        _ => format!("Cannot create the manifest: {e}"),
    })?;
    fs::create_dir_all(&destination).map_err(|e| format!("Cannot create the destination: {e}"))?;
    root = real(&destination)?;
    let mut copies: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    let mut first: HashMap<String, PathBuf> = HashMap::new();
    let mut sums = String::new();
    let (mut bytes, mut duplicates) = (0, 0);
    for (source, relative) in work {
        let (shown, name) = (text(&source), text(&relative));
        match copy(&source, &root.join(&relative), &job) {
            Ok(done) => {
                let same = first.get(&done.hash).filter(|p| **p != relative).map(|p| text(p));
                duplicates += same.is_some() as u32;
                bytes += done.bytes;
                sums += &format!("{}  {}\n", done.hash, name.replace('\\', "/"));
                copies.push(json!({"source": shown, "file": name, "sha256": &done.hash, "bytes": done.bytes,
                    "resumed_bytes": done.resumed, "already_there": done.existing, "duplicate_of": same}));
                first.entry(done.hash).or_insert(relative);
            }
            Err(error) => failed.push(json!({"source": shown, "file": name, "error": error})),
        }
    }
    for (source, relative) in &folders {
        if let Err(e) = fs::create_dir_all(root.join(relative)) {
            failed.push(json!({"source": text(source), "file": text(relative), "error": format!("Cannot create the folder: {e}")}));
        }
    }
    manifest.write_all(sums.as_bytes()).map_err(|e| format!("Cannot save the manifest: {e}"))?;
    let mut result = json!({"preset": "ingest", "complete": failed.is_empty() && skipped.is_empty(), "destination": destination,
        "files": copies, "failed": failed, "skipped": skipped, "empty_folders": folders.len(), "bytes": bytes,
        "duplicates": duplicates});
    originals.record(&mut result);
    Ok(result)
}
