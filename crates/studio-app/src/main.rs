#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod feeds;
mod hotkeys;
mod library_ui;
mod media_picker;
#[tauri::command]
fn studio_feature_list() -> &'static str {
    include_str!(concat!(env!("OUT_DIR"), "/feature-list.json"))
}
use studio_app::*;
use tauri::{Emitter, Manager};
/// Set only by scripts/dev/build.py. The pages then come from a small server on
/// this computer, so a change to studio-ui shows up while Studio is open.
const DEV_PAGES: Option<&str> = option_env!("LOGICCUT_DEV_PAGES");
const NAME: &str = if DEV_PAGES.is_some() {
    "LogicCut Studio Dev"
} else {
    "LogicCut Studio"
};
/// A development build opens nothing until its own library and sign-in folders
/// are named, so it can never fall back to the real ones.
fn development(pages: &str) {
    let folder = |name| {
        std::env::var_os(name)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let library = folder("LOGICCUT_ARTIFACT_DIR");
    let used = application_root().ok().map(|root| artifact_dir(&root));
    if library.is_none() || used != library || folder("LOGICCUT_AUTH_HOME").is_none() {
        eprintln!("Open LogicCut Studio Dev from its shortcut. Nothing was opened.");
        std::process::exit(3);
    }
    security::register_origin(pages.into());
}
static CLOSE_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[tauri::command]
fn studio_close_ready(window: tauri::Window) {
    if window.label() == "main" {
        CLOSE_READY.store(true, std::sync::atomic::Ordering::Release);
    }
}
// Pop-outs load the same bundled assets and share the one capture owner.
// Only these local pages are allowed, and no device ID enters a window URL.
#[tauri::command]
async fn studio_panel(
    window: tauri::WebviewWindow,
    panel: String,
    action: String,
) -> Result<bool, String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    let (name, width, height, min_w, min_h) = match panel.as_str() {
        "devices" => ("Inputs", 1020., 722., 600., 480.),
        "source" => ("Source settings", 396., 660., 332., 360.),
        "color" => ("Color", 480., 560., 350., 400.),
        "outputs" => ("Destinations", 416., 730., 348., 420.),
        "audience" => ("Audience", 438., 740., 344., 422.),
        "chat" => ("Ask LogicCut", 420., 620., 350., 360.),
        "live" => ("Live controls", 416., 616., 352., 360.),
        _ => return Err("Unknown panel".into()),
    };
    let label = format!("panel-{panel}");
    if window.label() != "main" && window.label() != label {
        return Err("Open a panel from Studio.".into());
    }
    let app = window.app_handle();
    let child = app.get_webview_window(&label);
    if action == "exists" {
        return Ok(child.is_some());
    }
    if action == "close" {
        if let Some(child) = child {
            child.close().map_err(|e| e.to_string())?;
        }
        return Ok(false);
    }
    if action != "open" {
        return Err("Unknown window action".into());
    }
    if let Some(child) = child {
        let _ = child.unminimize();
        child.set_focus().map_err(|e| e.to_string())?;
    } else {
        let hidden = std::env::args().any(|arg| arg == "--verify-ui");
        WebviewWindowBuilder::new(
            app,
            &label,
            WebviewUrl::App(format!("prototype.html?panel={panel}").into()),
        )
        .title(format!("{name} · {NAME}"))
        .inner_size(width, height)
        .min_inner_size(min_w, min_h)
        .resizable(true)
        .visible(!hidden)
        .focused(!hidden)
        .background_color(tauri::window::Color(32, 32, 32, 255))
        .build()
        .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// While a stream key can be read, this window is missing from every picture
/// that this computer takes of its screen, our own included.
#[tauri::command]
fn studio_private(window: tauri::WebviewWindow, on: bool) -> Result<(), String> {
    window
        .set_content_protected(on)
        .map_err(|_| "The window could not be hidden from recordings.".into())
}
// Import is an explicit action in the local account sheet only. Do not
// register it with the loopback server, model tool registry or MCP clients.
#[tauri::command]
async fn studio_use_codex_sign_in(
    window: tauri::Window,
    previous: Option<bool>,
) -> StudioResult<serde_json::Value> {
    if !matches!(window.label(), "main" | "panel-chat") {
        return Err("Use the assistant account menu to connect.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        if previous == Some(true) {
            ai_chat::adopt_previous()
        } else {
            ai_chat::adopt_existing()
        }
    })
    .await
    .map_err(|_| "Studio could not connect to the account.".to_string())?
}
fn main() {
    if let Some(pages) = DEV_PAGES {
        development(pages);
    }
    // Upgrade only the earlier private Studio copy. This branch never
    // imports a shared sign-in, starts capture or connects to a service.
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--protect-studio-session"))
    {
        if ai_chat::initialize_storage().is_err() {
            std::process::exit(2)
        }
        return;
    }
    // Stdio clients connect to an approved desktop session. They must never
    // take ownership of OBS or open a second native window.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--studio-mcp")) {
        if studio_mcp::serve_stdio().is_err() {
            std::process::exit(1);
        }
        return;
    }
    if std::env::args().any(|a| a == "--benchmark-live") {
        match benchmark_live() {
            Ok(report) => {
                println!("{report}");
                if report["passed"] != true {
                    std::process::exit(1);
                }
            }
            Err(error) => {
                println!("{}", serde_json::json!({"passed":false,"error":error}));
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|a| a == "--probe-live") {
        match probe_live() {
            Ok(report) => println!("{}", serde_json::to_string(&report).unwrap()),
            Err(error) => {
                println!("{}", serde_json::json!({"passed":false,"error":error}));
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|a| a == "--ipc-test") {
        run_headless_ipc().expect("headless IPC");
        return;
    }
    library_ui::prepare();
    // Tauri otherwise sizes its async pool to every logical CPU, and its
    // blocking pool defaults to hundreds of threads. OBS already owns its GPU,
    // capture and audio threads; IPC needs only a small bounded executor.
    let async_runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(6)
        .thread_name("studio-ipc")
        .enable_all()
        .build()
        .expect("studio async runtime");
    tauri::async_runtime::set(async_runtime.handle().clone());
    if ai_chat::initialize_storage().is_err() {
        eprintln!("Studio sign-in storage is unavailable. Other tools are available.");
    }
    let state = StudioState::production().expect("initialize studio");
    let phase6 = Phase6::new(
        state.clone(),
        application_root().expect("application directory"),
    );
    if std::env::args().any(|a| a == "--phase6-live") {
        if let Ok(cameras) = state.list_cameras(false) {
            if let Some(camera) = cameras["connected_cameras"].as_array().and_then(|c| {
                c.iter().find(|c| {
                    c["name"]
                        .as_str()
                        .is_some_and(|s| s.to_lowercase().contains("c922"))
                })
            }) {
                let _ = state.select_camera(
                    camera["device_id"].as_str().unwrap_or("").into(),
                    camera["name"].as_str().unwrap_or("").into(),
                );
            }
        }
        if let Ok(mics) = phase6.request("microphones", serde_json::json!({})) {
            if let Some(mic) = mics["microphones"].as_array().and_then(|m| {
                m.iter()
                    .find(|m| m["name"].as_str().is_some_and(|s| s.contains("Shure MV7+")))
            }) {
                let _ = phase6.request("connect_microphone", mic.clone());
            }
        }
    }
    memory::optimize_startup();
    if std::env::args().any(|a| a == "--serve-ui") {
        control_server::serve(phase6).expect("control server");
        return;
    }
    #[cfg(windows)]
    unsafe {
        extern "system" {
            fn FreeConsole() -> i32;
        }
        FreeConsole();
    }
    tauri::Builder::default()
        .manage(state)
        .manage(lighting::LightingHub::default())
        .manage(studio_mcp::Connection::default())
        .manage(phase6)
        .manage(channels::ChannelHub::default())
        .manage(feeds::FeedHub::default())
        .manage(hotkeys::Keys::default())
        .manage(soundboard::Bank::default())
        .manage(ToolDesk::default())
        .setup(|app| {
            if std::env::args().any(|a| a == "--verify-ui") {
                app.get_webview_window("main").unwrap().hide()?;
            }
            let ai_handle = app.handle().clone();
            app.state::<Phase6>()
                .set_ai_progress(std::sync::Arc::new(move |event| {
                    let _ = ai_handle.emit("studio-ai", event);
                }));
            let handle = app.handle().clone();
            app.state::<StudioState>()
                .set_tool_events(move |card| {
                    let _ = handle.emit("studio-tool", card);
                })
                .map_err(std::io::Error::other)?;
            let handle = app.handle().clone();
            app.state::<StudioState>()
                .set_on_air(move |scenes| {
                    let _ = handle.emit("studio-on-air", scenes);
                })
                .map_err(std::io::Error::other)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            studio_phase6,
            studio_production,
            studio_use_codex_sign_in,
            library_ui::studio_show_storage,
            studio_panel,
            studio_private,
            studio_graphic_frame,
            studio_share_frame,
            feeds::studio_data_channel,
            resources::studio_resource,
            channels::studio_channel,
            studio_feature_list,
            creative::studio_shot,
            isolation::studio_isolated,
            studio_movie,
            studio_tool,
            lighting::studio_light,
            studio_mcp::studio_mcp,
            hotkeys::studio_hotkeys,
            ai_chat::own::studio_models,
            accounts::studio_accounts,
            soundboard::studio_sound,
            media_picker::studio_choose_media,
            media_picker::studio_choose_processing,
            media_picker::studio_save_output,
            media_picker::studio_save_project_copy,
            media_picker::studio_open_project_file,
            media_picker::studio_preview_media,
            media_picker::studio_clip_peaks,
            studio_window_minimize,
            studio_window_toggle_maximize,
            studio_close_ready,
            studio_window_close,
            way_out::studio_close_now,
            studio_window_start_dragging,
        ])
        .build(tauri::generate_context!())
        .expect("build LogicCut Studio")
        .run(|app, event| {
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } = &event
            {
                if label == "main"
                    && CLOSE_READY.load(std::sync::atomic::Ordering::Acquire)
                    && app.emit_to("main", "studio-close-request", ()).is_ok()
                {
                    api.prevent_close();
                }
            }
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } = &event
            {
                if label == "main" {
                    for (id, child) in app.webview_windows() {
                        if id.starts_with("panel-") {
                            let _ = child.destroy();
                        }
                    }
                } else if let Some(panel) = label.strip_prefix("panel-") {
                    let _ = app.emit_to("main", "studio-panel-closed", panel);
                }
            }
            if matches!(
                &event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                app.state::<Phase6>().shutdown_ai();
            }
            if matches!(event, tauri::RunEvent::Exit) {
                way_out::end_after(way_out::LONGEST);
                let _ = app.state::<StudioState>().shutdown();
                studio_app::stop_launching();
                ai_chat::own::goodbye();
            }
        });
}
