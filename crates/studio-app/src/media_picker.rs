//! The Windows picker only returns a validated local path. It never queues work.
use studio_app::{linked_media::{linked, LINKED}, StudioResult};
use tauri::Manager;

#[tauri::command]
pub async fn studio_choose_media(
    window: tauri::Window,
    video_only: bool,
    image_only: Option<bool>,
) -> StudioResult<Option<String>> {
    #[cfg(windows)]
    {
        let owner = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
        let images = image_only.unwrap_or(false);
        let path = tauri::async_runtime::spawn_blocking(move || pick(owner, video_only, images))
            .await
            .map_err(|e| e.to_string())??;
        if let Some(path) = path.as_ref().filter(|_| !images) {
            window
                .asset_protocol_scope()
                .allow_file(path)
                .map_err(|e| e.to_string())?;
        }
        Ok(path)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, video_only, image_only);
        Err("Enter a local media path in this build.".into())
    }
}

#[cfg(windows)]
fn pick(owner: usize, video_only: bool, images: bool) -> StudioResult<Option<String>> {
    const VIDEO: &str = "*.mp4;*.mkv;*.mov;*.webm;*.avi";
    const AUDIO: &str = "*.wav;*.flac;*.mp3;*.m4a;*.aac;*.ogg";
    const IMAGE: &str = "*.png;*.jpg;*.jpeg";
    let pattern = if images {
        format!("Image files\0{IMAGE}\0\0")
    } else if video_only {
        format!("Video files\0{VIDEO}\0\0")
    } else {
        format!("Video and audio\0{VIDEO};{AUDIO}\0Video files\0{VIDEO}\0Audio files\0{AUDIO}\0\0")
    };
    let Some(path) = choose_document(owner,"Choose media for LogicCut Studio",&pattern)? else {return Ok(None)};
    let ext = std::path::Path::new(&path)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let listed = |pattern: &str| pattern.split(';').any(|entry| entry[2..] == ext);
    let supported = if images {
        listed(IMAGE)
    } else {
        listed(VIDEO) || (!video_only && listed(AUDIO))
    };
    if !supported {
        return Err("Choose a supported media file.".into());
    }
    studio_app::security::validate_paths(
        &serde_json::json!({"file": &path}),
        &studio_app::application_root()?,
    )?;
    Ok(Some(path))
}

/// Studio runs the tools in this folder, so the choice exists only here, behind
/// the Windows picker. The page sends no path and can't set one another way.
#[tauri::command]
pub async fn studio_choose_processing(
    window: tauri::Window,
    state: tauri::State<'_, studio_app::phase6::Phase6>,
) -> StudioResult<Option<serde_json::Value>> {
    if window.label() != "main" {
        return Err("Choose the processing folder in the main window.".into());
    }
    #[cfg(windows)]
    {
        let owner = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
        let state = state.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            let Some(file) = choose_document(owner, "Choose lc.py in your LogicCut processing folder", "LogicCut tools (lc.py)\0lc.py\0\0")? else { return Ok(None) };
            let folder = std::path::Path::new(&file).parent().ok_or("Choose the lc.py file.")?;
            state.choose_processing(folder).map(Some)
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err("Choose the processing folder in the Windows app.".into())
    }
}

// Resolve the selected file first and compare the resulting path against
// the library root. A redirected folder inside it grants no outside access.
fn owned_media(storage:&std::path::Path,path:&std::path::Path) -> bool {
    let Ok(base)=storage.canonicalize() else {return false};
    let Ok(relative)=path.strip_prefix(&base) else {return false};
    let mut parts=relative.components();
    let Some(std::path::Component::Normal(group))=parts.next() else {return false};
    matches!(group.to_str(),Some("recordings"|"logiccut-jobs"|"productions"|"movies"|"takes"|"generated"|"shots"|"post"|"replays"|"isolated"|"shared"))&&parts.next().is_some()
}

/// The real file behind a preview request, only when this library owns it.
fn preview_target(storage: &std::path::Path, file: &std::path::Path) -> StudioResult<std::path::PathBuf> {
    let resolved = file.canonicalize().map_err(|_| "This file is unavailable.")?;
    if owned_media(storage, &resolved) && resolved.is_file() {
        return Ok(resolved);
    }
    Err(if linked(storage, file) { LINKED } else { "Use the folder button to choose this file for preview." }.into())
}

