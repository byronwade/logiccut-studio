//! First launch migration of user work from a source or portable installation.
//!
//! The source is read-only. A file in an existing Library always wins. A fresh
//! library is published only after every included file has been flushed and
//! independently read back.
//!
//! Library state at launch:
//!   receipt readable            open it. Never look for older versions again.
//!   receipt damaged             restore its copy, or set it aside, then open.
//!   no receipt, no files        copy the only older version, or ask.
//!   no receipt, some files      ask. Merge without replacing anything.
//! "Start empty" writes a receipt. "Decide later" does not, so Studio asks again.
//! Never walk an entire build target, the Codex home or a WebView profile.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, FileTimes, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;
const RECEIPT: &str = ".studio-library-v1.json";
const RECEIPT_COPY: &str = ".studio-library-v1.backup.json";
const STAGE: &str = ".logiccut-library-";
const LIMIT: u64 = 64 * 1024 * 1024;
const SOURCE_CHANGED: &str =
    "Studio files changed during verification. Close the old app and open Studio again. Your originals are untouched.";
const UNSAFE: &str =
    "Studio needs an ordinary local folder. Linked folders, shortcuts and reparse points cannot be used.";
const DIRECTORIES: &[&str] = &[
    "productions",
    "recordings",
    "shots",
    "models",
    "scans",
    "movies",
    "looks",
    "logiccut-jobs",
    "takes",
    "sessions",
    "capture",
    "replays",
    "generated",
    "post",
    "isolated",
    "assistant",
];
const SETTINGS: &str = "phase6-settings.json";
const VAULT: &str = "phase6-destinations.json";
const ENCRYPTED: &[&str] = &[
    "channel-twitch.dat",
    "channel-youtube.dat",
    "channel-kick.dat",
    "channel-discord.dat",
    "youtube-transfer.dat",
];

#[derive(Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub files: u64,
    pub bytes: u64,
    /// When its newest file was last changed.
    pub changed: Option<SystemTime>,
}
impl Candidate {
    /// The installation folder, for example LogicCut-Studio-v1.0.0-win64.
    pub fn name(&self) -> String {
        installation(&self.path)
    }
}
fn installation(target: &Path) -> String {
    target
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Copy(usize),
    /// Start with an empty library and don't ask again.
    Fresh,
    /// Open Studio now and ask at the next launch.
    Later,
}
/// The version that was worked in last.
pub fn suggested(options: &[Candidate]) -> usize {
    options
        .iter()
        .enumerate()
        .max_by_key(|(i, c)| (c.changed, std::cmp::Reverse(*i)))
        .map_or(0, |(i, _)| i)
}

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    relative: PathBuf,
    length: u64,
    modified: SystemTime,
}
#[derive(Debug, Default, PartialEq, Eq)]
struct Inventory {
    files: Vec<Entry>,
    bytes: u64,
    linked: Vec<PathBuf>,
    /// Files someone added that Studio does not know how to bring in.
    unknown: u64,
}

fn failure(e: io::Error) -> String {
    format!("Studio could not finish preparing the library. Your originals are untouched. {e}")
}
fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}
fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) if linked(&m) => Err(UNSAFE.into()),
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(failure(e)),
    }
}

/// Check every existing ancestor, not just the last file. A directory
/// junction can bypass a filename check just as easily as a symlink can.
fn directory(path: &Path) -> Result<bool> {
    if !path.is_absolute()
        || path.parent().is_none()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(UNSAFE.into());
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p))
                     if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(UNSAFE.into());
        }
    }
    let mut cursor = PathBuf::new();
    for part in path.components() {
        cursor.push(part);
        if !matches!(part, Component::Normal(_)) {
            continue;
        }
        match metadata(&cursor)? {
            None => return Ok(false),
            Some(m) if m.is_dir() => {}
            _ => return Err(UNSAFE.into()),
        }
    }
    Ok(true)
}

fn private_dir(path: &Path) -> Result<()> {
    #[allow(unused_mut)]
    let mut options = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        options.mode(0o700);
    }
    options.create(path).map_err(failure)?;
    if !directory(path)? {
        return Err(UNSAFE.into());
    }
    Ok(())
}
fn ensure(path: &Path) -> Result<()> {
    if directory(path)? {
        return Ok(());
    }
    ensure(path.parent().ok_or(UNSAFE)?)?;
    private_dir(path)
}
fn create(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(failure)
}
fn read_file(path: &Path) -> Result<File> {
    if !directory(path.parent().ok_or(UNSAFE)?)? {
        return Err(SOURCE_CHANGED.into());
    }
    let before = metadata(path)?
        .filter(|m| m.is_file())
        .ok_or(SOURCE_CHANGED)?;
    let mut flags = OpenOptions::new();
    flags.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | no writers/deletion during transfer.
        // FILE_FLAG_OPEN_REPARSE_POINT rejects following a swapped final link.
        flags.share_mode(1).custom_flags(0x0020_0000);
    }
    let file = flags.open(path).map_err(failure)?;
    let after = file.metadata().map_err(failure)?;
    if !after.is_file() || linked(&after) || before.len() != after.len() {
        return Err(SOURCE_CHANGED.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (before.dev(), before.ino()) != (after.dev(), after.ino()) {
            return Err(SOURCE_CHANGED.into());
        }
    }
    Ok(file)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
        && !matches!(
            name,
            "codex"
                | "sandbox"
                | "webview"
                | "unpack"
                | "extensions"
                | "node_modules"
                | "auth"
                | "auth.json"
                | "phase6-server.json"
                | "config.toml"
        )
        && !matches!(
            name,
            "credentials.json"
                | "cookies.json"
                | "secrets.json"
                | "password.json"
                | "auth.dat"
                | "tokens.json"
                | "access_token.json"
                | "refresh_token.json"
                | "stream-key.json"
                | "stream_key.json"
        )
        && !name.contains(".part.")
}
const MEDIA: &str = "mp4 m4v mkv mov webm avi flv mxf mpg mpeg wmv wav mp3 aac flac ogg m4a lcmovie";
fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, ext)| ext)
}
fn media(name: &str) -> bool {
    MEDIA.split(' ').any(|ext| ext == extension(name))
}
/// Whether a file that will not be copied is worth telling the person about.
/// Programs, locks, logs and sign-ins that Studio leaves on purpose are not.
fn noteworthy(name: &str) -> bool {
    if name.starts_with('.') {
        return media(name);
    }
    !name.contains(".part.")
        && !matches!(name, "progress.json" | "phase6-settings.json" | "phase6-destinations.json")
        && !matches!(
            extension(name),
            "exe" | "dll" | "pyd" | "sys" | "pdb" | "py" | "pyc" | "lock" | "log" | "tmp" | "part" | "ini" | "db"
        )
        && (safe_name(name) || media(name))
}
/// A folder Studio does not know is only looked into one level deep. It may
/// be a whole build tree.
fn stray(path: &Path) -> u64 {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !linked(&m)) {
        return 0;
    }
    fs::read_dir(path).map_or(0, |entries| {
        entries
            .flatten()
            .take(500)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter(|e| media(&e.file_name().to_string_lossy().to_ascii_lowercase()))
            .count() as u64
    })
}
fn allowed(rel: &Path) -> bool {
    let Some(name) = rel.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    let mut parts = rel.components();
    let Some(Component::Normal(first)) = parts.next() else {
        return false;
    };
    if !safe_name(&name) {
        return false;
    }
    if parts.next().is_none() {
        return matches!(name.as_str(), SETTINGS | VAULT) || ENCRYPTED.contains(&name.as_str());
    }
    let Some(group) = first.to_str() else {
        return false;
    };
    if !DIRECTORIES.contains(&group) {
        return false;
    }
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    match group {
        "productions" => ext == "lcs",
        "assistant" => ext == "lcnotes",
        "looks" => matches!(ext, "cube" | "3dl" | "png" | "lut"),
        _ => {
            const USER_CONTENT:&str = "mp4 m4v mkv mov webm avi ts m2ts flv mxf mts mpeg mpg vob ogv m4s m3u8 gif wav wave mp3 aac flac ogg opus m4a aif aiff caf ac3 wma alac pcm srt vtt ass json xml fcpxml edl otio lcmovie lctake lcset jpeg jpg png tif tiff bmp webp avif exr hdr tga jxl heic cube 3dl blend blend1 obj mtl glb gltf ply fbx abc usd usdz usdc lcm data f32 bin bvh csv stl m2v 3gp dv wmv mp2 weba dts mka dpx prproj aaf fountain fdx";
            (USER_CONTENT.split_ascii_whitespace().any(|s| s == ext)
                || group == "shots" && name == "frame-log.jsonl")
                && !matches!(
                    name.as_str(),
                    "progress.json" | "phase6-settings.json" | "phase6-destinations.json"
                )
        }
    }
}

