//! A copy of a project has the same recordings. It starts with the words that were heard in
//! them before it was made and with what the person corrected. From then on each has its own.
use super::{alone, again, examine, speech, storage, store, Desk, Found, Record, Shelf, Status, IN_USE};
use crate::{productions::Copied, StudioResult};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, time::{Duration, Instant}};

/// The same listening always has the same name in the same project, so it is never made twice.
fn named(first: &str, project: &str) -> String {
    let hash = Sha256::digest(format!("logiccut.tool-job.copy/1\n{first}\n{project}"));
    let bytes: [u8; 16] = std::array::from_fn(|i| hash[i]);
    uuid::Builder::from_random_bytes(bytes).into_uuid().to_string()
}
/// The listening a copied one comes from. `from` also names a job that was continued.
fn first(r: &Record) -> &str {
    r.from.as_deref().filter(|from| named(from, &r.project) == r.id).unwrap_or(&r.id)
}
struct Missing { id: String, folder: PathBuf, project: String }

impl Desk {
    /// Makes what is missing. The page asks again while that does not work.
    pub(super) fn inherit(&self, root: &Path, project: &str, from: &Copied, wait: Duration) {
        let made = from.is_empty() || self.copy_words(root, project, from, wait).is_ok();
        if let Ok(mut shelf) = self.shelf(root) {
            shelf.late = if made { None } else { shelf.late.or(Some(Instant::now())) };
        }
    }
    fn copy_words(&self, root: &Path, project: &str, from: &Copied, wait: Duration) -> StudioResult<()> {
        if missing(&*self.shelf(root)?, project, from).is_empty() { return Ok(()); }
        let dir = storage(root)?;
        let _alone = again(wait, || alone(&dir))?;
        // Another Studio may have made them by now.
        let list = missing(&*self.shelf(root)?, project, from);
        for m in list {
            let record = again(wait, || match examine(&m.folder) {
                Found::Whole(r) => Ok(Some(*r)),
                Found::Held => Err((true, IN_USE.into())),
                _ => Ok(None),
            })?;
            let Some(mut record) = record else { continue };
            let names: HashMap<_, _> = self.shelf(root)?.jobs.iter().filter(|j| j.record.project == m.project)
                .map(|j| (j.record.id.clone(), named(first(&j.record), project))).collect();
            if let Some(earlier) = record.edits.get_mut("earlier").and_then(|e| e.as_object_mut()) {
                *earlier = std::mem::take(earlier).into_iter().map(|(id, e)| (names.get(&id).cloned().unwrap_or(id), e)).collect();
            }
            record.from = Some(first(&record).to_owned());
            (record.id, record.project) = (m.id.clone(), project.to_owned());
            // It gets its name when it is whole.
            let new = dir.join(format!("{}.new", m.id));
            if new.exists() { fs::remove_dir_all(&new).map_err(|e| e.to_string())?; }
            fs::create_dir(&new).map_err(|e| e.to_string())?;
            crate::security::private_path(&new, true)?;
            store(&new, &record, wait)?;
            fs::rename(&new, dir.join(&m.id)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
fn missing(shelf: &Shelf, project: &str, from: &Copied) -> Vec<Missing> {
    let mut list = Vec::<Missing>::new();
    for (parent, at) in from {
        for j in shelf.jobs.iter().filter(|j| j.record.project == *parent && j.record.created <= *at) {
            if j.record.tool != speech::TOOL || j.record.status != Status::Done || j.unsaved { continue; }
            let id = named(first(&j.record), project);
            if !shelf.seen.contains(&id) && !list.iter().any(|m| m.id == id) { list.push(Missing { id, folder: j.folder.clone(), project: parent.clone() }); }
        }
    }
    list
}
