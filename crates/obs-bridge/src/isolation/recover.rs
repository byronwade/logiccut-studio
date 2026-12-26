//! A take whose layers cannot be rebuilt still has good files. List only the
//! separate recordings in that take's own folder, so they can be added by hand.
use super::*;
use files::Kept;

pub(super) const HISTORY: &str = "The layout for this take could not be read, so its layers can't be rebuilt. Studio did not change any files, but it can't check them against the original recording.";
pub(super) const UNSAVED: &str = "The layout for this take is missing, so its layers can't be rebuilt. Studio did not change any files, but it can't check them against the original recording.";
pub(super) const PROGRAM: &str = "The program for this take was replaced after recording, so its layers can't be lined up. Studio did not change any files.";
pub(super) const GONE: &str = "The program for this take is missing, so its layers can't be lined up. Studio did not change any files.";
pub(super) const FOLDER: &str = "The folder for this take's separate files now points somewhere else, so Studio did not open them. No files were changed.";
pub(super) const FILES: &str = "The separate files for this take are missing, so only the program can be opened. Studio did not change any files.";
pub(super) const UNCONFIRMED: &str = "Studio can't tell if the recording finished saving. It may be incomplete.";
pub(super) const BUSY: &str = "A file from this take is in use or can't be read right now. Close anything that is using it, then try again. Studio did not change any files.";

pub(super) fn take(message: &str) -> Error {
    Error::Take(message.into())
}

/// What went wrong, for the panel to choose its buttons without reading words.
fn kind(e: &Error) -> &'static str {
    let Error::Take(text) = e else {
        return "other";
    };
    match text.as_str() {
        HISTORY | UNSAVED => "layout",
        PROGRAM => "replaced",
        GONE => "gone",
        FOLDER => "folder",
        FILES => "files",
        UNCONFIRMED => "unconfirmed",
        BUSY => "busy",
        _ => "other",
    }
}

/// The sentence alone. The category in front of it is for logs.
fn plain(e: &Error) -> String {
    match e {
        Error::State(text) | Error::Invalid(text) | Error::Native(text) => text.clone(),
        e => e.to_string(),
    }
}

/// Whether this recording also saved separate files. Its details keep the
/// answer, so files that go missing later are not mistaken for an ordinary take.
pub(crate) fn has_feeds(master: &Path) -> bool {
    master
        .parent()
        .zip(master.file_stem())
        .and_then(|(root, id)| std::fs::read_dir(root.join("isolated").join(id)).ok())
        .is_some_and(|mut entries| entries.next().is_some())
}

fn had_feeds(directory: &Path, id: Uuid) -> bool {
    #[derive(Deserialize)]
    struct Details {
        #[serde(default)]
        separate_feeds: bool,
    }
    let file = directory.join(format!("{id}.studio.json"));
    std::fs::symlink_metadata(&file)
        .is_ok_and(|m| m.is_file() && m.len() <= files::MAX_BYTES as u64)
        && std::fs::File::open(file)
            .ok()
            .and_then(|f| {
                serde_json::from_reader::<_, Details>(std::io::BufReader::new(f)).ok()
            })
            .is_some_and(|d| d.separate_feeds)
}

