//! Notice an original that changed while a job ran.
use serde_json::{json, Value};
use std::{
    fs::File,
    hash::{DefaultHasher, Hasher},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

const SAMPLE: u64 = 64 << 10;

/// Size, date, and a hash of the first, middle and last 64 KB.
type Look = (u64, SystemTime, u64);

fn look(path: &Path) -> io::Result<Look> {
    let mut file = File::open(path)?;
    let about = file.metadata()?;
    let (size, mut hash, mut sample) = (about.len(), DefaultHasher::new(), Vec::new());
    for at in [0, size / 2, size.saturating_sub(SAMPLE)] {
        sample.clear();
        file.seek(SeekFrom::Start(at))?;
        (&file).take(SAMPLE).read_to_end(&mut sample)?;
        hash.write(&sample);
    }
    Ok((size, about.modified()?, hash.finish()))
}

/// How each original looked before the job.
pub struct Originals(Vec<(PathBuf, Option<Look>)>);

impl Originals {
    pub fn of<P: Into<PathBuf>>(files: impl IntoIterator<Item = P>) -> Self {
        Self(files.into_iter().map(Into::into).map(|p| { let seen = look(&p).ok(); (p, seen) }).collect())
    }

    /// Look again. False if any file differs, and null if none does but one could not be read both times.
    /// True covers only what `original_checked` names: a change elsewhere that keeps size and date is not seen.
    pub fn record(&self, result: &mut Value) {
        let (mut changed, mut unsure) = (false, false);
        for (path, before) in &self.0 {
            match (before, look(path)) {
                (Some(before), Ok(now)) => changed |= *before != now,
                // A file that was there and is gone was not preserved.
                (Some(_), Err(e)) if e.kind() == io::ErrorKind::NotFound => changed = true,
                _ => unsure = true,
            }
        }
        result["original_preserved"] = if changed { json!(false) } else if unsure { Value::Null } else { json!(true) };
        result["original_checked"] = json!("size, date, and the first, middle and last 64 KB");
    }
}
