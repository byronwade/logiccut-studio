#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod media_picker;
use studio_app::*;
use tauri::{Emitter, Manager};
/// Tauri would open the window itself, but keep the page's data in the person's
/// Windows profile and end the program without a word if the window fails.
fn open_window(app: &tauri::App, root: &std::path::Path, hidden: bool) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    startup::in_a_free_folder(root, |folder| {
        tauri::WebviewWindowBuilder::from_config(app.handle(), config)?
            .data_directory(folder)
            .visible(!hidden)
            .build()
            .map(|_| ())
    })
}
fn main() {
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
    let serve_ui = std::env::args().any(|a| a == "--serve-ui");
    let verify_ui = std::env::args().any(|a| a == "--verify-ui");
    startup::watch(serve_ui || verify_ui);
    let root = application_root().unwrap_or_else(|e| startup::stop(&startup::unexpected(&e)));
    startup::check(&root).unwrap_or_else(|text| startup::stop(&text));
    // Ask before the engine starts. Its window library would only find out later.
    if !serve_ui {
        startup::web_view(tauri::webview_version()).unwrap_or_else(|text| startup::stop(&text));
    }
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
    let state = StudioState::production().unwrap_or_else(|text| startup::stop(&text));
    let phase6 = Phase6::new(state.clone(), root.clone());
    memory::optimize_startup();
    if serve_ui {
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
        .manage(phase6)
        .setup(move |app| {
            startup::watched(
                startup::LIMIT,
                || {
                    startup::stop(&startup::window(
                        &"The window did not open within two minutes.",
                    ))
                },
                || open_window(app, &root, verify_ui),
            )
            .unwrap_or_else(|error| startup::stop(&startup::window(&error)));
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
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            studio_phase6,
            media_picker::studio_choose_media,
            media_picker::studio_preview_media,
            studio_window_minimize,
            studio_window_toggle_maximize,
            studio_window_close,
            studio_window_start_dragging,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                close_requested(window);
            }
        })
        .build(tauri::generate_context!())
        .expect("build LogicCut Studio")
        .run(|app, event| {
            if matches!(
                &event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                app.state::<Phase6>().shutdown_ai();
            }
            if matches!(event, tauri::RunEvent::Exit) {
                let _ = app.state::<StudioState>().shutdown();
            }
        });
}