/// The reason, the programs and the separate files that can still be opened. A
/// file that no longer matches a readable history is counted and never offered.
/// A busy one is neither, because nothing is known about it yet.
pub fn isolated_recovery(directory: &Path, id: Uuid, gate: RecordingGate) -> Result<Value> {
    let gate = gate.in_directory(directory.to_owned());
    if gate.writing(&directory.join(id.to_string())) {
        return Err(take("Finish this recording before opening its files."));
    }
    let programs: Vec<_> = ["mkv", "mov", "mp4"]
        .map(|ext| directory.join(format!("{id}.{ext}")))
        .into_iter()
        .filter(|path| recording::verify_media(path).is_ok() && gate.check_path(path).is_ok())
        .collect();
    // The panel names the take by its time, which can be in either file.
    let started = journal::began(&directory.join(format!("{id}.studio.json"))).or_else(|| {
        let files = Files::locate(directory, id).ok()??;
        journal::began(&files.journal())
            .or_else(|| {
                let files = ["mkv", "mov", "mp4"].map(|e| directory.join(format!("{id}.{e}")));
                let mut times = files.iter().filter_map(|f| f.metadata().ok()?.modified().ok());
                Some(times.next()?.into())
            })
    });
    let answer = |e: &Error, feeds: Vec<(PathBuf, Option<String>)>, changed: usize| {
        let (feeds, names): (Vec<_>, Vec<_>) = feeds.into_iter().unzip();
        Ok(json!({"kind":kind(e),"reason":plain(e),"programs":programs,"feeds":feeds,
            "names":names,"changed":changed,"startedUtc":started}))
    };
    let missing = || {
        if had_feeds(directory, id) {
            answer(&take(FILES), vec![], 0)
        } else {
            Ok(Value::Null)
        }
    };
    let files = match Files::locate(directory, id) {
        Ok(Some(files)) => files,
        Ok(None) => return missing(),
        Err(e) => return answer(&e, vec![], 0),
    };
    let found: Vec<_> = (1..=19)
        .map(|n| (n, files.angle(n)))
        .filter(|(_, path)| files.inside(path).is_ok())
        .collect();
    let every = |found: Vec<(u8, PathBuf)>| found.into_iter().map(|(_, p)| (p, None)).collect();
    match files.history(id) {
        Err(e) if kind(&e) == "busy" => answer(&e, vec![], 0),
        Err(e) => answer(&e, every(found), 0),
        Ok(None) if found.is_empty() => missing(),
        Ok(None) => answer(&take(UNSAVED), every(found), 0),
        Ok(Some(doc)) => {
            let labels = doc.labels();
            let (mut good, mut changed, mut busy) = (vec![], 0, false);
            for (n, path) in found {
                match doc.recorded(n).map(|saved| files.keeps(&path, saved)) {
                    Some(Kept::Same) => good.push((path, labels.get(&n).cloned())),
                    Some(Kept::Busy | Kept::Unread) => busy = true,
                    _ => changed += 1,
                }
            }
            match Files::read(directory, id, &gate) {
                Err(e) if !busy => answer(&e, good, changed),
                Ok(_) if !busy => Ok(Value::Null),
                _ => answer(&take(BUSY), good, changed),
            }
        }
    }
}

/// How each file of a take compares with what was saved about it. Null when
/// there is no layout to compare with, and `unchecked` when a layout is there
/// but cannot be read. A saved edit asks this when it opens.
pub fn isolated_check(directory: &Path, id: Uuid) -> Result<Value> {
    let unchecked = || Ok(json!("unchecked"));
    let files = match Files::locate(directory, id) {
        Ok(Some(files)) => files,
        Ok(None) => return Ok(Value::Null),
        Err(_) => return unchecked(),
    };
    let doc = match files.history(id) {
        Ok(Some(doc)) if !doc.unsure => doc,
        Ok(None) => return Ok(Value::Null),
        _ => return unchecked(),
    };
    let row = |path: PathBuf, kept: Kept| {
        let state = match kept {
            Kept::Same => "same",
            Kept::Changed => "changed",
            Kept::Busy => "busy",
            Kept::Unread => "unread",
        };
        json!({"path":path.canonicalize().unwrap_or(path),"state":state})
    };
    let master = directory.join(format!("{id}.{}", doc.extension));
    let mut rows = vec![row(master.clone(), doc.program_file.compare(&master))];
    for n in 1..=19 {
        if let Some(saved) = doc.recorded(n) {
            let path = files.angle(n);
            let kept = files.keeps(&path, saved);
            rows.push(row(path, kept));
        }
    }
    Ok(json!(rows))
}
