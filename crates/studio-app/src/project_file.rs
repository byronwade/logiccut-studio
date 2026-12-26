//! What a project file looks like on disk.
//!
//! A project up to 48 MB is one protected text, the form that every version of
//! Studio can open. A film with many reels grows past that. Its file starts
//! with a line that says so, then has the summary, then the project in pieces,
//! each protected by itself. The library and the check before a save read only
//! the summary, so their work doesn't grow with the film.
use super::*;
use serde::{de::IgnoredAny, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

pub(super) const FORMAT: &str = "logiccut-production/1";
const PIECES: &str = "logiccut-production-pieces/1";
const MB: usize = 1024 * 1024;
/// The largest project written as one protected text.
const WHOLE: usize = 48 * MB;
const PIECE: usize = 16 * MB;
/// The page holds a project as one text too, and can't make one much longer.
/// Tests stop earlier, so that reaching the end doesn't take a whole PC.
pub(super) const MOST: usize = if cfg!(test) { 64 * MB } else { 512 * MB };
const DAMAGED: &str = "Invalid saved production.";
const ACCOUNT: &str = "Open this project in the Windows account that saved it.";
const UNREAD: &str = "Studio could not read the saved project.";

#[derive(Serialize)]
struct Document<'a> {
    format: &'a str,
    summary: &'a Value,
    #[serde(rename = "sceneCollection")]
    collection: &'a Value,
    edit: &'a Value,
}
/// The same project, read without keeping anything but its summary.
#[derive(Deserialize)]
struct Outline {
    format: String,
    summary: Value,
    #[serde(rename = "sceneCollection")]
    _collection: Sources,
    #[serde(rename = "edit")]
    _edit: BTreeMap<String, IgnoredAny>,
}
#[derive(Deserialize)]
struct Sources {
    #[serde(rename = "sources")]
    _sources: Vec<IgnoredAny>,
}

/// The text of the file, and how large the project in it is.
pub(super) fn pack(summary: &Value, collection: &Value, edit: &Value) -> StudioResult<(String, usize)> {
    let text = serde_json::to_string(&Document { format: FORMAT, summary, collection, edit })
        .map_err(|e| e.to_string())?;
    let size = text.len();
    if size > MOST {
        return Err(format!(
            "This project is larger than {} MB, the most Studio can save. Move some of its movies to a new project.",
            MOST / MB
        ));
    }
    let seal = |s: &str| {
        crate::phase6::protect(s).map_err(|_| "The Windows project vault is unavailable.".to_owned())
    };
    if size <= WHOLE {
        return Ok((seal(&text)?, size));
    }
    let mut file = String::with_capacity(size / 3 * 4 + MB);
    for part in [PIECES, &seal(&summary.to_string())?] {
        file.push_str(part);
        file.push('\n');
    }
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut end = PIECE.min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (piece, more) = rest.split_at(end);
        file.push_str(&seal(piece)?);
        file.push('\n');
        rest = more;
    }
    Ok((file, size))
}

fn open(path: &Path) -> StudioResult<BufReader<File>> {
    let file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "This project is no longer here."
        } else {
            "Another program is using this project file, or Windows denied access. The file is still there."
        }
    })?;
    if file.metadata().map_err(|_| UNREAD)?.len() > (MOST * 2) as u64 {
        return Err("This project exceeds the local size limit.".into());
    }
    Ok(BufReader::new(file))
}
/// One line, or the whole file when it is one protected text.
fn line(file: &mut BufReader<File>) -> StudioResult<String> {
    let mut text = String::new();
    file.take((MOST * 2) as u64).read_line(&mut text).map_err(|_| UNREAD)?;
    text.truncate(text.trim_end().len());
    Ok(text)
}
fn unseal(text: &str) -> StudioResult<String> {
    crate::phase6::unprotect(text).map_err(|_| ACCOUNT.into())
}

/// The complete project. Its summary also says how large it is.
pub(super) fn read(path: &Path) -> StudioResult<Value> {
    let mut file = open(path)?;
    let first = line(&mut file)?;
    let text = if first == PIECES {
        line(&mut file)?;
        let mut text = String::new();
        loop {
            let piece = line(&mut file)?;
            if piece.is_empty() {
                break;
            }
            text.push_str(&unseal(&piece)?);
        }
        text
    } else {
        unseal(&first)?
    };
    let mut project: Value = serde_json::from_str(&text).map_err(|_| DAMAGED)?;
    if project["format"] != FORMAT
        || !project["sceneCollection"]["sources"].is_array()
        || !project["edit"].is_object()
    {
        return Err("Unsupported project format.".into());
    }
    if let Some(summary) = project["summary"].as_object_mut() {
        summary.insert("bytes".into(), json!(text.len()));
        summary.insert("most".into(), json!(MOST));
    }
    Ok(project)
}

/// Only the name, revision and date of a project.
pub(super) fn summary(path: &Path) -> StudioResult<Value> {
    let mut file = open(path)?;
    let first = line(&mut file)?;
    if first == PIECES {
        return serde_json::from_str(&unseal(&line(&mut file)?)?).map_err(|_| DAMAGED.into());
    }
    let project: Outline = serde_json::from_str(&unseal(&first)?).map_err(|_| DAMAGED)?;
    if project.format != FORMAT {
        return Err("Unsupported project format.".into());
    }
    Ok(project.summary)
}