fn collect(root: &Path, rel: &Path, inv: &mut Inventory) -> Result<()> {
    if rel.components().count() > 24 {
        return Err(
            "The old Studio library is nested too deeply. Your originals are untouched.".into(),
        );
    }
    let dir = root.join(rel);
    for item in fs::read_dir(&dir).map_err(failure)? {
        let entry = item.map_err(failure)?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let child = rel.join(&name);
        let label = name.to_ascii_lowercase();
        let top = rel.as_os_str().is_empty();
        if !safe_name(&label)
            || top && !DIRECTORIES.contains(&name.as_str()) && !allowed(&child)
        {
            let file = entry.file_type().is_ok_and(|t| t.is_file());
            inv.unknown += if file {
                (if top { media(&label) } else { noteworthy(&label) }) as u64
            } else if top && !label.starts_with('.') {
                stray(&entry.path())
            } else {
                0
            };
            continue;
        }
        let info = fs::symlink_metadata(entry.path()).map_err(|_| SOURCE_CHANGED)?;
        if linked(&info) {
            // Someone keeps this folder elsewhere. Say so. Never follow it.
            inv.linked.push(child);
            continue;
        }
        if info.is_file() && !allowed(&child) {
            inv.unknown += noteworthy(&label) as u64;
        }
        if info.is_dir() {
            collect(root, &child, inv)?;
        } else if info.is_file() && allowed(&child) {
            inv.bytes = inv.bytes.checked_add(info.len()).ok_or(SOURCE_CHANGED)?;
            inv.files.push(Entry {
                relative: child,
                length: info.len(),
                modified: info.modified().map_err(failure)?,
            });
        }
    }
    Ok(())
}
fn inventory(root: &Path) -> Result<Inventory> {
    let mut inv = Inventory::default();
    if directory(root)? {
        collect(root, Path::new(""), &mut inv)?;
        inv.files
            .sort_unstable_by(|a, b| a.relative.cmp(&b.relative));
        inv.linked.sort_unstable();
    }
    Ok(inv)
}

fn secret(v: &Value) -> bool {
    match v {
        Value::Object(map) => map.iter().any(|(k, v)| {
            let key = k.to_ascii_lowercase().replace(['_', '-'], "");
            if matches!(
                key.as_str(),
                "password"
                    | "passwd"
                    | "cookie"
                    | "cookies"
                    | "token"
                    | "accesstoken"
                    | "refreshtoken"
                    | "idtoken"
                    | "apikey"
                    | "clientsecret"
                    | "authorization"
                    | "streamkey"
                    | "privatekey"
                    | "secret"
                    | "bearer"
            ) {
                return !v.is_null() && !matches!(v.as_str(), Some("" | "********"));
            }
            secret(v)
        }),
        Value::Array(items) => items.iter().any(secret),
        _ => false,
    }
}
fn safe_vault(value: &Value) -> bool {
    let (Some(keys), Some(targets)) =
        (value["keys"].as_object(), value["destinations"].as_object())
    else {
        return false;
    };
    value.as_object().is_some_and(|v| v.len() == 2)
        && keys.values().all(|v| {
            v.as_str()
                .is_some_and(|s| crate::phase6::unprotect(s).is_ok())
        })
        && targets.values().all(|v| {
            !secret(v)
                && v["server_url"].as_str().is_some_and(|s| {
                    url::Url::parse(s).is_ok_and(|u| {
                        matches!(u.scheme(), "rtmp" | "rtmps")
                            && u.has_host()
                            && u.username().is_empty()
                            && u.password().is_none()
                            && u.query().is_none()
                            && u.fragment().is_none()
                    })
                })
        })
}

// A valid vault is copied verbatim, including the original encrypted key IDs.
// Never serialize decrypted channel credentials or arbitrary server receipts.
fn safe_document(path: &Path, bytes: &[u8]) -> bool {
    let label = path.to_string_lossy().to_ascii_lowercase();
    if ENCRYPTED.contains(&label.as_str()) {
        return std::str::from_utf8(bytes).is_ok_and(|s| crate::phase6::unprotect(s).is_ok());
    }
    if label.ends_with(".jsonl") {
        return bytes
            .split(|b| *b == b'\n')
            .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
            .all(|line| {
                serde_json::from_slice::<Value>(line).is_ok_and(|v| v.is_object() && !secret(&v))
            });
    }
    let Ok(doc) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    if label == VAULT {
        safe_vault(&doc)
    } else if label == SETTINGS {
        doc.is_object()
            && !secret(&doc)
            && ["layout", "shortcuts", "appearance", "movieShortcuts"]
                .iter()
                .all(|key| doc.get(*key).is_none_or(Value::is_object))
    } else {
        !secret(&doc)
    }
}

fn readback(path: &Path, buffer: &mut [u8]) -> Result<([u8; 32], u64)> {
    let mut file = read_file(path)?;
    let mut length = 0;
    let mut sum = Sha256::new();
    loop {
        let n = file.read(buffer).map_err(failure)?;
        if n == 0 {
            break;
        }
        sum.update(&buffer[..n]);
        length += n as u64;
    }
    Ok((sum.finalize().into(), length))
}

fn transfer(
    source: &Path,
    stage: &Path,
    entry: &Entry,
    buffer: &mut [u8],
    tick: &mut dyn FnMut(u64),
) -> Result<Option<[u8; 32]>> {
    let path = source.join(&entry.relative);
    let mut input = read_file(&path)?;
    let info = input.metadata().map_err(failure)?;
    if info.len() != entry.length || info.modified().map_err(failure)? != entry.modified {
        return Err(SOURCE_CHANGED.into());
    }
    let to = stage.join(&entry.relative);
    let label = entry.relative.to_string_lossy().to_ascii_lowercase();
    let document = label.ends_with(".json")
        || label.ends_with(".jsonl")
        || ENCRYPTED.contains(&label.as_str());
    let mut digest = Sha256::new();
    ensure(to.parent().ok_or(UNSAFE)?)?;
    let mut out;
    if document {
        if entry.length > LIMIT {
            return Ok(None);
        }
        let mut bytes = Vec::with_capacity(entry.length as usize);
        (&mut input)
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(failure)?;
        if bytes.len() as u64 != entry.length {
            return Err(SOURCE_CHANGED.into());
        }
        if !safe_document(&entry.relative, &bytes) {
            return Ok(None);
        }
        out = create(&to)?;
        digest.update(&bytes);
        out.write_all(&bytes).map_err(failure)?;
    } else {
        out = create(&to)?;
        let mut count = 0;
        loop {
            let size = input.read(buffer).map_err(failure)?;
            if size == 0 {
                break;
            }
            count += size as u64;
            if count > entry.length {
                return Err(SOURCE_CHANGED.into());
            }
            digest.update(&buffer[..size]);
            out.write_all(&buffer[..size]).map_err(failure)?;
            tick(size as u64);
        }
        if count != entry.length {
            return Err(SOURCE_CHANGED.into());
        }
    }
    if input
        .metadata()
        .and_then(|m| m.modified())
        .map_err(failure)?
        != entry.modified
    {
        return Err(SOURCE_CHANGED.into());
    }
    // The movie library uses the source timestamp and size to detect relinks.
    out.set_times(FileTimes::new().set_modified(entry.modified))
        .map_err(failure)?;
    out.sync_all().map_err(failure)?;
    drop(out);
    let hash: [u8; 32] = digest.finalize().into();
    if (hash, entry.length) != readback(&to, buffer)? {
        return Err(
            "The copied Studio file failed verification. No changes were made to your originals."
                .into(),
        );
    }
    Ok(Some(hash))
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        // Only our newly created random sibling. Never clean the legacy tree,
        // another process's directory, or a replaced link.
        if self
            .0
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with(STAGE))
            && directory(&self.0).is_ok_and(|ok| ok)
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