/// Only grant access to a chosen file or a recording/render owned by this Studio.
/// A pasted path can be processed by the existing worker without exposing it to the webview.
#[tauri::command]
pub async fn studio_preview_media(window: tauri::Window, path: String) -> StudioResult<()> {
    let root = studio_app::application_root()?;
    studio_app::security::validate_paths(&serde_json::json!({"file": &path}), &root)?;
    let file = std::path::Path::new(&path);
    let ext = file
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "wav" | "flac" | "mp3" | "m4a" | "aac" | "ogg"
    ) {
        return Err("Choose an audio or video file.".into());
    }
    let scope = window.asset_protocol_scope();
    if scope.is_allowed(file) {
        return Ok(());
    }
    // Grant the real file. The asset scope resolves links before it compares.
    let resolved = preview_target(&studio_app::artifact_dir(&root), file)?;
    scope.allow_file(resolved).map_err(|e| e.to_string())
}

/// Generate a bounded envelope of actual audio for the strip. Never decode
/// additional video, emit raw audio over IPC or grant access to a new file.
#[tauri::command]
pub async fn studio_clip_peaks(
    window: tauri::Window,
    path: String,
    duration: f64,
) -> StudioResult<Vec<u8>> {
    use std::sync::Mutex;
    static ANALYSIS: Mutex<()> = Mutex::new(());
    if !duration.is_finite() || !(0.01..=14400.0).contains(&duration) {
        return Ok(Vec::new());
    }
    studio_preview_media(window, path.clone()).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(_guard) = ANALYSIS.try_lock() else {
            return Ok(Vec::new());
        };
        let step = (duration * 12000.0 / 1800.0).ceil().max(8.0) as usize;
        let filter = format!(
            "aresample=12000:async=1:first_pts=0,asetnsamples=n={step}:p=1,\
             astats=metadata=1:reset=1:measure_overall=Peak_level:measure_perchannel=none,\
             ametadata=print:key=lavfi.astats.Overall.Peak_level:file=-"
        );
        let mut command = std::process::Command::new(studio_app::programs::find("ffmpeg"));
        command
            .args([
                "-nostdin",
                "-v",
                "error",
                "-threads",
                "1",
                "-filter_threads",
                "1",
            ])
            .args([
                "-protocol_whitelist",
                "file,pipe",
                "-t",
                &duration.to_string(),
                "-i",
            ])
            .arg(path)
            .args([
                "-map", "0:a:0", "-vn", "-sn", "-dn", "-af", &filter, "-f", "null", "-",
            ]);
        let Ok(data) = studio_app::ai_chat::bounded_process(
            command,
            String::new(),
            std::time::Duration::from_secs(18),
        ) else {
            // Decoding can still play normally when FFmpeg or an audio stream is absent.
            return Ok(Vec::new());
        };
        let count = (duration * 12000.0 / step as f64).ceil() as usize;
        let mut peaks: Vec<u8> = data
            .lines()
            .filter_map(|line| line.strip_prefix("lavfi.astats.Overall.Peak_level="))
            .take(count)
            .map(|value| {
                let db = value.trim().parse::<f32>().unwrap_or(f32::NEG_INFINITY);
                ((db + 64.0) * (255.0 / 64.0)).clamp(0.0, 255.0) as u8
            })
            .collect();
        // Pad a short audio stream rather than stretching it across the whole clip.
        if !peaks.is_empty() {
            peaks.resize(count, 0);
        }
        Ok(peaks)
    })
    .await
    .map_err(|e| e.to_string())?
}

// A desktop export is a copy from the Studio library to a path selected by
// the operator. Neither a chat response nor a WebView can supply the target.
fn output_source(storage: &std::path::Path, file: &std::path::Path) -> StudioResult<std::path::PathBuf> {
    let path = file.canonicalize().map_err(|_| "The result is missing.")?;
    let extension = path.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
    if !path.is_file()
        || !matches!(extension.as_str(), "mp4"|"mov"|"mkv"|"webm"|"wav"|"flac"|"m4a"|"mp3"|"srt"|"vtt"|"otio"|"edl"|"png"|"jpg"|"gif"|"fcpxml"|"aaf")
        || !owned_media(storage,&path) {
        if linked(storage, file) { return Err(LINKED.into()); }
        return Err("Choose a finished result or recording created in Studio.".into());
    }
    Ok(path)
}

