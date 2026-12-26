//! The files of a project that several people edit together: makes the small copies, sends what this PC has
//! and fetches what it needs. The page says which file and when. Everything here is for one shared project,
//! and only while the page asks. The travelling itself is in the shared-files crate.
use crate::{
    application_root, artifact_dir,
    movie::{self, InputStamp},
    StudioResult,
};
use serde_json::{json, Value};
use shared_files::{fail, fetch, send, Fail, Job, Jobs, Kind, Place};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, LazyLock,
    },
    thread,
    time::Duration,
};

/// Where people meet: the same address as SERVER in studio-ui/together.js. Files go nowhere else.
const SERVER: &str = "";
static JOBS: LazyLock<Jobs> = LazyLock::new(Jobs::default);
const FOLDER: &str = "shared";

fn hex(value: &Value, len: usize) -> Option<&str> {
    value.as_str().filter(|s| s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// The folder for one file of a shared project, in this PC's library and nowhere else.
fn folder(library: &Path, mark: &str) -> StudioResult<PathBuf> {
    let shared = library.join(FOLDER);
    fs::create_dir_all(&shared).map_err(|_| "Studio cannot write in your library folder.")?;
    let dir = shared.join(mark);
    movie::own_folder(&dir)?;
    fs::create_dir_all(&dir).map_err(|_| "Studio cannot write in your library folder.")?;
    movie::own_folder(&dir)?;
    let resolved = dir.canonicalize().map_err(|_| "The Studio library is unavailable.")?;
    Ok(PathBuf::from(movie::display_path(&resolved)?))
}

/// The page can only reach the place this version was made for, or a test server on this PC.
fn place(args: &Value, mark: &str, kind: Kind) -> Result<Place, Fail> {
    let server = args["server"].as_str().unwrap_or("");
    if (SERVER.is_empty() || server != SERVER) && !server.starts_with("http://127.0.0.1:") {
        return fail("shape", "This project's address cannot be read.");
    }
    Place::new(server, args["project"].as_str().unwrap_or(""), args["key"].as_str().unwrap_or(""), mark, kind)
}

fn broken(text: String) -> Fail {
    Fail { code: "file", text }
}
const CHANGED: &str = "This file changed since it was shared.";

/// A copy small enough to travel, or nothing when the file itself is.
fn small_copy(root: &Path, dir: &Path, source: &InputStamp, path: &Path, job: &Job) -> Result<Option<PathBuf>, Fail> {
    let (work, made) = (dir.join("making"), dir.join("made.mp4"));
    if made.is_file() {
        return Ok(Some(made));
    }
    job.step("make");
    job.size(1000);
    loop {
        job.pass()?;
        movie::own_folder(&work).map_err(broken)?;
        let _ = fs::remove_dir_all(&work);
        fs::create_dir(&work).map_err(|_| broken("Studio cannot write in your library folder.".into()))?;
        let (stop, over) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
        let result = thread::scope(|scope| {
            scope.spawn(|| {
                while !over.load(Relaxed) {
                    if job.stopped() || job.held() {
                        stop.store(true, Relaxed);
                    }
                    let told = fs::read(work.join("progress.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                    if let Some(part) = told.and_then(|v| v["progress"].as_f64()) {
                        job.at((part.clamp(0., 1.) * 1000.) as u64);
                    }
                    thread::sleep(Duration::from_millis(150));
                }
            });
            let request = json!({"action":"small","args":{"entry":{"id":"file","path":path}}});
            let result = movie::run_job(root, &work, request, stop.clone(), std::slice::from_ref(source), true);
            over.store(true, Relaxed);
            result
        });
        let end = match result {
            // Recording comes first. The copy begins again afterwards.
            Err(why) if why == movie::CANCELLED && !job.stopped() => continue,
            Err(why) if why == movie::CANCELLED => fail("stopped", "Stopped."),
            Err(why) => Err(broken(why)),
            Ok(value) if value["whole"] == true => Ok(None),
            Ok(_) => fs::rename(work.join("small.mp4"), &made).map(|()| Some(made)).map_err(|_| broken("Studio cannot write in your library folder.".into())),
        };
        let _ = fs::remove_dir_all(&work);
        return end;
    }
}

fn share(root: &Path, dir: &Path, place: &Place, kind: Kind, mark: &str, path: &Path, job: &Arc<Job>) -> Result<Option<PathBuf>, Fail> {
    let source = InputStamp::read(path).map_err(broken)?;
    if shared_files::mark(path).map_err(|e| broken(e.to_string()))? != mark {
        return fail("changed", CHANGED);
    }
    let copy = if kind == Kind::Small { small_copy(root, dir, &source, path, job)? } else { None };
    job.step("send");
    let sent = send(place, copy.as_deref().unwrap_or(path), job);
    source.verify().map_err(|_| Fail { code: "changed", text: CHANGED.into() })?;
    // Kept only while sending has to be tried again.
    if sent.is_ok() || sent.as_ref().is_err_and(|e| matches!(e.code, "access" | "changed" | "shape")) {
        let _ = copy.map(fs::remove_file);
        let _ = fs::remove_dir(dir);
    }
    sent.map(|()| None)
}

fn request(window: &tauri::Window, action: &str, args: &Value) -> Result<Value, Fail> {
    use tauri::Manager;
    match action {
        "jobs" => return Ok(json!({"jobs":JOBS.states()})),
        "stop" => {
            JOBS.stop(args["id"].as_u64());
            return Ok(json!({"jobs":JOBS.states()}));
        }
        "hold" => {
            JOBS.hold(args["yes"] == true);
            return Ok(json!({}));
        }
        _ => {}
    }
    let root = application_root().map_err(broken)?;
    if action == "marks" {
        let entries = args["entries"].as_array().filter(|e| e.len() <= 64).ok_or(Fail { code: "shape", text: "Look at up to 64 files at a time.".into() })?;
        let marks = entries.iter().map(|entry| {
            let found = movie::approved(window, &root, entry, false).and_then(|path| shared_files::mark(Path::new(&path)).map_err(|e| e.to_string()));
            match found {
                Ok(mark) => json!({"id":entry["id"],"mark":mark}),
                Err(why) => json!({"id":entry["id"],"error":why}),
            }
        });
        return Ok(json!({"marks":marks.collect::<Vec<_>>()}));
    }
    let (Some(mark), Some(kind)) = (hex(&args["mark"], 64), args["kind"].as_str().and_then(Kind::named)) else {
        return fail("shape", "This file cannot be shared.");
    };
    let place = place(args, mark, kind)?;
    let dir = folder(&artifact_dir(&root), mark).map_err(broken)?;
    let about = json!({"way":action,"mark":mark,"kind":kind.name(),"project":args["project"]});
    let id = match action {
        "send" => {
            let path = PathBuf::from(movie::approved(window, &root, &args["entry"], false).map_err(broken)?);
            let mark = mark.to_owned();
            JOBS.start(about, move |job| share(&root, &dir, &place, kind, &mark, &path, job))?
        }
        "fetch" => {
            let window = window.clone();
            JOBS.start(about, move |job| {
                let path = fetch(&place, &dir, job)?;
                window.asset_protocol_scope().allow_file(&path).map_err(|e| broken(e.to_string()))?;
                Ok(Some(path))
            })?
        }
        _ => return fail("shape", "Unknown request."),
    };
    Ok(json!({"id":id}))
}

#[tauri::command]
pub async fn studio_files(window: tauri::Window, action: String, args: Option<Value>) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Open the editing workspace in Studio.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let answer = request(&window, &action, &args.unwrap_or_default());
        Ok(answer.unwrap_or_else(|why| json!({"error":why.text,"code":why.code})))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_and_this_program_know_the_same_address() {
        let page = include_str!("../../../studio-ui/together.js");
        assert!(page.contains(&format!("const SERVER='{SERVER}';")));
    }

    #[test]
    fn files_of_a_project_go_only_to_the_place_where_it_is_shared() {
        let mark = "b".repeat(64);
        let to = |server: &str| place(&json!({"server":server,"project":"a".repeat(32),"key":"k".repeat(24)}), &mark, Kind::Small).is_ok();
        assert!(to("http://127.0.0.1:8787"));
        assert!(!to("https://somewhere.example.com") && !to("") && !to("http://127.0.0.1:8787/x"));
        assert!(SERVER.is_empty() || to(SERVER));
    }

    #[test]
    fn every_file_has_its_own_folder_in_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().canonicalize().unwrap();
        let made = folder(&library, &"c".repeat(64)).unwrap();
        assert!(made.is_dir() && made.parent().unwrap().ends_with(FOLDER));
        assert!(hex(&json!("../x"), 4).is_none() && hex(&json!("ABCD"), 4).is_none() && hex(&json!("ab01"), 4).is_some());
        #[cfg(unix)]
        {
            let other = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(other.path(), library.join(FOLDER).join("d".repeat(64))).unwrap();
            assert!(folder(&library, &"d".repeat(64)).is_err());
        }
    }
}