/// Remove what a killed copy left beside the Library. Only while holding the
/// library lock, so no other copy can be using one. The name must be exactly
/// ours and the folder must be a real one.
fn sweep(parent: &Path) {
    for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .and_then(|s| s.strip_prefix(STAGE))
            .is_some_and(|id| id.len() == 36 && Uuid::parse_str(id).is_ok());
        if ours && directory(&entry.path()).is_ok_and(|ok| ok) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Bytes this person can still write on the drive, if Windows says.
pub(crate) fn free(folder: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0u64;
        let known = unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } != 0;
        known.then_some(free)
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        None
    }
}

/// Free space for the copy plus a margin, so the disk is never filled.
fn room(parent: &Path, bytes: u64) -> Result<()> {
    let need = bytes.saturating_add((bytes / 20).max(64 * 1024 * 1024));
    if let Some(free) = free(parent).filter(|free| *free < need) {
        return Err(format!(
            "Free about {:.1} GB on this drive first.",
            (need - free) as f64 / 1e9 + 0.1
        ));
    }
    Ok(())
}

/// Move without ever replacing a file.
fn settle(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
        let (from, to) = (wide(from), wide(to));
        if unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(from, to)?;
        fs::remove_file(from)
    }
}

fn seal(value: &impl serde::Serialize) -> Value {
    json!(serde_json::to_string(value)
        .ok()
        .filter(|s| s.len() <= 512 * 1024)
        .and_then(|s| crate::phase6::protect(&s).ok()))
}
fn unseal<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_str(&crate::phase6::unprotect(value.as_str()?).ok()?).ok()
}
fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
/// What stayed behind on purpose, in plain words.
fn notes(source: &Path, inv: &Inventory, kept: usize) -> Vec<String> {
    let from = installation(source);
    let mut notes = Vec::new();
    for path in inv.linked.iter().take(20) {
        notes.push(format!(
            "“{}” in {from} is a linked folder or shortcut, so Studio didn’t copy it. Its files are still where they were.",
            path.display()
        ));
    }
    if inv.linked.len() > 20 {
        notes.push(format!("{} more links weren’t copied.", inv.linked.len() - 20));
    }
    if inv.unknown > 0 {
        notes.push(format!(
            "{} in {from} {} of a kind Studio doesn’t bring in. Keep that folder until you’ve checked it.",
            count(inv.unknown, "file", "files"),
            if inv.unknown == 1 { "is" } else { "are" }
        ));
    }
    if kept > 0 {
        notes.push(format!(
            "This library already had a different version of {}. Studio kept yours. The earlier {} still in {from}.",
            count(kept as u64, "file", "files"),
            if kept == 1 { "one is" } else { "ones are" }
        ));
    }
    notes
}

// Keep only fixed Studio labels in UI warnings. A skipped document can be
// restored into Library without touching its source. On Windows the receipt
// also retains an encrypted index of the affected relative paths, never
// document contents, tokens or project names in clear text.
fn group_label(relative: &Path) -> Option<&'static str> {
    let Component::Normal(first) = relative.components().next()? else {
        return None;
    };
    let name = first.to_str()?;
    [SETTINGS, VAULT]
        .into_iter()
        .chain(ENCRYPTED.iter().copied())
        .chain(DIRECTORIES.iter().copied())
        .find(|s| name.eq_ignore_ascii_case(s))
}
fn warnings(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|label| {
        let name = match *label {
            SETTINGS => "Preferences and shortcuts",
            VAULT => "Stream destinations and protected keys",
            "channel-youtube.dat" => "YouTube connection",
            "channel-kick.dat" => "Kick connection",
            "channel-twitch.dat" => "Twitch connection",
            "channel-discord.dat" => "Discord connection",
            "youtube-transfer.dat" => "Unfinished YouTube upload",
            "shots" => "Animation project metadata",
            "models" | "scans" => "3D model metadata",
            "movies" | "post" => "Movie metadata",
            "logiccut-jobs" => "Editing job metadata",
            "assistant" => "What the assistant remembers",
            _ => "Recording metadata",
        };
        format!("{name} could not be verified. The original is still available. Restore a trusted copy in the Studio library, then reopen Studio.")
    }).collect()
}

const RECEIPT_LIMIT: u64 = 2 * 1024 * 1024;
fn read_receipt(destination: &Path) -> Result<Value> {
    let file = read_file(&destination.join(RECEIPT))?;
    let data = serde_json::from_reader::<_,Value>(file.take(RECEIPT_LIMIT))
        .ok().filter(|v| v["schema"]==1 && v["status"]=="migrated")
        .ok_or("Studio could not verify its library receipt. Keep the old installation and restore the original receipt.")?;
    Ok(data)
}

enum Record {
    None,
    Good(Value),
    /// Can't be read right now. Leave it alone.
    Busy,
    Damaged,
}
fn record(destination: &Path) -> Record {
    let path = destination.join(RECEIPT);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Record::None,
        Err(_) => return Record::Busy,
        Ok(m) if linked(&m) || !m.is_file() => return Record::Damaged,
        Ok(_) => {}
    }
    match read_receipt(destination) {
        Ok(value) => Record::Good(value),
        Err(_) if read_file(&path).is_err() => Record::Busy,
        Err(_) => Record::Damaged,
    }
}
fn stamp(destination: &Path, name: &str, data: &Value) -> Result<()> {
    let temporary = destination.join(format!("{name}.{}.tmp", Uuid::new_v4()));
    let mut file = create(&temporary)?;
    let result = file
        .write_all(&serde_json::to_vec(data).map_err(|e| e.to_string())?)
        .and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temporary, destination.join(name)));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(failure)
}
/// The receipt only describes the library. Losing it must never close the
/// library. Put the damaged one aside and use its copy, or start a new one.
fn repair(destination: &Path) {
    let path = destination.join(RECEIPT);
    let aside = destination.join(format!(".studio-library-v1.damaged-{}.json", Uuid::new_v4()));
    if fs::rename(&path, aside).is_err() {
        return;
    }
    let copy = read_file(&destination.join(RECEIPT_COPY))
        .ok()
        .and_then(|f| serde_json::from_reader::<_, Value>(f.take(RECEIPT_LIMIT)).ok())
        .filter(|v| v["schema"] == 1 && v["status"] == "migrated");
    let data = copy.unwrap_or_else(|| {
        json!({"schema":1,"status":"migrated","source":null,"files":0,"bytes":0,"warnings":[],"skipped":[],"recovered":true})
    });
    let _ = stamp(destination, RECEIPT, &data);
}
/// Whether Studio already knows where this library came from.
pub fn settled(destination: &Path) -> bool {
    !matches!(record(destination), Record::None)
}
/// The older folder that this library was copied from, while it is there.
pub fn previous(destination: &Path) -> Option<PathBuf> {
    let source = PathBuf::from(read_receipt(destination).ok()?["source"].as_str()?);
    directory(&source).is_ok_and(|ok| ok).then_some(source)
}

fn restored(destination: &Path, relative: &Path) -> bool {
    if !allowed(relative) || !relative.components().all(|v|
        matches!(v,Component::Normal(n) if n.to_str().is_some_and(|s|safe_name(&s.to_ascii_lowercase()))))
    { return false; }
    let Ok(file) = read_file(&destination.join(relative)) else {
        return false;
    };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).is_ok()
        && bytes.len() as u64 <= LIMIT
        && safe_document(relative, &bytes)
}

