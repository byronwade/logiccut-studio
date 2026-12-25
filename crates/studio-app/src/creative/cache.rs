//! The movie and editable .blend are durable. Only a secondary, verified
//! PNG cache is reclaimable, independently of the artist's work. A
//! corrupt cache is a miss, never a reason to lose the completed take.
use super::{checkpoint, direct, plain_file, read, save, Submission, Task, STORAGE};
use crate::StudioResult as Result;
use ring::digest::{self as hash, Context, SHA256};
use serde_json::{json, Value};
#[cfg(test)]
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;

const ARCHIVE: &str = "preview-frames.lcc";
const INDEX: &str = "preview-index.json";
const FORMAT: &str = "logiccut/shot-cache/1";
const SHOT_CAP: u64 = 512 * 1024 * 1024;
const TOTAL_CAP: u64 = 2 * 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

fn digest(s: &Value) -> bool {
    s.as_str()
        .is_some_and(|v| v.len() == 64 && v.as_bytes().iter().all(u8::is_ascii_hexdigit))
}

pub(super) fn eligible(s: &Submission) -> bool {
    s.artist.is_none()
        && s.recipe["blur"] != true
        && s.recipe["exr"] != true
        && s.recipe["subject"] != "simulation"
}
/// The host supplies a validated ID only. Neither a prompt nor an archive may
/// supply file names, absolute paths or locations outside the shot library.
pub(super) fn parent(s: &Submission) -> Value {
    if !eligible(s) {
        return Value::Null;
    }
    s.parent
        .map(|p| json!({"id":p,"resume":s.resume}))
        .unwrap_or(Value::Null)
}
fn checksum(sum: hash::Digest) -> String {
    sum.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn digest_stream(input: &mut File, task: &Task) -> Result<String> {
    let mut hash = Context::new(&SHA256);
    let mut buf = vec![0; 256 * 1024];
    loop {
        checkpoint(task)?;
        let n = input.read(&mut buf).map_err(|_| STORAGE)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(checksum(hash.finish()))
}
/// A changed file, a junction and a missing marker are all treated as user
/// data. Leave those untouched, and prefer a smaller or empty new cache.
fn reclaim(task: &Task, dir: &Path, id: Uuid, len: u64) -> Result<bool> {
    if !(1..=SHOT_CAP).contains(&len)
        || !direct(task.dir.parent().ok_or(STORAGE)?, dir, true)
        || !dir
            .file_name()
            .is_some_and(|n| n == std::ffi::OsStr::new(&id.to_string()))
    {
        return Ok(false);
    }
    let Ok(info) = read(dir, INDEX) else {
        return Ok(false);
    };
    if info["format"] != FORMAT
        || info["id"] != id.to_string()
        || info["bytes"] != len
        || !digest(&info["sha256"])
    {
        return Ok(false);
    }
    let path = plain_file(dir, ARCHIVE)?;
    let mut file = File::open(&path).map_err(|_| STORAGE)?;
    let before = file.metadata().map_err(|_| STORAGE)?;
    let sha = digest_stream(&mut file, task)?;
    drop(file);
    if info["sha256"] != sha {
        return Ok(false);
    }
    checkpoint(task)?;
    let current = fs::metadata(plain_file(dir, ARCHIVE)?).map_err(|_| STORAGE)?;
    if current.len() != len || current.modified().ok() != before.modified().ok() {
        return Ok(false);
    }
    // Exactly the verified cache blob. The index survives as a receipt.
    Ok(fs::remove_file(path).is_ok())
}
fn reserve(task: &Task, incoming: u64) -> Result<bool> {
    let base = task.dir.parent().ok_or(STORAGE)?;
    let mut total = incoming;
    let mut rows = Vec::new();
    for (i, entry) in fs::read_dir(base).map_err(|_| STORAGE)?.enumerate() {
        if i >= 4096 {
            return Ok(false);
        }
        let Ok(entry) = entry else { continue };
        let Some(id) = entry
            .file_name()
            .to_str()
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        let dir = entry.path();
        if id == task.id || !direct(base, &dir, true) || !dir.join(ARCHIVE).is_file() {
            continue;
        }
        let Ok(file) = plain_file(&dir, ARCHIVE) else {
            continue;
        };
        let meta = file.metadata().map_err(|_| STORAGE)?;
        total = total.saturating_add(meta.len());
        rows.push((meta.modified().ok(), dir, id, meta.len()));
    }
    if total <= TOTAL_CAP {
        return Ok(true);
    }
    rows.sort_by_key(|r| r.0);
    for (_, dir, id, len) in rows {
        checkpoint(task)?;
        if reclaim(task, &dir, id, len).unwrap_or(false) {
            total = total.saturating_sub(len);
        }
        if total <= TOTAL_CAP {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn seal(task: &Task, count: u64) -> Result<u64> {
    let entries = plain_file(&task.dir, "frame-log.jsonl")?;
    if entries.metadata().map_err(|_| STORAGE)?.len() > MIB {
        return Ok(0);
    }
    let data = fs::read_to_string(entries).map_err(|_| STORAGE)?;
    let mut rows = Vec::new();
    let mut total = 0u64;
    for line in data.lines() {
        let row: Value = serde_json::from_str(line).map_err(|_| STORAGE)?;
        let n = row[0]
            .as_u64()
            .filter(|n| *n == rows.len() as u64 + 1 && *n <= count)
            .ok_or(STORAGE)?;
        let len = row[1]
            .as_u64()
            .filter(|n| (64..=40 * MIB).contains(n))
            .ok_or(STORAGE)?;
        if !digest(&row[2]) || !digest(&row[3]) {
            return Ok(0);
        }
        rows.push((n, len, row));
        total += len;
    }
    if rows.len() as u64 != count {
        return Ok(0);
    }
    // Keep samples distributed through a long high-resolution scene. Fewer
    // retained frames reduces hit rate, never the quality of the final clip.
    let stride = total.div_ceil(SHOT_CAP).max(1);
    let mut bytes = 0;
    rows.retain(|(n, size, _)| {
        if (n - 1) % stride == 0 && bytes + *size <= SHOT_CAP {
            bytes += size;
            true
        } else {
            false
        }
    });
    if bytes == 0 || !reserve(task, bytes)? {
        return Ok(0);
    }
    checkpoint(task)?;
    let archive = task.dir.join(ARCHIVE);
    let pending = task.dir.join("preview-frames.part");
    let mut sink = File::create_new(&pending).map_err(|_| STORAGE)?;
    let frames = task.dir.join("frames");
    let result = (|| -> Result<(Vec<Value>, String)> {
        let mut offset = 0;
        let mut index = Vec::new();
        let mut hash = Context::new(&SHA256);
        let mut data = Vec::new();
        for (f, n, row) in rows {
            checkpoint(task)?;
            let p = plain_file(&frames, &format!("take-{f:05}.png"))?;
            if p.metadata().map_err(|_| STORAGE)?.len() != n {
                return Err(STORAGE.into());
            }
            data.clear();
            File::open(p)
                .and_then(|fp| fp.take(n + 1).read_to_end(&mut data))
                .map_err(|_| STORAGE)?;
            if data.len() as u64 != n || row[3] != checksum(hash::digest(&SHA256, &data)) {
                return Err(STORAGE.into());
            }
            sink.write_all(&data).map_err(|_| STORAGE)?;
            hash.update(&data);
            index.push(json!([f, offset, n, row[2], row[3]]));
            offset += n;
        }
        sink.sync_all().map_err(|_| STORAGE)?;
        Ok((index, checksum(hash.finish())))
    })();
    drop(sink);
    let (index, sha) = match result {
        Ok(data) => data,
        Err(reason) => {
            let _ = fs::remove_file(&pending);
            return Err(reason);
        }
    };
    if archive.exists() {
        return Err(STORAGE.into());
    }
    save(
        &task.dir,
        INDEX,
        &json!({"format":FORMAT,"id":task.id,"sha256":sha,"bytes":bytes,"frames":index}),
    )?;
    fs::rename(pending, archive).map_err(|_| STORAGE)?;
    Ok(bytes)
}

/// Only remove complete PNGs from this worker after decoding its finished
/// movie. A user edit, replacement or incomplete ledger leaves its files
/// intact. Canceled or failed renders never enter this routine.
pub(super) fn discard_frames(task: &Task, count: u64) -> Result<()> {
    let dir = task.dir.join("frames");
    if !direct(&task.dir, &dir, true) {
        return Err(STORAGE.into());
    }
    let ledger = plain_file(&task.dir, "frame-log.jsonl")?;
    if ledger.metadata().map_err(|_| STORAGE)?.len() > MIB {
        return Err(STORAGE.into());
    }
    let records = fs::read_to_string(ledger).map_err(|_| STORAGE)?;
    if records.lines().count() as u64 != count {
        return Err(STORAGE.into());
    }
    for (i, entry) in records.lines().enumerate() {
        checkpoint(task)?;
        let row: Value = serde_json::from_str(entry).map_err(|_| STORAGE)?;
        let frame = i + 1;
        let len = row[1]
            .as_u64()
            .filter(|n| (64..=40 * MIB).contains(n))
            .ok_or(STORAGE)?;
        if row[0] != frame || !digest(&row[3]) {
            return Err(STORAGE.into());
        }
        let name = format!("take-{frame:05}.png");
        let file = plain_file(&dir, &name)?;
        let mut fp = File::open(&file).map_err(|_| STORAGE)?;
        let before = fp.metadata().map_err(|_| STORAGE)?;
        if before.len() != len || row[3] != digest_stream(&mut fp, task)? {
            continue;
        }
        drop(fp);
        checkpoint(task)?;
        let after = plain_file(&dir, &name)?.metadata().map_err(|_| STORAGE)?;
        if before.modified().ok() == after.modified().ok()
            && after.len() == len
            && direct(&task.dir, &dir, true)
        {
            let _ = fs::remove_file(&file);
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, Arc};
    fn setup(root: &Path) -> Task {
        let id = Uuid::new_v4();
        let dir = root.join(id.to_string());
        fs::create_dir(&dir).unwrap();
        Task {
            id,
            storage: root.to_path_buf(),
            dir,
            blender: None,
            ffmpeg: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
    #[test]
    fn damaged_or_untracked_cache_is_never_reclaimed() {
        let tmp = tempfile::tempdir().unwrap();
        let t = setup(tmp.path());
        let path = t.dir.join(ARCHIVE);
        let data = vec![1u8; 1024];
        fs::write(&path, &data).unwrap();
        assert!(!reclaim(&t, &t.dir, t.id, 1024).unwrap());
        save(&t.dir,INDEX,&json!({"format":FORMAT,"id":t.id,"bytes":1024,"sha256":format!("{:x}",Sha256::digest(&data))})).unwrap();
        fs::write(&path, vec![0u8; 1024]).unwrap();
        assert!(!reclaim(&t, &t.dir, t.id, 1024).unwrap());
        assert!(path.is_file());
        fs::write(&path, &data).unwrap();
        fs::write(t.dir.join("shot.blend"), b"source").unwrap();
        assert!(reclaim(&t, &t.dir, t.id, 1024).unwrap());
        assert!(!path.exists());
        assert!(t.dir.join("shot.blend").is_file());
    }
    #[test]
    fn stores_only_a_valid_distinct_frame_log() {
        let tmp = tempfile::tempdir().unwrap();
        let t = setup(tmp.path());
        fs::create_dir(t.dir.join("frames")).unwrap();
        let data = vec![2u8; 512];
        let h = format!("{:x}", Sha256::digest(&data));
        fs::write(t.dir.join("frames/take-00001.png"), &data).unwrap();
        fs::write(
            t.dir.join("frame-log.jsonl"),
            json!([1, 512, h, h]).to_string(),
        )
        .unwrap();
        assert_eq!(seal(&t, 2).unwrap(), 0);
        assert_eq!(seal(&t, 1).unwrap(), 512);
        let index = read(&t.dir, INDEX).unwrap();
        assert_eq!(index["frames"][0][2], 512);
        assert!(t.dir.join(ARCHIVE).is_file());
    }

    #[test]
    fn discarded_frames_must_equal_original_worker_output() {
        let tmp = tempfile::tempdir().unwrap();
        let t = setup(tmp.path());
        let dir = t.dir.join("frames");
        fs::create_dir(&dir).unwrap();
        let data = vec![5u8; 512];
        let h = format!("{:x}", Sha256::digest(&data));
        let log = (1..=3)
            .map(|n| json!([n, 512, "", h]).to_string())
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(t.dir.join("frame-log.jsonl"), log).unwrap();
        fs::write(dir.join("take-00001.png"), &data).unwrap();
        fs::write(dir.join("take-00002.png"), vec![7u8; 512]).unwrap();
        fs::write(dir.join("take-00003.png"), &data).unwrap();
        fs::write(dir.join("notes.txt"), b"keep").unwrap();
        t.cancel.store(true, std::sync::atomic::Ordering::Release);
        assert!(discard_frames(&t, 3).is_err());
        assert!(dir.join("take-00001.png").exists());
        t.cancel.store(false, std::sync::atomic::Ordering::Release);
        discard_frames(&t, 3).unwrap();
        assert!(!dir.join("take-00001.png").exists());
        assert!(dir.join("take-00002.png").is_file());
        assert!(!dir.join("take-00003.png").exists());
        assert_eq!(fs::read(dir.join("notes.txt")).unwrap(), b"keep");
    }
}
