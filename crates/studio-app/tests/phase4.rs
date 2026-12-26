use serde_json::{json, Value};
use std::path::Path;
use studio_app::{handle_ipc, StudioState};

/// Name and text of every source file that ends up in the download.
fn shared_files() -> Vec<(String, String)> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<_> = [
        "scripts/logiccut_worker.py",
        "crates/studio-app/tauri.conf.json",
        "README.md",
        "THIRD_PARTY_NOTICES.md",
    ]
    .map(|name| source.join(name))
    .into();
    let mut folders = vec![source.join("studio-ui")];
    for entry in std::fs::read_dir(source.join("crates")).unwrap() {
        folders.push(entry.unwrap().path().join("src"));
    }
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            // Fonts are not text.
            Some((name, std::fs::read_to_string(&path).ok()?))
        })
        .collect()
}
#[test]
fn shared_files_name_no_ones_own_devices_or_folders() {
    let files = shared_files();
    assert!(files.len() > 30);
    for (name, text) in files {
        let text = text.to_lowercase().replace("\\\\", "\\").replace('/', "\\");
        for word in ["c922", "shure", "mv7", "192.168.50.", "leaks", r"c:\users\"] {
            assert!(!text.contains(word), "{name}: {word}");
        }
    }
}
/// A folder that is fixed at build time only exists on the PC that built Studio.
#[test]
fn only_the_folder_helper_knows_where_studio_was_built() {
    let found: Vec<_> = shared_files()
        .into_iter()
        .filter(|(_, text)| text.contains("CARGO_MANIFEST_DIR"))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(found, ["folders.rs"]);
}
#[test]
fn the_window_and_the_program_have_the_same_version() {
    let window: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(window["version"], env!("CARGO_PKG_VERSION"));
    let readme = include_str!("../../../README.md");
    let download = format!("LogicCut-Studio-v{}-win64.zip", env!("CARGO_PKG_VERSION"));
    assert!(readme.contains(&download));
}

#[test]
fn offline_session_never_reports_fake_cameras_or_preview_frames() {
    let state = StudioState::mock().unwrap();
    let bootstrap = serde_json::to_value(state.bootstrap().unwrap()).unwrap();
    for key in [
        "obs_live",
        "droidcam_loaded",
        "dshow_loaded",
        "droidcam_source_created",
        "has_non_black_frame",
    ] {
        assert_eq!(bootstrap[key], false, "{key}");
    }
    assert!(bootstrap["preview_url"].is_null());
    assert_eq!(bootstrap["connected_cameras"], json!([]));
    let frame = state.live_preview_frame().unwrap();
    assert_eq!(frame["frames_rendered"], 0);
    for command in [
        "studio_list_cameras",
        "studio_refresh_cameras",
        "studio_select_camera",
        "studio_connect_droidcam",
    ] {
        let result = handle_ipc(
            &state,
            command,
            json!({"deviceId":"invented","name":"Fake camera","wifiIp":"192.0.2.10","wifiPort":4747,"mode":"wifi","activate":true}),
        );
        assert!(
            result.is_err(),
            "{command} must reject offline device access"
        );
    }
    state.shutdown().unwrap();
    assert!(
        state.bootstrap().is_err(),
        "shutdown must join and close the owner thread"
    );
}

#[test]
fn camera_inputs_are_validated_without_touching_devices() {
    let s = StudioState::mock().unwrap();
    assert!(s
        .connect_droidcam("not-an-ip".into(), 4747, "wifi".into(), true, None)
        .unwrap_err()
        .contains("your phone's address"));
    assert!(s
        .connect_droidcam("192.0.2.10".into(), 0, "wifi".into(), true, None)
        .is_err());
    assert!(s
        .connect_droidcam("192.0.2.10".into(), 4747, "invalid".into(), true, None)
        .unwrap_err()
        .contains("wifi or usb"));
    s.shutdown().unwrap();
}