fn current(destination: &Path) -> Result<Value> {
    if matches!(record(destination), Record::Damaged) {
        repair(destination);
    }
    let mut labels = Vec::new();
    let mut left: Vec<String> = Vec::new();
    match record(destination) {
        Record::Good(receipt) => {
        if receipt["recovered"] == true {
            left.push("The record of where this library came from was damaged. Studio set it aside and your projects are all here. If media from an earlier version is missing, relink it.".into());
        }
        if previous(destination).is_some() {
            left.extend(unseal::<Vec<String>>(&receipt["note_index"]).unwrap_or_default());
        }
        if metadata(&destination.join(RECEIPT_COPY)).is_ok_and(|m| m.is_none()) {
            let _ = stamp(destination, RECEIPT_COPY, &receipt);
        }
        let names = receipt["recovery_index"]
            .as_str()
            .and_then(|v| crate::phase6::unprotect(v).ok())
            .and_then(|v| serde_json::from_str::<Vec<PathBuf>>(&v).ok())
            .unwrap_or_default();
        for name in receipt["skipped"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let Some(label) = group_label(Path::new(name)).filter(|s| *s == name) else {
                continue;
            };
            if labels.contains(&label) {
                continue;
            }
            let ready = if DIRECTORIES.contains(&label) {
                let mut paths = names
                    .iter()
                    .filter(|p| group_label(p) == Some(label))
                    .peekable();
                paths.peek().is_some() && paths.all(|p| restored(destination, p))
            } else {
                restored(destination, Path::new(label))
            };
            if !ready {
                labels.push(label);
            }
        }
        }
        Record::Damaged | Record::Busy => left.push("Studio couldn’t read the record of where this library came from. Your projects are all here.".into()),
        Record::None => {}
    }
    Ok(
        json!({"status":"current","files":0,"bytes":0,"warnings":warnings(&labels),"skipped":labels,"notes":left}),
    )
}

fn populated(dest: &Path) -> Result<bool> {
    Ok(directory(dest)?
        && fs::read_dir(dest)
            .map_err(failure)?
            .next()
            .transpose()
            .map_err(failure)?
            .is_some())
}

fn publish(
    destination: &Path,
    source: &Path,
    inv: &Inventory,
    merge: bool,
    progress: &dyn Fn(u64, u64),
) -> Result<Value> {
    let parent = destination.parent().ok_or(UNSAFE)?;
    let staging = parent.join(format!("{STAGE}{}", Uuid::new_v4()));
    private_dir(&staging)?;
    let mut guard = Staging(staging);
    let stage = &guard.0;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut digest = Sha256::new();
    let mut skipped = Vec::new();
    let mut docs = Vec::new();
    let mut copied = Vec::new();
    let mut done = 0u64;
    for entry in &inv.files {
        let mut tick = |n| {
            done += n;
            progress(done, inv.bytes);
        };
        if let Some(hash) = transfer(source, stage, entry, &mut buffer, &mut tick)? {
            copied.push((entry, hash));
            let name = entry.relative.to_str().ok_or(UNSAFE)?;
            digest.update((name.len() as u64).to_le_bytes());
            digest.update(name.as_bytes());
            digest.update(entry.length.to_le_bytes());
            digest.update(hash);
            files += 1;
            bytes += entry.length;
        } else if let Some(label) = group_label(&entry.relative) {
            if !skipped.contains(&label) {
                skipped.push(label);
            }
            if DIRECTORIES.contains(&label) {
                docs.push(&entry.relative);
            }
        }
    }
    let kept = if merge {
        if inventory(source)? != *inv {
            return Err(SOURCE_CHANGED.into());
        }
        blend(destination, stage, &copied, &mut buffer)?
    } else {
        Vec::new()
    };
    let left = notes(source, inv, kept.len());
    let mut report = json!({
        "status":"migrated", "schema":1, "source":source, "files":files, "bytes":bytes,
        "warnings":warnings(&skipped), "skipped":skipped, "sha256":format!("{:x}",digest.finalize())
    });
    let mut marker_data = report.clone();
    report["notes"] = json!(left);
    if !docs.is_empty() {
        marker_data["recovery_index"] = seal(&docs);
    }
    if !left.is_empty() {
        marker_data["note_index"] = seal(&left);
    }
    if !kept.is_empty() {
        marker_data["kept_index"] = seal(&kept);
        // Without the list, a moved project could open a different file of
        // the same name. Its original path is still right.
        if marker_data["kept_index"].is_null() {
            marker_data["source"] = Value::Null;
        }
    }
    if merge {
        stamp(destination, RECEIPT_COPY, &marker_data)?;
        stamp(destination, RECEIPT, &marker_data)?;
        let mut merged = current(destination)?;
        merged["status"] = json!("migrated");
        merged["files"] = json!(files - kept.len() as u64);
        merged["bytes"] = json!(bytes);
        merged["notes"] = json!(left);
        return Ok(merged);
    }
    let receipt = serde_json::to_vec(&marker_data).map_err(|e| e.to_string())?;
    let mut marker = create(&stage.join(RECEIPT))?;
    marker
        .write_all(&receipt)
        .and_then(|_| marker.sync_all())
        .map_err(failure)?;
    drop(marker);
    let mut copy = create(&stage.join(RECEIPT_COPY))?;
    copy.write_all(&receipt).and_then(|_| copy.sync_all()).map_err(failure)?;
    drop(copy);
    if readback(&stage.join(RECEIPT), &mut buffer)?
        != (Sha256::digest(&receipt).into(), receipt.len() as u64)
        || inventory(source)? != *inv
        || populated(destination)?
    {
        return Err(SOURCE_CHANGED.into());
    }
    // Windows refuses to rename onto an empty directory. remove_dir only
    // succeeds if it is still completely empty, and never touches a source.
    let empty = directory(destination)?;
    if empty {
        fs::remove_dir(destination).map_err(failure)?;
    }
    if let Err(error) = fs::rename(stage, destination) {
        if empty {
            let _ = private_dir(destination);
        }
        return Err(failure(error));
    }
    guard.0.clear();
    Ok(report)
}

/// A project, shot or model is one folder. Its files belong together.
fn unit(relative: &Path) -> PathBuf {
    let parts = relative.components().count();
    relative.components().take(if parts > 2 { 2 } else { parts }).collect()
}
/// Put verified files into a library that is already in use. A project that
/// exists in both and differs stays exactly as it is. Returns what was kept.
/// Running it again after an interruption finishes the job.
fn blend(
    destination: &Path,
    stage: &Path,
    copied: &[(&Entry, [u8; 32])],
    buffer: &mut [u8],
) -> Result<Vec<PathBuf>> {
    let same = |entry: &Entry, hash: &[u8; 32], buffer: &mut [u8]| -> Option<bool> {
        match fs::symlink_metadata(destination.join(&entry.relative)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Ok(m) if m.is_file() && !linked(&m) && m.len() == entry.length => Some(
                readback(&destination.join(&entry.relative), buffer)
                    .is_ok_and(|(found, _)| found == *hash),
            ),
            _ => Some(false),
        }
    };
    let mut theirs = HashSet::new();
    let mut present = HashSet::new();
    for (entry, hash) in copied {
        match same(entry, hash, buffer) {
            Some(true) => {
                present.insert(&entry.relative);
            }
            Some(false) => {
                theirs.insert(unit(&entry.relative));
            }
            None => {}
        }
    }
    let mut kept = Vec::new();
    for (entry, _) in copied {
        if present.contains(&entry.relative) {
            continue;
        }
        let to = destination.join(&entry.relative);
        if theirs.contains(&unit(&entry.relative)) || ensure(to.parent().ok_or(UNSAFE)?).is_err() {
            kept.push(entry.relative.clone());
            continue;
        }
        if let Err(error) = settle(&stage.join(&entry.relative), &to) {
            if fs::symlink_metadata(&to).is_err() {
                return Err(failure(error));
            }
            kept.push(entry.relative.clone());
        }
    }
    Ok(kept)
}

#[cfg(test)]
fn prepare(
    destination: &Path,
    candidates: &[PathBuf],
    choose: impl FnOnce(&[Candidate]) -> Result<Choice>,
) -> Result<Value> {
    open(destination, candidates, None, &|_, _| {}, |options, _| choose(options))
}

