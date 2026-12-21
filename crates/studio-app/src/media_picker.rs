//! The Windows picker only returns a validated local path. It never queues work.
use studio_app::StudioResult;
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
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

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
    let filter: Vec<_> = pattern.encode_utf16().collect();
    let title: Vec<_> = "Choose media for LogicCut Studio\0"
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
    let resolved = file
        .canonicalize()
        .map_err(|_| "This file is unavailable.")?;
    let storage = studio_app::artifact_dir(&root);
    let owned = ["recordings", "logiccut-jobs"].iter().any(|name| {
        storage
            .join(name)
            .canonicalize()
            .is_ok_and(|directory| resolved.starts_with(directory))
    });
    if !owned {
        return Err("Use the folder button to choose this file for preview.".into());
    }
    scope.allow_file(file).map_err(|e| e.to_string())
}