fn copy_new(source: &std::path::Path, destination: &std::path::Path) -> StudioResult<()> {
    use std::io;
    if !source.extension().zip(destination.extension()).is_some_and(|(a,b)| a.eq_ignore_ascii_case(b)) {
        return Err("Keep the original format when choosing a new filename.".into());
    }
    let mut input = std::fs::File::open(source).map_err(|e| e.to_string())?;
    let mut output = std::fs::File::create_new(destination).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists { "Choose a new name. That file already exists.".to_owned() } else { e.to_string() }
    })?;
    let result = io::copy(&mut input, &mut output).and_then(|written|{
        if written == 0 || written != input.metadata()?.len() {
            return Err(io::Error::other("The result changed while copying. Wait for the job to finish."));
        }
        output.sync_all()
    });
    if let Err(e) = result {
        drop(output);
        let _ = std::fs::remove_file(destination);
        return Err(e.to_string());
    }
    Ok(())
}

#[cfg(windows)]
fn save_as(owner: usize, source: &std::path::Path) -> StudioResult<Option<String>> {
    let file = source.file_name().and_then(|n| n.to_str()).ok_or("Missing filename")?;
    let Some(name) = choose_destination(owner, file)? else { return Ok(None) };
    copy_new(source, std::path::Path::new(&name))?;
    Ok(Some(name))
}

#[cfg(windows)]
fn choose_destination(owner: usize, file: &str) -> StudioResult<Option<String>> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetSaveFileNameW, OFN_DONTADDTORECENT, OFN_HIDEREADONLY,
        OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let ext = std::path::Path::new(file).extension().and_then(|e| e.to_str()).ok_or("Missing format")?;
    let filter: Vec<_> = format!("{} file\0*.{ext}\0\0",ext.to_ascii_uppercase()).encode_utf16().collect();
    let default_ext: Vec<_> = format!("{ext}\0").encode_utf16().collect();
    let title: Vec<_> = "Save a copy from LogicCut Studio\0".encode_utf16().collect();
    let mut path = vec![0u16; 32_768];
    for (out, ch) in path.iter_mut().take(32_766).zip(file.encode_utf16()) { *out = ch; }
    let mut dialog=OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner:owner as _,lpstrTitle:title.as_ptr(),lpstrFilter:filter.as_ptr(),nFilterIndex:1,
        lpstrFile:path.as_mut_ptr(),nMaxFile:path.len() as u32,lpstrDefExt:default_ext.as_ptr(),
        Flags:OFN_DONTADDTORECENT|OFN_NOCHANGEDIR|OFN_HIDEREADONLY|OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // SAFETY: dialog reads NUL-terminated UTF-16 strings and writes at most
    // nMaxFile code units to our live buffer during the synchronous call.
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        // SAFETY: queried on the dialog thread immediately after failure.
        return match unsafe { CommDlgExtendedError() } {
            0=>Ok(None),code=>Err(format!("Windows could not open the save dialog ({code})."))
        };
    }
    let len=path.iter().position(|v|*v==0).ok_or("Invalid filename")?;
    let name=String::from_utf16(&path[..len]).map_err(|_|"Invalid filename")?;
    Ok(Some(name))
}

// Windows rejects these characters and reserved endings in a suggested name.
fn project_file_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    format!("{}.lcs", if name.is_empty() { "Project" } else { name })
}

/// Save the open project to a place chosen in the Windows dialog. The page
/// never supplies the path.
#[tauri::command]
pub async fn studio_save_project_copy(
    window: tauri::Window,
    state: tauri::State<'_, studio_app::Phase6>,
    args: serde_json::Value,
) -> StudioResult<Option<String>> {
    if window.label() != "main" {
        return Err("Manage projects in the main studio.".into());
    }
    #[cfg(windows)]
    {
        let owner=window.hwnd().map_err(|e|e.to_string())?.0 as usize;
        let lease=studio_app::claim_write()?;
        let state=state.inner().clone();
        tauri::async_runtime::spawn_blocking(move ||{
            let _lease=lease;
            let name=project_file_name(args["title"].as_str().unwrap_or_default());
            let Some(path)=choose_destination(owner,&name)? else {return Ok(None)};
            if !std::path::Path::new(&path).extension().is_some_and(|e|e.eq_ignore_ascii_case("lcs")) {
                return Err("Keep the .lcs ending so Studio can open this copy.".into());
            }
            state.save_project_copy(args,std::path::Path::new(&path))?;
            Ok(Some(path))
        }).await.map_err(|e|e.to_string())?
    }
    #[cfg(not(windows))]
    { let _=(state,args);Err("Save a copy is available in the Windows app.".into()) }
}