struct Found {
    options: Vec<Candidate>,
    inventories: Vec<Inventory>,
    problems: Vec<String>,
}
/// One old version that can't be used must not hide the others or keep
/// Studio closed.
fn scan(candidates: &[PathBuf], final_root: &Path) -> Result<Found> {
    let mut found = Found {
        options: Vec::new(),
        inventories: Vec::new(),
        problems: Vec::new(),
    };
    let mut seen = HashSet::new();
    for path in candidates {
        let name = installation(path);
        match directory(path) {
            Ok(false) => continue,
            Ok(true) => {}
            Err(_) => {
                if path.exists() {
                    found.problems.push(format!("The library in {name} is a linked folder, so Studio didn’t bring it in. Its files are still where they were."));
                }
                continue;
            }
        }
        let root = path.canonicalize().map_err(failure)?;
        if root == final_root || !seen.insert(root.clone()) {
            continue;
        }
        if root.starts_with(final_root) || final_root.starts_with(&root) {
            return Err("Studio needs a library folder outside its old installation.".into());
        }
        let inv = match inventory(path) {
            Ok(inv) => inv,
            Err(reason) => {
                found.problems.push(format!("Studio couldn’t read the library in {name}. {reason}"));
                continue;
            }
        };
        if inv.files.is_empty() {
            found.problems.extend(notes(path, &inv, 0));
            continue;
        }
        found.options.push(Candidate {
            path: path.clone(),
            files: inv.files.len() as u64,
            bytes: inv.bytes,
            changed: inv.files.iter().map(|f| f.modified).max(),
        });
        found.inventories.push(inv);
    }
    Ok(found)
}

/// Both destination and candidate paths identify the actual storage directories
/// (e.g. .../Library and .../target), not their application roots. `named` is
/// the version someone asked for: it is copied, or this fails. The callback
/// runs when several versions exist, or when the library already has files (its
/// second argument).
pub fn open(
    destination: &Path,
    candidates: &[PathBuf],
    named: Option<&Path>,
    progress: &dyn Fn(u64, u64),
    choose: impl FnOnce(&[Candidate], bool) -> Result<Choice>,
) -> Result<Value> {
    let known = |destination: &Path| -> Result<Option<Value>> {
        if !populated(destination)? {
            return Ok(None);
        }
        if matches!(record(destination), Record::Damaged) {
            repair(destination);
        }
        match (record(destination), named) {
            (Record::None, _) => Ok(None),
            (Record::Good(receipt), Some(wanted)) => match receipt["source"].as_str() {
                None => Ok(None),
                Some(source) if plain(Path::new(source)) == plain(wanted) => {
                    current(destination).map(Some)
                }
                Some(source) => Err(format!(
                    "This library already came from {}. Studio didn’t copy {}.",
                    installation(Path::new(source)),
                    installation(wanted)
                )),
            },
            (_, Some(wanted)) => Err(format!(
                "Studio can’t read its library record right now, so it didn’t copy {}. Try again.",
                installation(wanted)
            )),
            _ => current(destination).map(Some),
        }
    };
    if let Some(report) = known(destination)? {
        return Ok(report);
    }
    let parent = destination.parent().ok_or(UNSAFE)?;
    for root in candidates {
        if plain(root) != plain(destination)
            && (plain(destination).starts_with(plain(root))
                || plain(root).starts_with(plain(destination)))
        {
            return Err("Studio needs a library folder outside its old installation.".into());
        }
    }
    ensure(parent)?;
    let lockfile = parent.join(".logiccut-library.lock");
    if metadata(&lockfile)?.is_some_and(|m| !m.is_file()) {
        return Err(UNSAFE.into());
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lockfile)
        .map_err(failure)?;
    lock.try_lock().map_err(|_| {
        "Another Studio window is preparing the library. Open Studio again when it finishes."
    })?;
    if let Some(report) = known(destination)? {
        return Ok(report);
    }
    let filled = populated(destination)?;
    sweep(parent);
    let final_root = parent
        .canonicalize()
        .map_err(failure)?
        .join(destination.file_name().ok_or(UNSAFE)?);
    let Found {
        options,
        inventories,
        mut problems,
    } = scan(candidates, &final_root)?;
    // Open the library as it is. Without a receipt Studio looks again next time.
    let unchanged = |notes: Vec<String>| -> Result<Value> {
        let mut report = if filled {
            current(destination)?
        } else {
            if !directory(destination)? {
                private_dir(destination)?;
            }
            json!({"status":"empty","files":0,"bytes":0,"warnings":[],"skipped":[]})
        };
        report["notes"] = json!(notes);
        Ok(report)
    };
    let choice = if let Some(wanted) = named {
        Choice::Copy(
            options
                .iter()
                .position(|c| c.path == wanted)
                .ok_or_else(|| {
                    format!(
                        "Studio didn’t copy anything from {}. {}",
                        installation(wanted),
                        if problems.is_empty() {
                            "It has no projects or recordings.".into()
                        } else {
                            problems.join(" ")
                        }
                    )
                })?,
        )
    } else {
        match options.len() {
            0 => return unchanged(problems),
            1 if !filled => Choice::Copy(0),
            _ => choose(&options, filled)?,
        }
    };
    let index = match choice {
        Choice::Copy(index) => index,
        Choice::Fresh => {
            if !directory(destination)? {
                private_dir(destination)?;
            }
            stamp(
                destination,
                RECEIPT,
                &json!({"schema":1,"status":"migrated","source":null,"files":0,"bytes":0,"warnings":[],"skipped":[],"fresh":true}),
            )?;
            return current(destination);
        }
        Choice::Later => {
            let names: Vec<_> = options.iter().map(Candidate::name).collect();
            problems.push(format!(
                "Projects and recordings from an earlier version are still in {}. Studio will ask again next time.",
                names.join(", ")
            ));
            return unchanged(problems);
        }
    };
    let source = options
        .get(index)
        .ok_or("Choose one of the listed Studio libraries.")?;
    if let Err(short) = room(parent, source.bytes) {
        let reason = format!(
            "There isn’t enough space to bring in {}. {short} The originals are untouched.",
            source.name()
        );
        if named.is_some() {
            return Err(reason);
        }
        problems.push(reason);
        return unchanged(problems);
    }
    let mut report = publish(
        destination,
        &source.path,
        &inventories[index],
        filled,
        progress,
    )?;
    if let Some(notes) = report["notes"].as_array_mut() {
        notes.extend(problems.into_iter().map(Value::String));
    }
    Ok(report)
}

// Windows canonicalization can add an extended drive prefix which the native
// recording boundary deliberately rejects. Keep project paths in drive form.
fn plain(path: &Path) -> &Path {
    #[cfg(windows)]
    if let Some(s) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        return Path::new(s);
    }
    path
}
struct Move<'a> {
    base: &'a Path,
    old: &'a Path,
    /// Not copied, because the library had its own file under that name.
    kept: HashSet<String>,
}
fn folded(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}
fn relocated(map: &Move, value: &str) -> Option<String> {
    let (base, old) = (map.base, map.old);
    let url = if value.starts_with("file:") {
        Some(url::Url::parse(value).ok()?)
    } else {
        None
    };
    let file = match &url {
        Some(u) => u.to_file_path().ok()?,
        None => PathBuf::from(value),
    };
    let rel = plain(&file).strip_prefix(plain(old)).ok()?;
    if !allowed(rel) || !rel.components().all(|component| {
        matches!(component, Component::Normal(n) if n.to_str().is_some_and(|s|safe_name(&s.to_ascii_lowercase())))
    }) || rel.components().count() < 2 || map.kept.contains(&folded(rel)) { return None; }
    let target = plain(base).join(rel);
    if !directory(target.parent()?).ok()? || !metadata(&target).ok()??.is_file() {
        return None;
    }
    if url.is_some() {
        Some(url::Url::from_file_path(target).ok()?.to_string())
    } else {
        target.into_os_string().into_string().ok()
    }
}
fn map_references(data: &mut Value, moved: &Move, field: &str) {
    match data {
        Value::Object(map) => {
            let mut rebound = false;
            for (key, child) in map.iter_mut() {
                if key == "path" && child.is_string() {
                    if let Some(path) = child.as_str().and_then(|s| relocated(moved, s)) {
                        *child = Value::String(path);
                        rebound = true;
                    }
                } else {
                    let field = if field == "playlist" && key == "value" {
                        "file"
                    } else {
                        key.as_str()
                    };
                    map_references(child, moved, field);
                }
            }
            // A media ticket is bound to the exact original path. The normal
            // generated-media check reauthorizes the verified local copy.
            if rebound {
                map.remove("grant");
            }
        }
        Value::Array(items) => {
            for item in items {
                map_references(item, moved, field);
            }
        }
        Value::String(s)
            if matches!(
                field,
                "file"
                    | "local_file"
                    | "playlist"
                    | "files"
                    | "media"
                    | "filename"
                    | "filePath"
                    | "localPath"
                    | "image"
                    | "url"
                    | "uri"
                    | "asset"
                    | "lut_file"
                    | "file_path"
                    | "output_path"
                    | "recording"
                    | "manifest_path"
                    | "source_path"
                    | "music_path"
                    | "audioPath"
                    | "audio_path"
                    | "outputPath"
                    | "manifestPath"
                    | "recordingPath"
                    | "sourcePath"
                    | "previewPath"
                    | "video_path"
                    | "media_path"
                    | "image_path"
                    | "lut_path"
            ) =>
        {
            if let Some(path) = relocated(moved, s) {
                *s = path;
            }
        }
        _ => {}
    }
}

