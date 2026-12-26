//! Shared policy for HTTP, native IPC, AI tools and media workers.
use crate::StudioResult;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use subtle::ConstantTimeEq;

pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data: blob: http://127.0.0.1:*; connect-src 'self' ipc: http://ipc.localhost http://127.0.0.1:*; base-uri 'none'; frame-ancestors 'none'; form-action 'none'; object-src 'none'";
pub fn token_equal(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}
fn origins() -> &'static Mutex<Vec<String>> {
    static ORIGINS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    ORIGINS.get_or_init(|| {
        Mutex::new(vec![
            "http://tauri.localhost".into(),
            "https://tauri.localhost".into(),
            "tauri://localhost".into(),
        ])
    })
}
pub fn register_origin(origin: String) {
    origins().lock().unwrap().push(origin);
}
pub fn header<'a>(headers: &'a str, key: &str) -> Result<Option<&'a str>, u16> {
    let mut values = headers
        .lines()
        .skip(1)
        .filter_map(|s| s.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case(key));
    let value = values.next().map(|(_, v)| v.trim());
    if values.next().is_some() {
        return Err(400);
    }
    Ok(value)
}
pub fn validate_headers(headers: &str, port: u16, preview: bool) -> Result<(), u16> {
    if header(headers, "host")? != Some(format!("127.0.0.1:{port}").as_str()) {
        return Err(403);
    }
    if header(headers, "transfer-encoding")?.is_some() {
        return Err(400);
    }
    if let Some(length) = header(headers, "content-length")? {
        let n = length.parse::<usize>().map_err(|_| 400u16)?;
        if n > if preview { 0 } else { 65536 } {
            return Err(413);
        }
    }
    if let Some(origin) = header(headers, "origin")? {
        let same = origin == format!("http://127.0.0.1:{port}");
        if !(same || preview && origins().lock().unwrap().iter().any(|s| s == origin)) {
            return Err(403);
        }
    }
    Ok(())
}
fn normal_local(text: &str) -> bool {
    let text = text.replace('\\', "/");
    let absolute = if cfg!(windows) {
        text.as_bytes().get(1) == Some(&b':') && text.as_bytes().get(2) == Some(&b'/')
    } else {
        text.starts_with('/')
    };
    absolute
        && !text.starts_with("//")
        && !text.chars().any(char::is_control)
        && !text
            .split('/')
            .any(|s| s == ".." || s == "." || s.ends_with([' ', '.']))
        && !text.get(3..).unwrap_or("").contains(':')
}
fn contained(path: &Path, root: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let mut ancestor = path;
    while !ancestor.exists() {
        let Some(parent) = ancestor.parent() else {
            return false;
        };
        ancestor = parent;
    }
    ancestor.canonicalize().is_ok_and(|p| p.starts_with(root))
}
/// The assistant's sign-in and the window's own data are never a place for media.
fn private_folder(path: &Path, root: &Path) -> bool {
    let fold = |p: &Path| PathBuf::from(p.to_string_lossy().replace('/', "\\").to_lowercase());
    let mut existing = path;
    while !existing.exists() {
        match existing.parent() {
            Some(parent) => existing = parent,
            None => break,
        }
    }
    let resolved = existing.canonicalize().ok();
    [
        crate::ai_chat::ACCOUNT_FOLDER,
        crate::startup::WINDOW_FOLDER,
    ]
    .iter()
    .map(|name| crate::artifact_dir(root).join(name))
    .any(|own| {
        fold(path).starts_with(fold(&own))
            || own
                .canonicalize()
                .is_ok_and(|own| resolved.as_ref().is_some_and(|p| p.starts_with(own)))
    })
}
pub fn validate_paths(value: &Value, root: &Path) -> StudioResult<()> {
    fn walk(value: &Value, root: &Path, depth: usize) -> StudioResult<()> {
        if depth > 32 {
            return Err("Invalid path: nesting limit".into());
        }
        match value {
            Value::Object(o) => {
                for (key, v) in o {
                    let k = key.to_ascii_lowercase();
                    if k == "json_or_path" && v.is_string() {
                        return Err(
                            "Invalid path: import a collection object through the Studio interface"
                                .into(),
                        );
                    }
                    let is_path = matches!(
                        k.as_str(),
                        "file"
                            | "camera"
                            | "mic"
                            | "image_path"
                            | "local_file"
                            | "output"
                            | "output_dir"
                            | "output_path"
                            | "directory"
                            | "script"
                            | "manifest"
                            | "recording"
                    ) || k.ends_with("_path");
                    if let Some(text) = v.as_str().filter(|s| !s.is_empty() && is_path) {
                        if !normal_local(text) {
                            return Err(
                                "Invalid path: choose a normal absolute local media path".into()
                            );
                        }
                        let p = Path::new(text);
                        if private_folder(p, root) {
                            return Err(
                                "Invalid path: Studio keeps its own data there. Choose another folder."
                                    .into(),
                            );
                        }
                        let output = matches!(
                            k.as_str(),
                            "output" | "output_dir" | "output_path" | "directory"
                        );
                        if output {
                            let base=crate::artifact_dir(root);
                            if !p.starts_with(&base) || !contained(p,&base)
                            {
                                return Err(
                                    "Invalid path: outputs must stay inside the Studio library".into()
                                );
                            }
                        } else {
                            let ext = p
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if ![
                                "mp4", "mkv", "mov", "webm", "avi", "wav", "flac", "mp3", "m4a",
                                "aac", "ogg", "png", "jpg", "jpeg", "cube",
                            ]
                            .contains(&ext.as_str())
                                || !p.is_file()
                            {
                                return Err(
                                    "Invalid path: select an existing media or LUT file".into()
                                );
                            }
                            let resolved = p
                                .canonicalize()
                                .map_err(|_| "Invalid path: inaccessible media")?;
                            if resolved
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_none_or(|e| !e.eq_ignore_ascii_case(&ext))
                            {
                                return Err(
                                    "Invalid path: media links must retain their media extension"
                                        .into(),
                                );
                            }
                        }
                    }
                    walk(v, root, depth + 1)?;
                }
            }
            Value::Array(a) => {
                for v in a {
                    walk(v, root, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    walk(value, root, 0)
}
/// Credentials and capabilities are written only after restricting the container.
pub fn private_path(path: &Path, directory: bool) -> StudioResult<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let user = format!(
            "{}\\{}",
            std::env::var("USERDOMAIN").map_err(|_| "Account domain unavailable")?,
            std::env::var("USERNAME").map_err(|_| "Account name unavailable")?
        );
        let grant = format!("{user}:{}F", if directory { "(OI)(CI)" } else { "" });
        let ok = std::process::Command::new(crate::programs::system("icacls.exe"))
            .arg(path)
            .args(["/inheritance:r", "/grant:r", &grant])
            .creation_flags(0x08000000)
            // Never pass on Studio's own input handle. A launcher can leave it stale.
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|_| "Could not protect local storage")?;
        if !ok.success() {
            return Err("Could not restrict local storage permissions".into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(if directory { 0o700 } else { 0o600 }),
        )
        .map_err(|_| "Could not protect local storage")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn frontend_requires_external_scripts_and_safe_dom_rendering() {
        assert!(!include_str!("../../../studio-ui/studio.js").contains("innerHTML"));
        assert!(CSP.contains("script-src 'self';"));
        assert!(!CSP.contains("unsafe-eval"));
    }
    #[cfg(windows)]
    #[test]
    fn storage_is_protected_when_the_launcher_left_a_stale_input_handle() {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetStdHandle(id: u32) -> isize;
            fn SetStdHandle(id: u32, handle: isize) -> i32;
        }
        const INPUT: u32 = -10i32 as u32;
        let folder = tempfile::tempdir().unwrap();
        let before = unsafe { GetStdHandle(INPUT) };
        assert_ne!(unsafe { SetStdHandle(INPUT, 0x7ff0) }, 0);
        let result = private_path(folder.path(), true);
        unsafe { SetStdHandle(INPUT, before) };
        assert!(result.is_ok(), "{result:?}");
    }
    #[test]
    fn strict_host_origin_and_token() {
        for value in ["127.0.0.1:45.evil.test", "127.0.0.1:456", "evil.test"] {
            assert_eq!(
                validate_headers(
                    &format!("POST /api HTTP/1.1\r\nHost: {value}\r\n"),
                    45,
                    false
                ),
                Err(403)
            );
        }
        assert_eq!(
            validate_headers(
                "POST /api HTTP/1.1\r\nHost: 127.0.0.1:45\r\nOrigin: https://evil.test\r\n",
                45,
                false
            ),
            Err(403)
        );
        assert_eq!(
            header("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n", "host"),
            Err(400)
        );
        assert!(token_equal("same", "same"));
        assert!(!token_equal("same", "samp"));
        assert!(!token_equal("", "same"));
    }
    #[test]
    fn tool_jobs_are_only_for_the_person_at_the_main_window() {
        // Neither the local server, an AI tool nor a script may name this command.
        for source in [
            include_str!("ai_chat.rs"),
            include_str!("control_server.rs"),
            include_str!("phase6.rs"),
            include_str!("../../logiccut-mcp/src/lib.rs"),
            include_str!("../../logiccut-mcp/src/main.rs"),
        ] {
            for name in ["studio_tool\"", "tool_request", "media-tools", "media-deliver"] {
                assert!(!source.contains(name), "{name}");
            }
        }
        let command = include_str!("tool_jobs.rs").split("pub async fn studio_tool(").nth(1).unwrap();
        let guard = command.find(r#"if window.label() != "main""#).unwrap();
        assert!(guard < command.find("tool_request").unwrap());
        // Only the page's player gets a file, and only one that the job owns.
        let opened = command.find("allow_file").unwrap();
        assert!(guard < opened && command.find(r#"action == "look""#).unwrap() < opened);
        assert_eq!(include_str!("tool_jobs.rs").matches("allow_file").count(), 1);
    }
    #[test]
    fn keys_are_changed_only_in_the_main_window() {
        // Neither the local server, an AI tool nor a script may name this command.
        for source in [
            include_str!("control_server.rs"),
            include_str!("phase6.rs"),
            include_str!("../../logiccut-mcp/src/lib.rs"),
            include_str!("../../logiccut-mcp/src/main.rs"),
        ] {
            for name in ["studio_models", "model-keys", "model-prefs", "key_set"] {
                assert!(!source.contains(name), "{name}");
            }
        }
        let command = include_str!("ai_chat/own.rs").split("pub async fn studio_models(").nth(1).unwrap();
        let guard = command.find(r#"if window.label() != "main""#).unwrap();
        assert!(guard < command.find("request(").unwrap());
        // A key type that can be printed or saved would end up in a log.
        let store = include_str!("ai_chat/own/store.rs");
        let (before, _) = store.split_once("pub(super) struct Secret").unwrap();
        assert!(before.ends_with("#[derive(Clone)]\n") || before.ends_with("#[derive(Clone)]\r\n"));
        assert!(!store.contains("Debug for Secret") && !store.contains("Serialize for Secret"));
        // Nothing here may print, and only fixed sentences go to the page.
        for source in [store, include_str!("ai_chat/own.rs"), include_str!("ai_chat/own/wire.rs"),
            include_str!("ai_chat/own/turn.rs"), include_str!("ai_chat/own/company.rs")] {
            for name in ["println!", "eprintln!", "dbg!", "print!("] {
                assert!(!source.contains(name), "{name}");
            }
        }
    }
    #[test]
    fn paths_reject_traversal_unc_arbitrary_files_and_escaping_links() {
        let d = tempfile::tempdir().unwrap();
        assert!(validate_paths(&json!({"json_or_path":"{\"sources\":[]}"}), d.path()).is_err());
        for path in [
            r"C:\a\..\auth.json",
            r"\\server\share\movie.mp4",
            r"\\?\C:\a\x.mp4",
            r"C:\a\.codex\auth.json",
            "-i",
            "relative.mp4",
        ] {
            assert!(validate_paths(&json!({"config":{"file":path}}), d.path()).is_err());
        }
        assert!(validate_paths(
            &json!({"output_path":d.path().join("outside.mkv")}),
            d.path()
        )
        .is_err());
        let media = d.path().join("a.wav");
        std::fs::write(&media, []).unwrap();
        assert!(validate_paths(&json!({"file":media}), d.path()).is_ok());
    }
    #[test]
    fn no_request_reaches_the_sign_in_or_the_windows_own_data() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("target");
        std::fs::create_dir_all(target.join("recordings")).unwrap();
        let allowed = target.join("recordings/take.mkv");
        assert!(validate_paths(&json!({"output_path":allowed}), d.path()).is_ok());
        for made in [false, true] {
            for name in ["codex", "CODEX", "webview", "Webview"] {
                let folder = target.join(name);
                if made {
                    std::fs::create_dir_all(&folder).unwrap();
                    std::fs::write(folder.join("picture.png"), []).unwrap();
                }
                for request in [
                    json!({"output_dir":folder}),
                    json!({"arguments":{"output_path":folder.join("sessions/take.mkv")}}),
                    json!({"file":folder.join("picture.png")}),
                ] {
                    let refused = validate_paths(&request, d.path()).unwrap_err();
                    assert!(
                        refused.contains("Studio keeps its own data"),
                        "{request} {refused}"
                    );
                }
            }
        }
        // A name that only begins the same way is an ordinary folder.
        assert!(
            validate_paths(&json!({"output_dir":target.join("codex-takes")}), d.path()).is_ok()
        );
    }
}