/// Add a project file chosen in the Windows dialog to this library.
#[tauri::command]
pub async fn studio_open_project_file(
    window: tauri::Window,
    state: tauri::State<'_, studio_app::Phase6>,
) -> StudioResult<Option<serde_json::Value>> {
    if window.label() != "main" {
        return Err("Manage projects in the main studio.".into());
    }
    #[cfg(windows)]
    {
        let owner=window.hwnd().map_err(|e|e.to_string())?.0 as usize;
        let lease=studio_app::claim_write()?;
        let state=state.inner().clone();
        tauri::async_runtime::spawn_blocking(move ||{
            let _lease=lease;
            let Some(path)=choose_document(owner,"Open a LogicCut Studio project","LogicCut project\0*.lcs\0\0")? else {return Ok(None)};
            state.import_project(std::path::Path::new(&path)).map(Some)
        }).await.map_err(|e|e.to_string())?
    }
    #[cfg(not(windows))]
    { let _=state;Err("Project files are available in the Windows app.".into()) }
}

#[tauri::command]
pub async fn studio_save_output(window: tauri::Window, file: String) -> StudioResult<Option<String>> {
    #[cfg(windows)]
    {
        let owner=window.hwnd().map_err(|e|e.to_string())?.0 as usize;
        let lease=studio_app::claim_write()?;
        tauri::async_runtime::spawn_blocking(move ||{
            let _lease=lease;
            let root=studio_app::application_root()?;
            studio_app::security::validate_paths(&serde_json::json!({"file": &file}),&root)?;
            let source=output_source(&studio_app::artifact_dir(&root),std::path::Path::new(&file))?;
            save_as(owner,&source)
        }).await.map_err(|e|e.to_string())?
    }
    #[cfg(not(windows))]
    { let _=(window,file);Err("Save a copy is available in the Windows app.".into()) }
}

#[cfg(all(test, windows))]
#[path = "media_picker_link_tests.rs"]
mod link_tests;

#[cfg(test)]
mod save_tests {
    use super::*;
    #[test]
    fn a_project_title_always_suggests_a_usable_file_name() {
        for (title, name) in [("Show 4", "Show 4.lcs"), ("Q&A: 9/12?", "Q&A- 9-12-.lcs"), (" .. ", "Project.lcs"), ("", "Project.lcs")] {
            assert_eq!(project_file_name(title), name);
        }
    }
    #[test]
    fn only_save_new_media_from_studio() {
        let dir=std::env::temp_dir().join(format!("studio-save-{}",uuid::Uuid::new_v4()));
        let files=dir.join("logiccut-jobs");
        std::fs::create_dir_all(&files).unwrap();
        let source=files.join("film.mp4");
        std::fs::write(&source,b"test output").unwrap();
        let private=files.join("metadata.json");
        std::fs::write(&private,b"private").unwrap();
        assert!(output_source(&dir,&private).is_err());
        let input=output_source(&dir,&source).unwrap();
        let dest=dir.join("copy.mp4");
        copy_new(&input,&dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(),b"test output");
        assert!(output_source(&dir,&dest).is_err());
        assert!(copy_new(&input,&dest).is_err());
        assert!(copy_new(&input,&dest.with_extension("wav")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(windows)]
pub(crate) fn choose_document(owner:usize, caption:&str,pattern:&str)->StudioResult<Option<String>>{
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let filter: Vec<_> = pattern.encode_utf16().collect();
    let title: Vec<_> = format!("{caption}\0")
        .encode_utf16()
        .collect();
    let mut path = vec![0u16; 32_768];
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: UTF-16 input buffers are terminated and the caller-owned output
    // buffer remains writable for the full synchronous lifetime of the dialog.
    if unsafe { GetOpenFileNameW(&mut options) } == 0 {
        // SAFETY: read immediately after GetOpenFileNameW on the same thread.
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(format!("Windows could not open the file picker ({code}).")),
        };
    }
    let len = path.iter().position(|&ch| ch == 0).unwrap_or(path.len());
    let path = String::from_utf16(&path[..len]).map_err(|_| "Invalid media filename")?;
    Ok(Some(path))
}