/// Run only after decrypting a local production or reading its take manifest.
/// No mutation of the saved revision, no fallback search and no directory grants.
pub fn rebase(destination: &Path, data: &mut Value) {
    let Ok(summary) = read_receipt(destination) else {
        return;
    };
    let Some(source) = summary["source"]
        .as_str()
        .map(Path::new)
        .filter(|p| p.is_absolute())
    else {
        return;
    };
    let kept = &summary["kept_index"];
    let names = if kept.is_null() {
        Some(Vec::new())
    } else {
        unseal::<Vec<PathBuf>>(kept)
    };
    let Some(names) = names else {
        return;
    };
    let moved = Move {
        base: destination,
        old: source,
        kept: names.iter().map(|p| folded(p)).collect(),
    };
    map_references(data, &moved, "");
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn put(dir: &Path, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let p = dir.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn only_work_is_copied_and_relaunch_does_not_overwrite() {
        let t = tempdir().unwrap();
        let old = t.path().join("portable/target");
        let dest = t.path().join("user/Library");
        let source = put(&old, "recordings/Scene 01.mp4", vec![0x36u8; 1_048_581]);
        let stamp = source.metadata().unwrap().modified().unwrap();
        put(
            &old,
            SETTINGS,
            br#"{"layout":{"left":276},"shortcuts":{"ai":"Ctrl+L"}}"#,
        );
        put(&old, "productions/demo/working.lcs", b"opaque project");
        put(&old, "productions/demo/version.lcs", b"first revision");
        put(&old, "shots/abc/shot.blend", b"master");
        put(&old, "models/abc/base-0.data", b"model");
        for name in [
            "Codex/auth.json",
            "phase6-server.json",
            "release/foo.dll",
            "debug/build.log",
            "recordings/hidden/auth.json",
            "shots/abc/sandbox/user.json",
            ".connected-apps/active.json",
            "recordings/file.exe",
            "productions/demo/writer.lock",
            "shots/abc/.cache/loader.py",
        ] {
            put(&old, name, b"{}");
        }
        fs::create_dir_all(&dest).unwrap();
        let report = prepare(&dest, &[old.clone(), old.clone()], |_| {
            panic!("duplicate candidate")
        })
        .unwrap();
        assert_eq!(report["files"], 6);
        assert_eq!(report["status"], "migrated");
        assert_eq!(report["warnings"], json!([]));
        assert_eq!(report["sha256"].as_str().unwrap().len(), 64);
        let copied = dest.join("recordings/Scene 01.mp4");
        assert_eq!(fs::read(&source).unwrap(), fs::read(&copied).unwrap());
        assert_eq!(copied.metadata().unwrap().modified().unwrap(), stamp);
        assert!(dest.join("productions/demo/version.lcs").is_file());
        assert!(!dest.join("Codex").exists());
        assert!(!dest.join("phase6-server.json").exists());
        assert!(!dest.join("debug").exists());
        assert!(!dest.join("recordings/hidden/auth.json").exists());
        assert!(!dest.join("shots/abc/sandbox").exists());
        fs::write(&copied, b"edit").unwrap();
        assert_eq!(source.metadata().unwrap().len(), 1_048_581);
        put(&dest, VAULT, b"newer settings");
        put(&old, VAULT, b"old settings");
        assert_eq!(
            prepare(&dest, &[old], |_| panic!()).unwrap()["status"],
            "current"
        );
        assert_eq!(fs::read(&copied).unwrap(), b"edit");
        assert_eq!(fs::read(dest.join(VAULT)).unwrap(), b"newer settings");
    }

    #[test]
    fn several_previews_require_a_real_choice_and_restore_only_known_files() {
        let t = tempdir().unwrap();
        let old = t.path().join("old/target");
        let newer = t.path().join("newer/target");
        let target = t.path().join("user/Library");
        put(&old, "recordings/main.mkv", b"wrong take");
        let original = put(&newer, "recordings/main.mkv", b"right take");
        let roots = [old.clone(), newer.clone()];
        assert!(prepare(&target, &roots, |_| Ok(Choice::Copy(9))).is_err());
        assert!(!target.exists());
        let later = prepare(&target, &roots, |_| Ok(Choice::Later)).unwrap();
        assert!(later["notes"][0].as_str().unwrap().contains("old, newer"));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        prepare(&target, &roots, |views| {
            assert_eq!(views.len(), 2);
            assert_eq!(views[1].files, 1);
            assert_eq!(views[1].bytes, 10);
            Ok(Choice::Copy(1))
        })
        .unwrap();
        let copied = target.join("recordings/main.mkv");
        assert_eq!(fs::read(&copied).unwrap(), b"right take");
        let external = t.path().join("artist.wav");
        let traversal = newer.join("recordings/../recordings/main.mkv");
        let mut data = json!({
            "edit":{"assets":[{"path":original,"grant":"old"},{"path":external,"grant":"unchanged"},
                       {"path":traversal},{"path":old.join("recordings/main.mkv")}]},
            "sceneCollection":{"settings":{"local_file":original,"title":original}},
            "missing":{"path":newer.join("recordings/missing.mp4")}
        });
        rebase(&target, &mut data);
        let assets = &data["edit"]["assets"];
        assert_eq!(assets[0], json!({"path":copied}));
        assert_eq!(assets[1], json!({"path":external,"grant":"unchanged"}));
        assert_eq!(assets[2]["path"], json!(traversal));
        assert_eq!(assets[3]["path"], json!(old.join("recordings/main.mkv")));
        assert_eq!(
            data["sceneCollection"]["settings"]["local_file"],
            json!(copied)
        );
        assert_eq!(
            data["sceneCollection"]["settings"]["title"],
            json!(original)
        );
        assert_eq!(
            data["missing"]["path"],
            json!(newer.join("recordings/missing.mp4"))
        );
    }

    #[test]
    fn a_damaged_receipt_never_closes_the_library() {
        let t = tempdir().unwrap();
        let old = t.path().join("old/target");
        let dest = t.path().join("user/Library");
        let media = put(&old, "recordings/a.mkv", b"take");
        prepare(&dest, std::slice::from_ref(&old), |_| panic!()).unwrap();
        let good = fs::read(dest.join(RECEIPT)).unwrap();
        for bad in [vec![], good[..good.len() / 2].to_vec(), vec![0; good.len()]] {
            fs::write(dest.join(RECEIPT), &bad).unwrap();
            let report = prepare(&dest, std::slice::from_ref(&old), |_| panic!("asked again")).unwrap();
            assert_eq!(report["status"], "current");
            // Its copy still knows where moved media came from.
            assert_eq!(fs::read(dest.join(RECEIPT)).unwrap(), good);
            let mut project = json!({"path":media});
            rebase(&dest, &mut project);
            assert_eq!(project["path"], json!(dest.join("recordings/a.mkv")));
        }
        fs::write(dest.join(RECEIPT), b"").unwrap();
        fs::write(dest.join(RECEIPT_COPY), b"").unwrap();
        let report = prepare(&dest, std::slice::from_ref(&old), |_| panic!("asked again")).unwrap();
        assert!(report["notes"][0].as_str().unwrap().contains("damaged"));
        assert_eq!(fs::read(dest.join("recordings/a.mkv")).unwrap(), b"take");
        // Nothing that was damaged is thrown away.
        let aside = fs::read_dir(&dest).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".damaged-")).count();
        assert_eq!(aside, 4);
        // Naming the old version brings back the record without a second copy.
        let again = open(&dest, std::slice::from_ref(&old), Some(&old), &|_, _| {}, |_, _| panic!()).unwrap();
        assert_eq!(again["notes"], json!([]));
        assert_eq!(previous(&dest), Some(old));
    }

    #[cfg(windows)]
    #[test]
    fn a_linked_folder_is_skipped_and_named() {
        let t = tempdir().unwrap();
        let far = t.path().join("far");
        put(&far, "x.mkv", b"elsewhere");
        let junction = |link: &Path| {
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"])
                .arg(link.to_string_lossy().replace('/', "\\")).arg(&far).output().unwrap().status.success());
        };
        let good = t.path().join("good/target");
        put(&good, "recordings/a.mkv", b"take");
        junction(&good.join("movies"));
        // An older version that is nothing but a link does not count as one.
        let other = t.path().join("other/target");
        junction(&other.join("recordings"));
        let whole = t.path().join("whole/target");
        junction(&whole);
        let dest = t.path().join("user/Library");
        let report = prepare(&dest, &[other.clone(), whole.clone(), good], |_| panic!("asked")).unwrap();
        assert_eq!(report["files"], 1);
        let text = report["notes"].to_string();
        for part in ["movies” in good", "recordings” in other", "library in whole"] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!dest.join("movies").exists());
        assert_eq!(fs::read(far.join("x.mkv")).unwrap(), b"elsewhere");
        // Studio still opens when that is all there is, and naming it fails.
        let empty = t.path().join("second/Library");
        assert!(open(&empty, std::slice::from_ref(&other), Some(&other), &|_, _| {}, |_, _| panic!()).is_err());
        let report = prepare(&empty, &[other, whole], |_| panic!()).unwrap();
        assert_eq!(report["status"], "empty");
        assert_eq!(report["notes"].as_array().unwrap().len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn a_library_in_use_is_offered_older_work_and_keeps_its_own() {
        let t = tempdir().unwrap();
        let old = t.path().join("old/target");
        let dest = t.path().join("user/Library");
        let clash = put(&old, "recordings/a.mkv", b"older take");
        let fresh = put(&old, "recordings/b.mkv", b"only there");
        put(&old, "recordings/same.mkv", b"same");
        put(&old, "productions/one/working.lcs", b"older");
        put(&old, "productions/one/version.lcs", b"history");
        put(&old, "productions/two/working.lcs", b"two");
        put(&old, SETTINGS, b"{}");
        put(&dest, "recordings/a.mkv", b"my take");
        put(&dest, "recordings/same.mkv", b"same");
        put(&dest, "productions/one/working.lcs", b"newer");
        put(&dest, SETTINGS, br#"{"layout":{}}"#);
        let later = prepare(&dest, std::slice::from_ref(&old), |_| Ok(Choice::Later)).unwrap();
        assert!(later["notes"][0].as_str().unwrap().contains("ask again"));
        assert!(!dest.join("recordings/b.mkv").exists());
        let report = open(&dest, std::slice::from_ref(&old), None, &|_, _| {}, |items, filled| {
            assert!(filled && items.len() == 1);
            Ok(Choice::Copy(0))
        }).unwrap();
        assert_eq!(report["status"], "migrated");
        assert!(report["notes"][0].as_str().unwrap().contains("4 files"), "{report}");
        for (name, data) in [
            ("recordings/a.mkv", "my take"),
            ("recordings/b.mkv", "only there"),
            ("productions/one/working.lcs", "newer"),
            ("productions/two/working.lcs", "two"),
            (SETTINGS, r#"{"layout":{}}"#),
        ] {
            assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), data);
        }
        // Another project's history is not mixed into yours.
        assert!(!dest.join("productions/one/version.lcs").exists());
        // A moved project never opens a different take of the same name.
        let mut project = json!({"a":{"path":clash},"b":{"path":fresh}});
        rebase(&dest, &mut project);
        assert_eq!(project["a"]["path"], json!(clash));
        assert_eq!(project["b"]["path"], json!(dest.join("recordings/b.mkv")));
        let next = prepare(&dest, std::slice::from_ref(&old), |_| panic!("asked again")).unwrap();
        assert_eq!(next["notes"], report["notes"]);
        assert!(!fs::read_to_string(dest.join(RECEIPT)).unwrap().contains("a.mkv"));
        assert_eq!(fs::read_dir(dest.parent().unwrap()).unwrap().count(), 2);
        assert_eq!(fs::read(&clash).unwrap(), b"older take");
        // A version that was asked for is copied, or it is an error.
        let other = t.path().join("other/target");
        put(&other, "recordings/c.mkv", b"c");
        assert!(open(&dest, std::slice::from_ref(&other), Some(&other), &|_, _| {}, |_, _| panic!()).is_err());
    }

    #[test]
    fn starting_empty_is_remembered_and_the_newest_version_is_suggested() {
        let t = tempdir().unwrap();
        let older = t.path().join("older/target");
        let newer = t.path().join("newer/target");
        let first = put(&older, "recordings/a.mkv", b"a");
        put(&newer, "recordings/b.mkv", b"b");
        let past = SystemTime::now() - std::time::Duration::from_secs(9000);
        File::options().write(true).open(first).unwrap()
            .set_times(FileTimes::new().set_modified(past)).unwrap();
        let roots = [older, newer.clone()];
        let dest = t.path().join("user/Library");
        prepare(&dest, &roots, |items| {
            assert_eq!(suggested(items), 1);
            assert_eq!(items[1].name(), "newer");
            Ok(Choice::Fresh)
        }).unwrap();
        assert!(!dest.join("recordings").exists());
        assert_eq!(prepare(&dest, &roots, |_| panic!("asked again")).unwrap()["notes"], json!([]));
        // Changing your mind is still possible.
        open(&dest, &roots, Some(&newer), &|_, _| {}, |_, _| panic!()).unwrap();
        assert!(dest.join("recordings/b.mkv").is_file());
    }

    #[test]
    fn leftovers_are_removed_and_unknown_files_are_counted() {
        let t = tempdir().unwrap();
        let old = t.path().join("old/target");
        let dest = t.path().join("user/Library");
        put(&old, "recordings/a.mkv", b"take");
        for name in ["recordings/notes.txt", "recordings/a.chapters", "recordings/.hidden.mkv", "my-stuff/x.mkv", "loose.mkv"] {
            put(&old, name, b"data");
        }
        for name in ["release/app.exe", "recordings/x.lock", "phase6-server.json"] {
            put(&old, name, b"{}");
        }
        let parent = dest.parent().unwrap();
        let killed = parent.join(format!("{STAGE}{}", Uuid::new_v4()));
        put(&killed, "recordings/half.mkv", b"half");
        let mine = put(parent, ".logiccut-library-notes/keep.txt", b"keep");
        let seen = std::cell::Cell::new((0, 0));
        let report = open(&dest, &[old], None, &|a, b| seen.set((a, b)), |_, _| panic!()).unwrap();
        assert!(!killed.exists() && mine.exists());
        assert_eq!(seen.get(), (4, 4));
        let note = report["notes"][0].as_str().unwrap();
        assert!(note.starts_with("5 files in old are"), "{note}");
        assert!(room(parent, 1).is_ok());
        #[cfg(windows)]
        assert!(room(parent, u64::MAX / 2).is_err());
    }

    #[test]
    fn no_publication_if_the_source_changes() {
        let t = tempdir().unwrap();
        let old = t.path().join("old");
        let dest = t.path().join("Library");
        let media = put(&old, "recordings/tmp.wav", b"first");
        let initial = inventory(&old).unwrap();
        fs::write(&media, b"growing take").unwrap();
        assert!(publish(&dest, &old, &initial, false, &|_, _| {}).is_err());
        assert_eq!(fs::read(&media).unwrap(), b"growing take");
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn credentials_are_never_copied_as_plaintext() {
        let t = tempdir().unwrap();
        let old = t.path().join("old");
        let dest = t.path().join("Library");
        put(
            &old,
            VAULT,
            br#"{"keys":{"test":"plain"},"destinations":{}}"#,
        );
        put(&old, SETTINGS, br#"{"nested":{"access_token":"plain"}}"#);
        put(&old, "channel-twitch.dat", br#"{"token":"plain"}"#);
        put(&old, "recordings/info.json", br#"{"streamKey":"plain"}"#);
        put(&old, "recordings/main.mov", b"keep");
        let r = prepare(&dest, &[old], |_| panic!()).unwrap();
        assert_eq!(r["files"], 1);
        assert!(r["warnings"][0].is_string());
        assert!(!dest.join(VAULT).exists());
        assert!(!dest.join(SETTINGS).exists());
        assert!(!dest.join("channel-twitch.dat").exists());
        assert!(!dest.join("recordings/info.json").exists());
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_vault_and_connected_channel_remain_identical() {
        let t = tempdir().unwrap();
        let old = t.path().join("old");
        let dest = t.path().join("Library");
        let cipher = crate::phase6::protect("test-only").unwrap();
        let vault = json!({"keys":{"id":cipher},"destinations":{
            "id":{"server_url":"rtmps://example.invalid/stream","stream_key":"********","key_present":true}
        }}).to_string();
        put(&old, VAULT, &vault);
        put(&old, "channel-youtube.dat", &cipher);
        let summary = prepare(&dest, std::slice::from_ref(&old), |_| panic!()).unwrap();
        assert_eq!(summary["files"], 2);
        assert_eq!(fs::read_to_string(dest.join(VAULT)).unwrap(), vault);
        assert_eq!(
            fs::read_to_string(dest.join("channel-youtube.dat")).unwrap(),
            cipher
        );
        assert_eq!(fs::read_to_string(old.join(VAULT)).unwrap(), vault);
        assert!(!summary.to_string().contains("test-only"));
    }

    #[test]
    fn restarts_distinguish_uncertain_preferences_and_keys_without_private_filenames() {
        let t = tempdir().unwrap();
        let old = t.path().join("portable/target");
        let dest = t.path().join("user/Library");
        put(&old, SETTINGS, br#"{"password":"private"}"#);
        put(
            &old,
            VAULT,
            br#"{"keys":{"x":"private"},"destinations":{}}"#,
        );
        put(
            &old,
            "shots/confidential-film/request.json",
            br#"{"token":"private"}"#,
        );
        put(&old, "shots/another-shot/request.json", b"corrupt");
        put(&old, "recordings/keep.mkv", b"keep");
        let first = prepare(&dest, &[old], |_| panic!()).unwrap();
        let labels = first["skipped"].as_array().unwrap();
        for name in [SETTINGS, VAULT, "shots"] {
            assert!(labels.contains(&json!(name)));
        }
        assert_eq!(first["warnings"].as_array().unwrap().len(), 3);
        let marker = fs::read_to_string(dest.join(RECEIPT)).unwrap();
        assert!(!marker.contains("confidential-film"));
        assert!(!marker.contains("private"));
        let reopen = || prepare(&dest, &[], |_| panic!()).unwrap();
        assert_eq!(reopen()["skipped"], first["skipped"]);
        assert_eq!(reopen()["warnings"], first["warnings"]);
        put(&dest, SETTINGS, br#"{"layout":false}"#);
        assert_eq!(reopen()["skipped"], first["skipped"]);
        put(&dest, SETTINGS, br#"{"layout":{},"shortcuts":{}}"#);
        let pending = reopen();
        assert!(!pending["skipped"]
            .as_array()
            .unwrap()
            .contains(&json!(SETTINGS)));
        assert!(pending["skipped"]
            .as_array()
            .unwrap()
            .contains(&json!(VAULT)));
        put(&dest, VAULT, br#"{"keys":{},"destinations":{}}"#);
        put(&dest, "shots/confidential-film/request.json", b"{}");
        assert_eq!(reopen()["skipped"], json!(["shots"]));
        #[cfg(windows)]
        {
            put(&dest, "shots/another-shot/request.json", b"{}");
            let done = reopen();
            assert_eq!(done["skipped"], json!([]));
            assert_eq!(done["warnings"], json!([]));
        }
    }

    #[test]
    fn captures_animation_models_and_custom_hotkeys_stay_editable() {
        let t = tempdir().unwrap();
        let old = t.path().join("old/target");
        let dest = t.path().join("user/Library");
        let files = [
            "shots/shot/request.json",
            "shots/shot/job.json",
            "shots/shot/scene.json",
            "shots/shot/preview-index.json",
            "shots/shot/frame-log.jsonl",
            "shots/shot/frames/take-00001.png",
            "shots/shot/poses.json",
            "shots/shot/cast.json",
            "shots/shot/actor-face.wav",
            "shots/shot/asset-set.surface.json",
            "shots/shot/artist.blend",
            "shots/shot/working.blend",
            "shots/shot/shot.blend",
            "shots/shot/scene.glb",
            "shots/shot/take.mov",
            "shots/shot/asset-set.lcm",
            "models/actor/base-0.data",
            "models/actor/model.json",
            "models/actor/geometry.lcm",
            "models/actor/viewport.lcm",
            "scans/model.ply",
            "models/actor/coordinates.f32",
            "takes/01/camera.mkv",
            "takes/01/take.studio.json",
            "takes/01/voice.wav",
            "recordings/Secret location.mkv",
            "movies/01/Cut.aaf",
            "movies/01/Cut.lcmovie",
            "looks/custom.cube",
            "isolated/session/track.mka",
        ];
        for f in files {
            put(&old, f, b"{}");
        }
        let settings =
            json!({"layout":{"left":224},"shortcuts":{"scene_text":"T","stream":"Ctrl+Shift+S"},
            "movieShortcuts":{"split":"Ctrl+Shift+F7"},"workspaceSlots":[{"name":"Rig"}]})
            .to_string();
        put(&old, SETTINGS, &settings);
        put(&old, "shots/shot/worker.py", b"ignore");
        put(&old, "shots/shot/sandbox/bin/module.dll", b"ignore");
        put(&old, "shots/shot/progress.json", b"{}");
        put(&old, "shots/shot/poster.part.png", b"ignore");
        let report = prepare(&dest, std::slice::from_ref(&old), |_| panic!()).unwrap();
        assert_eq!(report["skipped"], json!([]));
        assert_eq!(report["files"], files.len() + 1);
        for f in files {
            assert_eq!(fs::read(dest.join(f)).unwrap(), b"{}");
        }
        assert_eq!(fs::read_to_string(dest.join(SETTINGS)).unwrap(), settings);
        assert!(!dest.join("shots/shot/worker.py").exists());
        let original = old.join("takes/01/camera.mkv");
        let external = t.path().join("operator/footage.mov");
        let mut project = json!({"session":{"manifest_path":old.join("takes/01/take.studio.json")},
            "edit":{"movie":{"assets":[{"path":original,"grant":"old"}]},
            "script":{"title":"Act I","text":original,"value":original,"audio_path":old.join("takes/01/voice.wav")}},
            "sceneCollection":{"playlist":[{"value":original},{"value":external}],"local_file":old.join("shots/shot/take.mov")}});
        rebase(&dest, &mut project);
        assert_eq!(
            project["session"]["manifest_path"],
            json!(dest.join("takes/01/take.studio.json"))
        );
        assert_eq!(
            project["edit"]["movie"]["assets"][0],
            json!({"path":dest.join("takes/01/camera.mkv")})
        );
        assert_eq!(project["edit"]["script"]["text"], json!(original));
        assert_eq!(project["edit"]["script"]["value"], json!(original));
        assert_eq!(
            project["edit"]["script"]["audio_path"],
            json!(dest.join("takes/01/voice.wav"))
        );
        assert_eq!(
            project["sceneCollection"]["playlist"][0]["value"],
            json!(dest.join("takes/01/camera.mkv"))
        );
        assert_eq!(
            project["sceneCollection"]["playlist"][1]["value"],
            json!(external)
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_and_nested_destination_are_rejected() {
        use std::os::unix::fs::symlink;
        let t = tempdir().unwrap();
        let old = t.path().join("old");
        let dest = t.path().join("Library");
        put(&old, "recordings/main.mov", b"keep");
        assert!(prepare(&old.join("new"), &[old.clone()], |_| panic!()).is_err());
        let other = put(t.path(), "other/secret.mov", b"private");
        symlink(other, old.join("recordings/link.mov")).unwrap();
        let report = prepare(&dest, &[old.clone()], |_| panic!()).unwrap();
        assert!(report["notes"][0].as_str().unwrap().contains("link.mov"));
        assert!(!dest.join("recordings/link.mov").exists());
        fs::remove_dir_all(&dest).unwrap();
        symlink(&old, &dest).unwrap();
        assert!(prepare(&dest, &[], |_| panic!()).is_err());
    }
}
