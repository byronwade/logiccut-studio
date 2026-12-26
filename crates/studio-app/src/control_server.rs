//! Loopback only, random port and per-process capability. Four bounded workers.
use crate::{Phase6, StudioResult};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
pub fn serve(state: Phase6) -> StudioResult<()> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let token = uuid::Uuid::new_v4().to_string();
    crate::security::register_origin(format!(
        "http://127.0.0.1:{}",
        listener.local_addr().unwrap().port()
    ));
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let receipt =
        json!({"url":format!("http://127.0.0.1:{port}/#token={token}"),"pid":std::process::id()});
    std::fs::create_dir_all(crate::artifact_dir(&state.root)).map_err(|e| e.to_string())?;
    let receipt_path = crate::artifact_dir(&state.root).join("phase6-server.json");
    let pending = receipt_path.with_extension("private");
    std::fs::write(&pending, []).map_err(|e| e.to_string())?;
    crate::security::private_path(&pending, false)?;
    std::fs::write(&pending, receipt.to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(pending, receipt_path).map_err(|e| e.to_string())?;
    let listener = Arc::new(listener);
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let workers = (0..4)
        .map(|_| {
            let listener = listener.clone();
            let token = token.clone();
            let state = state.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut s, _)) => {
                            let _ = connection(&mut s, &state, &token, &stop);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(15))
                        }
                        Err(_) => break,
                    }
                }
            })
        })
        .collect::<Vec<_>>();
    for worker in workers {
        let _ = worker.join();
    }
    state.studio.shutdown()?;
    Ok(())
}
pub(crate) fn response(
    s: &mut TcpStream,
    status: &str,
    mime: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write!(s,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {}\r\nReferrer-Policy: no-referrer\r\n\r\n",body.len(),crate::security::CSP)?;
    s.write_all(body)?;
    s.flush()?;
    if status.starts_with(['4', '5']) {
        // Send a FIN before boundedly draining rejected body bytes. On Winsock,
        // closing with unread request data can reset away the 401/413 response.
        let _ = s.shutdown(std::net::Shutdown::Write);
        let _ = s.set_read_timeout(Some(Duration::from_millis(20)));
        let deadline = std::time::Instant::now() + Duration::from_millis(100);
        let mut drained = 0;
        let mut buffer = [0u8; 4096];
        while drained < 131072 && std::time::Instant::now() < deadline {
            match s.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => drained += n,
            }
        }
    }
    Ok(())
}
fn connection(
    s: &mut TcpStream,
    state: &Phase6,
    token: &str,
    stop: &AtomicBool,
) -> StudioResult<()> {
    // Winsock accepts inherit the listener's nonblocking flag. Deadlines
    // require blocking clients, including when headers and bodies arrive apart.
    s.set_nonblocking(false).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let mut bytes = Vec::with_capacity(4096);
    let mut b = [0u8; 2048];
    let header_end = loop {
        if start.elapsed() > Duration::from_secs(3) || bytes.len() > 8192 {
            return response(
                s,
                "431 Request Header Fields Too Large",
                "text/plain",
                b"Invalid headers",
            )
            .map_err(|e| e.to_string());
        }
        let n = s.read(&mut b).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&b[..n]);
        if let Some(i) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    if header_end > 8192 {
        return response(
            s,
            "431 Request Header Fields Too Large",
            "text/plain",
            b"Headers too large",
        )
        .map_err(|e| e.to_string());
    }
    let header = String::from_utf8_lossy(&bytes[..header_end]).to_string();
    let first = header.lines().next().unwrap_or("");
    let path = first
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/");
    if let Err(status) = crate::security::validate_headers(
        &header,
        s.local_addr().map_err(|e| e.to_string())?.port(),
        false,
    ) {
        return response(
            s,
            if status == 400 {
                "400 Bad Request"
            } else if status == 413 {
                "413 Payload Too Large"
            } else {
                "403 Forbidden"
            },
            "text/plain",
            b"Invalid request origin or host",
        )
        .map_err(|e| e.to_string());
    }
    if path == "/api" || path == "/api/chat/stream" {
        let authorized = crate::security::header(&header, "x-studio-token")
            .ok()
            .flatten()
            .is_some_and(|v| crate::security::token_equal(v, token));
        if !authorized {
            return response(
                s,
                "401 Unauthorized",
                "application/json",
                br#"{"error":"Capability required"}"#,
            )
            .map_err(|e| e.to_string());
        }
        if !first.starts_with("POST ") {
            return response(s, "405 Method Not Allowed", "text/plain", b"POST required")
                .map_err(|e| e.to_string());
        }
        let length = match crate::security::header(&header, "content-length")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<usize>().ok())
        {
            Some(n) => n,
            None => {
                return response(
                    s,
                    "400 Bad Request",
                    "text/plain",
                    b"Content-Length required",
                )
                .map_err(|e| e.to_string())
            }
        };
        if length > 65536 {
            return response(s, "413 Payload Too Large", "text/plain", b"Body too large")
                .map_err(|e| e.to_string());
        }
        while bytes.len() < header_end + length {
            if start.elapsed() > Duration::from_secs(4) {
                return Err("Slow request body".into());
            }
            let n = s.read(&mut b).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("Incomplete body".into());
            }
            bytes.extend_from_slice(&b[..n]);
        }
        let req: Value = match serde_json::from_slice(&bytes[header_end..header_end + length]) {
            Ok(v) => v,
            Err(_) => {
                return response(s, "400 Bad Request", "text/plain", b"Invalid JSON")
                    .map_err(|e| e.to_string())
            }
        };
        let args = req.get("args").cloned().unwrap_or(json!({}));
        if crate::security::validate_paths(&args, &state.root).is_err() {
            return response(
                s,
                "400 Bad Request",
                "application/json",
                br#"{"error":"Invalid local media path"}"#,
            )
            .map_err(|e| e.to_string());
        }
        if path == "/api/chat/stream" {
            s.set_write_timeout(Some(Duration::from_secs(5)))
                .map_err(|e| e.to_string())?;
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {}\r\n\r\n",crate::security::CSP).map_err(|e|e.to_string())?;
            let socket = std::sync::Arc::new(std::sync::Mutex::new(
                s.try_clone().map_err(|e| e.to_string())?,
            ));
            let cancel_state = state.clone();
            let progress: crate::ai_chat::Progress = std::sync::Arc::new(move |event| {
                let terminal = matches!(event["type"].as_str(), Some("complete" | "error"));
                if let Ok(mut socket) = socket.lock() {
                    if write!(socket, "data: {}\n\n", obs_bridge::redact(event))
                        .and_then(|_| socket.flush())
                        .is_err()
                        && !terminal
                    {
                        cancel_state.cancel_ai();
                    }
                }
            });
            let result = state.chat_stream(args, progress.clone());
            progress(match result {
                Ok(v) => json!({"type":"complete","result":v}),
                Err(e) => e.event(),
            });
            return Ok(());
        }
        let op = req["op"].as_str().unwrap_or("");
        let result = if op == "shutdown" {
            state.shutdown_ai();
            stop.store(true, Ordering::Release);
            Ok(json!({"shutdown":true}))
        } else {
            state.request(op, req.get("args").cloned().unwrap_or(json!({})))
        };
        let body = match result {
            Ok(v) => json!({"ok":true,"result":obs_bridge::redact(v)}),
            Err(e) => json!({"ok":false,"error":e}),
        };
        response(
            s,
            if body["ok"] == false
                && body["error"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Invalid path"))
            {
                "400 Bad Request"
            } else {
                "200 OK"
            },
            "application/json",
            &serde_json::to_vec(&body).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    } else {
        let (file, mime) = match path {
            "/" | "/prototype.html" => ("prototype.html", "text/html; charset=utf-8"),
            "/control-room.js" => ("control-room.js", "text/javascript; charset=utf-8"),
            "/panels.js" => ("panels.js", "text/javascript; charset=utf-8"),
            "/open-at.js" => ("open-at.js", "text/javascript; charset=utf-8"),
            "/model-picker.js" => ("model-picker.js", "text/javascript; charset=utf-8"),
            "/settings-page.js" => ("settings-page.js", "text/javascript; charset=utf-8"),
            "/column.js" => ("column.js", "text/javascript; charset=utf-8"),
            "/levels.js" => ("levels.js", "text/javascript; charset=utf-8"),
            "/model-desk.js" => ("model-desk.js", "text/javascript; charset=utf-8"),
            "/tabs.js" => ("tabs.js", "text/javascript; charset=utf-8"),
            "/live-board.js" => ("live-board.js", "text/javascript; charset=utf-8"),
            "/model-picker.css" => ("model-picker.css", "text/css; charset=utf-8"),
            "/settings-page.css" => ("settings-page.css", "text/css; charset=utf-8"),
            "/live-board.css" => ("live-board.css", "text/css; charset=utf-8"),
            "/devices.js" => ("devices.js", "text/javascript; charset=utf-8"),
            "/color.js" => ("color.js", "text/javascript; charset=utf-8"),
            "/live.js" => ("live.js", "text/javascript; charset=utf-8"),
            "/plugins.js" => ("plugins.js", "text/javascript; charset=utf-8"),
            "/workspace.js" => ("workspace.js", "text/javascript; charset=utf-8"),
            "/safety.js" => ("safety.js", "text/javascript; charset=utf-8"),
            "/placement.js" => ("placement.js", "text/javascript; charset=utf-8"),
            "/placement-keys.js" => ("placement-keys.js", "text/javascript; charset=utf-8"),
            "/scanning.js" => ("scanning.js", "text/javascript; charset=utf-8"),
            "/scan-volume.js" => ("scan-volume.js", "text/javascript; charset=utf-8"),
            "/stage3d.js" => ("stage3d.js", "text/javascript; charset=utf-8"),
            "/set-editor.js" => ("set-editor.js", "text/javascript; charset=utf-8"),
            "/set-builder.js" => ("set-builder.js", "text/javascript; charset=utf-8"),
            "/three.min.js" => ("three.min.js", "text/javascript; charset=utf-8"),
            "/quick-take.js" => ("quick-take.js", "text/javascript; charset=utf-8"),
            "/lighting.js" => ("lighting.js", "text/javascript; charset=utf-8"),
            "/animation-workspace.js" => ("animation-workspace.js", "text/javascript; charset=utf-8"),
            "/rig-setup.js" => ("rig-setup.js", "text/javascript; charset=utf-8"),
            "/movie-model.js" => ("movie-model.js", "text/javascript; charset=utf-8"),
            "/movie.js" => ("movie.js", "text/javascript; charset=utf-8"),
            "/tool-jobs.js" => ("tool-jobs.js", "text/javascript; charset=utf-8"),
            "/captions.js" => ("captions.js", "text/javascript; charset=utf-8"),
            "/caption-words.js" => ("caption-words.js", "text/javascript; charset=utf-8"),
            "/cuts.js" => ("cuts.js", "text/javascript; charset=utf-8"),
            "/word-cut.js" => ("word-cut.js", "text/javascript; charset=utf-8"),
            "/tighten.js" => ("tighten.js", "text/javascript; charset=utf-8"),
            "/layer-motion.js" => ("layer-motion.js", "text/javascript; charset=utf-8"),
            "/choreography.js" => ("choreography.js", "text/javascript; charset=utf-8"),
            "/motion-sequence.js" => ("motion-sequence.js", "text/javascript; charset=utf-8"),
            "/editable-session.js" => ("editable-session.js", "text/javascript; charset=utf-8"),
            "/editable-view.js" => ("editable-view.js", "text/javascript; charset=utf-8"),
            "/editable-surface.js" => ("editable-surface.js", "text/javascript; charset=utf-8"),
            "/editable-set.js" => ("editable-set.js", "text/javascript; charset=utf-8"),
            "/shot-desk.js" => ("shot-desk.js", "text/javascript; charset=utf-8"),
            "/studio-mcp.js" => ("studio-mcp.js", "text/javascript; charset=utf-8"),
            "/isolated.js" => ("isolated.js", "text/javascript; charset=utf-8"),
            "/feature-list.js" => ("feature-list.js", "text/javascript; charset=utf-8"),
            "/board.js" => ("board.js", "text/javascript; charset=utf-8"),
            "/insert.js" => ("insert.js", "text/javascript; charset=utf-8"),
            "/outline.js" => ("outline.js", "text/javascript; charset=utf-8"),
            "/chat-overlay.js" => ("chat-overlay.js", "text/javascript; charset=utf-8"),
            "/studio-actions.js" => ("studio-actions.js", "text/javascript; charset=utf-8"),
            "/copilot.js" => ("copilot.js", "text/javascript; charset=utf-8"),
            "/assistant.js" => ("assistant.js", "text/javascript; charset=utf-8"),
            "/assistant-notes.js" => ("assistant-notes.js", "text/javascript; charset=utf-8"),
            "/channels.js" => ("channels.js", "text/javascript; charset=utf-8"),
            "/stream-setup.js" => ("stream-setup.js", "text/javascript; charset=utf-8"),
            "/streamer.js" => ("streamer.js", "text/javascript; charset=utf-8"),
            "/app-audio.js" => ("app-audio.js", "text/javascript; charset=utf-8"),
            "/crew.js" => ("crew.js", "text/javascript; charset=utf-8"),
            "/director.js" => ("director.js", "text/javascript; charset=utf-8"),
            "/projects.js" => ("projects.js", "text/javascript; charset=utf-8"),
            "/overlays.js" => ("overlays.js", "text/javascript; charset=utf-8"),
            "/graphic-style.js" => ("graphic-style.js", "text/javascript; charset=utf-8"),
            "/designer.js" => ("designer.js", "text/javascript; charset=utf-8"),
            "/sidebar.js" => ("sidebar.js", "text/javascript; charset=utf-8"),
            "/header.js" => ("header.js", "text/javascript; charset=utf-8"),
            "/graphics.js" => ("graphics.js", "text/javascript; charset=utf-8"),
            "/commands.js" => ("commands.js", "text/javascript; charset=utf-8"),
            "/timeline.js" => ("timeline.js", "text/javascript; charset=utf-8"),
            "/control-room.css" => ("control-room.css", "text/css; charset=utf-8"),
            "/safety.css" => ("safety.css", "text/css; charset=utf-8"),
            "/placement.css" => ("placement.css", "text/css; charset=utf-8"),
            "/scanning.css" => ("scanning.css", "text/css; charset=utf-8"),
            "/set-editor.css" => ("set-editor.css", "text/css; charset=utf-8"),
            "/lighting.css" => ("lighting.css", "text/css; charset=utf-8"),
            "/animation-workspace.css" => ("animation-workspace.css", "text/css; charset=utf-8"),
            "/rig-setup.css" => ("rig-setup.css", "text/css; charset=utf-8"),
            "/movie.css" => ("movie.css", "text/css; charset=utf-8"),
            "/tool-jobs.css" => ("tool-jobs.css", "text/css; charset=utf-8"),
            "/captions.css" => ("captions.css", "text/css; charset=utf-8"),
            "/layer-motion.css" => ("layer-motion.css", "text/css; charset=utf-8"),
            "/motion-sequence.css" => ("motion-sequence.css", "text/css; charset=utf-8"),
            "/shot-desk.css" => ("shot-desk.css", "text/css; charset=utf-8"),
            "/editable-set.css" => ("editable-set.css", "text/css; charset=utf-8"),
            "/studio-mcp.css" => ("studio-mcp.css", "text/css; charset=utf-8"),
            "/isolated.css" => ("isolated.css", "text/css; charset=utf-8"),
            "/feature-list.css" => ("feature-list.css", "text/css; charset=utf-8"),
            "/board.css" => ("board.css", "text/css; charset=utf-8"),
            "/insert.css" => ("insert.css", "text/css; charset=utf-8"),
            "/outline.css" => ("outline.css", "text/css; charset=utf-8"),
            "/assistant.css" => ("assistant.css", "text/css; charset=utf-8"),
            "/assistant-notes.css" => ("assistant-notes.css", "text/css; charset=utf-8"),
            "/channels.css" => ("channels.css", "text/css; charset=utf-8"),
            "/streamer.css" => ("streamer.css", "text/css; charset=utf-8"),
            "/app-audio.css" => ("app-audio.css", "text/css; charset=utf-8"),
            "/crew.css" => ("crew.css", "text/css; charset=utf-8"),
            "/director.css" => ("director.css", "text/css; charset=utf-8"),
            "/projects.css" => ("projects.css", "text/css; charset=utf-8"),
            "/designer.css" => ("designer.css", "text/css; charset=utf-8"),
            "/sidebar.css" => ("sidebar.css", "text/css; charset=utf-8"),
            "/tokens.css" => ("tokens.css", "text/css; charset=utf-8"),
            "/workflow.css" => ("workflow.css", "text/css; charset=utf-8"),
            "/studio.js" => ("studio.js", "text/javascript; charset=utf-8"),
            "/logo-mark.svg" => ("logo-mark.svg", "image/svg+xml"),
            "/studio.css" => ("studio.css", "text/css; charset=utf-8"),
            "/Inter.woff2" => ("Inter.woff2", "font/woff2"),
            "/GeistMono.woff2" => ("GeistMono.woff2", "font/woff2"),
            _ => {
                return response(s, "404 Not Found", "text/plain", b"Not found")
                    .map_err(|e| e.to_string())
            }
        };
        // The portable gateway serves the same embedded UI as the native window.
        let data: &[u8] = match file {
            "prototype.html" => include_bytes!("../../../studio-ui/prototype.html"),
            "control-room.js" => include_bytes!("../../../studio-ui/control-room.js"),
            "panels.js" => include_bytes!("../../../studio-ui/panels.js"),
            "open-at.js" => include_bytes!("../../../studio-ui/open-at.js"),
            "model-picker.js" => include_bytes!("../../../studio-ui/model-picker.js"),
            "settings-page.js" => include_bytes!("../../../studio-ui/settings-page.js"),
            "column.js" => include_bytes!("../../../studio-ui/column.js"),
            "levels.js" => include_bytes!("../../../studio-ui/levels.js"),
            "model-desk.js" => include_bytes!("../../../studio-ui/model-desk.js"),
            "tabs.js" => include_bytes!("../../../studio-ui/tabs.js"),
            "live-board.js" => include_bytes!("../../../studio-ui/live-board.js"),
            "model-picker.css" => include_bytes!("../../../studio-ui/model-picker.css"),
            "settings-page.css" => include_bytes!("../../../studio-ui/settings-page.css"),
            "live-board.css" => include_bytes!("../../../studio-ui/live-board.css"),
            "devices.js" => include_bytes!("../../../studio-ui/devices.js"),
            "color.js" => include_bytes!("../../../studio-ui/color.js"),
            "live.js" => include_bytes!("../../../studio-ui/live.js"),
            "plugins.js" => include_bytes!("../../../studio-ui/plugins.js"),
            "workspace.js" => include_bytes!("../../../studio-ui/workspace.js"),
            "safety.js" => include_bytes!("../../../studio-ui/safety.js"),
            "placement.js" => include_bytes!("../../../studio-ui/placement.js"),
            "placement-keys.js" => include_bytes!("../../../studio-ui/placement-keys.js"),
            "scanning.js" => include_bytes!("../../../studio-ui/scanning.js"),
            "scan-volume.js" => include_bytes!("../../../studio-ui/scan-volume.js"),
            "stage3d.js" => include_bytes!("../../../studio-ui/stage3d.js"),
            "set-editor.js" => include_bytes!("../../../studio-ui/set-editor.js"),
            "set-builder.js" => include_bytes!("../../../studio-ui/set-builder.js"),
            "three.min.js" => include_bytes!("../../../studio-ui/three.min.js"),
            "quick-take.js" => include_bytes!("../../../studio-ui/quick-take.js"),
            "lighting.js" => include_bytes!("../../../studio-ui/lighting.js"),
            "animation-workspace.js" => include_bytes!("../../../studio-ui/animation-workspace.js"),
            "rig-setup.js" => include_bytes!("../../../studio-ui/rig-setup.js"),
            "movie-model.js" => include_bytes!("../../../studio-ui/movie-model.js"),
            "movie.js" => include_bytes!("../../../studio-ui/movie.js"),
            "tool-jobs.js" => include_bytes!("../../../studio-ui/tool-jobs.js"),
            "captions.js" => include_bytes!("../../../studio-ui/captions.js"),
            "caption-words.js" => include_bytes!("../../../studio-ui/caption-words.js"),
            "cuts.js" => include_bytes!("../../../studio-ui/cuts.js"),
            "word-cut.js" => include_bytes!("../../../studio-ui/word-cut.js"),
            "tighten.js" => include_bytes!("../../../studio-ui/tighten.js"),
            "layer-motion.js" => include_bytes!("../../../studio-ui/layer-motion.js"),
            "choreography.js" => include_bytes!("../../../studio-ui/choreography.js"),
            "motion-sequence.js" => include_bytes!("../../../studio-ui/motion-sequence.js"),
            "editable-session.js" => include_bytes!("../../../studio-ui/editable-session.js"),
            "editable-view.js" => include_bytes!("../../../studio-ui/editable-view.js"),
            "editable-surface.js" => include_bytes!("../../../studio-ui/editable-surface.js"),
            "editable-set.js" => include_bytes!("../../../studio-ui/editable-set.js"),
            "shot-desk.js" => include_bytes!("../../../studio-ui/shot-desk.js"),
            "studio-mcp.js" => include_bytes!("../../../studio-ui/studio-mcp.js"),
            "isolated.js" => include_bytes!("../../../studio-ui/isolated.js"),
            "feature-list.js" => include_bytes!("../../../studio-ui/feature-list.js"),
            "board.js" => include_bytes!("../../../studio-ui/board.js"),
            "insert.js" => include_bytes!("../../../studio-ui/insert.js"),
            "outline.js" => include_bytes!("../../../studio-ui/outline.js"),
            "chat-overlay.js" => include_bytes!("../../../studio-ui/chat-overlay.js"),
            "studio-actions.js" => include_bytes!("../../../studio-ui/studio-actions.js"),
            "copilot.js" => include_bytes!("../../../studio-ui/copilot.js"),
            "assistant.js" => include_bytes!("../../../studio-ui/assistant.js"),
            "assistant-notes.js" => include_bytes!("../../../studio-ui/assistant-notes.js"),
            "channels.js" => include_bytes!("../../../studio-ui/channels.js"),
            "stream-setup.js" => include_bytes!("../../../studio-ui/stream-setup.js"),
            "streamer.js" => include_bytes!("../../../studio-ui/streamer.js"),
            "app-audio.js" => include_bytes!("../../../studio-ui/app-audio.js"),
            "crew.js" => include_bytes!("../../../studio-ui/crew.js"),
            "director.js" => include_bytes!("../../../studio-ui/director.js"),
            "projects.js" => include_bytes!("../../../studio-ui/projects.js"),
            "overlays.js" => include_bytes!("../../../studio-ui/overlays.js"),
            "graphic-style.js" => include_bytes!("../../../studio-ui/graphic-style.js"),
            "designer.js" => include_bytes!("../../../studio-ui/designer.js"),
            "sidebar.js" => include_bytes!("../../../studio-ui/sidebar.js"),
            "header.js" => include_bytes!("../../../studio-ui/header.js"),
            "graphics.js" => include_bytes!("../../../studio-ui/graphics.js"),
            "commands.js" => include_bytes!("../../../studio-ui/commands.js"),
            "timeline.js" => include_bytes!("../../../studio-ui/timeline.js"),
            "control-room.css" => include_bytes!("../../../studio-ui/control-room.css"),
            "safety.css" => include_bytes!("../../../studio-ui/safety.css"),
            "placement.css" => include_bytes!("../../../studio-ui/placement.css"),
            "scanning.css" => include_bytes!("../../../studio-ui/scanning.css"),
            "set-editor.css" => include_bytes!("../../../studio-ui/set-editor.css"),
            "lighting.css" => include_bytes!("../../../studio-ui/lighting.css"),
            "animation-workspace.css" => include_bytes!("../../../studio-ui/animation-workspace.css"),
            "rig-setup.css" => include_bytes!("../../../studio-ui/rig-setup.css"),
            "movie.css" => include_bytes!("../../../studio-ui/movie.css"),
            "tool-jobs.css" => include_bytes!("../../../studio-ui/tool-jobs.css"),
            "captions.css" => include_bytes!("../../../studio-ui/captions.css"),
            "layer-motion.css" => include_bytes!("../../../studio-ui/layer-motion.css"),
            "motion-sequence.css" => include_bytes!("../../../studio-ui/motion-sequence.css"),
            "shot-desk.css" => include_bytes!("../../../studio-ui/shot-desk.css"),
            "editable-set.css" => include_bytes!("../../../studio-ui/editable-set.css"),
            "studio-mcp.css" => include_bytes!("../../../studio-ui/studio-mcp.css"),
            "isolated.css" => include_bytes!("../../../studio-ui/isolated.css"),
            "feature-list.css" => include_bytes!("../../../studio-ui/feature-list.css"),
            "board.css" => include_bytes!("../../../studio-ui/board.css"),
            "insert.css" => include_bytes!("../../../studio-ui/insert.css"),
            "outline.css" => include_bytes!("../../../studio-ui/outline.css"),
            "assistant.css" => include_bytes!("../../../studio-ui/assistant.css"),
            "assistant-notes.css" => include_bytes!("../../../studio-ui/assistant-notes.css"),
            "channels.css" => include_bytes!("../../../studio-ui/channels.css"),
            "streamer.css" => include_bytes!("../../../studio-ui/streamer.css"),
            "app-audio.css" => include_bytes!("../../../studio-ui/app-audio.css"),
            "crew.css" => include_bytes!("../../../studio-ui/crew.css"),
            "director.css" => include_bytes!("../../../studio-ui/director.css"),
            "projects.css" => include_bytes!("../../../studio-ui/projects.css"),
            "designer.css" => include_bytes!("../../../studio-ui/designer.css"),
            "sidebar.css" => include_bytes!("../../../studio-ui/sidebar.css"),
            "tokens.css" => include_bytes!("../../../studio-ui/tokens.css"),
            "workflow.css" => include_bytes!("../../../studio-ui/workflow.css"),
            "studio.js" => include_bytes!("../../../studio-ui/studio.js"),
            "studio.css" => include_bytes!("../../../studio-ui/studio.css"),
            "logo-mark.svg" => include_bytes!("../../../studio-ui/logo-mark.svg"),
            "Inter.woff2" => include_bytes!("../../../studio-ui/Inter.woff2"),
            "GeistMono.woff2" => include_bytes!("../../../studio-ui/GeistMono.woff2"),
            _ => unreachable!("route whitelist"),
        };
        response(s, "200 OK", mime, data).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn security_statuses_and_csp_are_enforced_over_real_sockets() {
        let root = tempfile::tempdir().unwrap();
        let studio = crate::StudioState::mock().unwrap();
        let state = Phase6::new(studio.clone(), root.path().into());
        for (extra, length, status) in [
            ("", 2, "401 Unauthorized"),
            ("X-Studio-Token: wrong\r\n", 2, "401 Unauthorized"),
            (
                "X-Studio-Token: fixture\r\nOrigin: https://evil.test\r\n",
                2,
                "403 Forbidden",
            ),
            (
                "X-Studio-Token: fixture\r\n",
                65537,
                "413 Payload Too Large",
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let state = state.clone();
            let server = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                connection(&mut s, &state, "fixture", &AtomicBool::new(false)).unwrap();
            });
            let mut client = TcpStream::connect(addr).unwrap();
            write!(client,"POST /api HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{extra}Content-Length: {length}\r\n\r\n",addr.port()).unwrap();
            let mut output = String::new();
            client.read_to_string(&mut output).unwrap();
            server.join().unwrap();
            assert!(
                output.starts_with(&format!("HTTP/1.1 {status}")),
                "{output}"
            );
            assert!(output.contains("Content-Security-Policy: default-src 'none'"));
        }
        studio.shutdown().unwrap();
    }
    #[test]
    fn a_chat_problem_reaches_the_page_with_its_code() {
        let root = tempfile::tempdir().unwrap();
        let studio = crate::StudioState::mock().unwrap();
        let state = Phase6::new(studio.clone(), root.path().into());
        let last = |body: serde_json::Value| -> serde_json::Value {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let state = state.clone();
            let server = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                connection(&mut s, &state, "fixture", &AtomicBool::new(false)).unwrap();
            });
            let mut client = TcpStream::connect(addr).unwrap();
            let body = body.to_string();
            write!(client,"POST /api/chat/stream HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Studio-Token: fixture\r\nContent-Length: {}\r\n\r\n{body}",addr.port(),body.len()).unwrap();
            let mut output = String::new();
            client.read_to_string(&mut output).unwrap();
            server.join().unwrap();
            let line = output.lines().rfind(|l| l.starts_with("data: ")).unwrap();
            serde_json::from_str(&line[6..]).unwrap()
        };
        let ask = |rows: usize| {
            json!({"op":"chat","args":{"prompt":"please help","acknowledged":true,
                "context":{"protocol":"studio-actions/v1","previous_exchanges":vec![0; rows]}}})
        };
        assert_eq!(
            last(ask(0)),
            json!({"type":"error","code":"signed_out","error":"Sign in to ChatGPT first"})
        );
        assert_eq!(last(ask(13))["code"], "too_long");
        let empty = last(json!({"op":"chat","args":{"prompt":" "}}));
        assert_eq!(empty["error"], "Enter a prompt under 16000 characters");
        studio.shutdown().unwrap();
    }
    #[test]
    fn portable_gateway_serves_embedded_ui_without_source_directory() {
        let root = tempfile::tempdir().unwrap();
        let studio = crate::StudioState::mock().unwrap();
        let state = Phase6::new(studio.clone(), root.path().into());
        assert!(!root.path().join("studio-ui").exists());
        let assets: &[(&str, &[u8])] = &[
            ("/", include_bytes!("../../../studio-ui/prototype.html")),
            (
                "/control-room.js",
                include_bytes!("../../../studio-ui/control-room.js"),
            ),
            (
                "/panels.js",
                include_bytes!("../../../studio-ui/panels.js"),
            ),
            (
                "/open-at.js",
                include_bytes!("../../../studio-ui/open-at.js"),
            ),
            (
                "/model-picker.js",
                include_bytes!("../../../studio-ui/model-picker.js"),
            ),
            (
                "/settings-page.js",
                include_bytes!("../../../studio-ui/settings-page.js"),
            ),
            (
                "/column.js",
                include_bytes!("../../../studio-ui/column.js"),
            ),
            (
                "/levels.js",
                include_bytes!("../../../studio-ui/levels.js"),
            ),
            (
                "/model-desk.js",
                include_bytes!("../../../studio-ui/model-desk.js"),
            ),
            (
                "/tabs.js",
                include_bytes!("../../../studio-ui/tabs.js"),
            ),
            (
                "/live-board.js",
                include_bytes!("../../../studio-ui/live-board.js"),
            ),
            (
                "/model-picker.css",
                include_bytes!("../../../studio-ui/model-picker.css"),
            ),
            (
                "/settings-page.css",
                include_bytes!("../../../studio-ui/settings-page.css"),
            ),
            (
                "/live-board.css",
                include_bytes!("../../../studio-ui/live-board.css"),
            ),
            (
                "/devices.js",
                include_bytes!("../../../studio-ui/devices.js"),
            ),
            (
                "/color.js",
                include_bytes!("../../../studio-ui/color.js"),
            ),
            (
                "/live.js",
                include_bytes!("../../../studio-ui/live.js"),
            ),
            (
                "/plugins.js",
                include_bytes!("../../../studio-ui/plugins.js"),
            ),
            (
                "/workspace.js",
                include_bytes!("../../../studio-ui/workspace.js"),
            ),
            (
                "/safety.js",
                include_bytes!("../../../studio-ui/safety.js"),
            ),
            (
                "/placement.js",
                include_bytes!("../../../studio-ui/placement.js"),
            ),
            (
                "/placement-keys.js",
                include_bytes!("../../../studio-ui/placement-keys.js"),
            ),
            (
                "/scanning.js",
                include_bytes!("../../../studio-ui/scanning.js"),
            ),
            (
                "/scan-volume.js",
                include_bytes!("../../../studio-ui/scan-volume.js"),
            ),
            (
                "/stage3d.js",
                include_bytes!("../../../studio-ui/stage3d.js"),
            ),
            (
                "/set-editor.js",
                include_bytes!("../../../studio-ui/set-editor.js"),
            ),
            (
                "/set-builder.js",
                include_bytes!("../../../studio-ui/set-builder.js"),
            ),
            (
                "/three.min.js",
                include_bytes!("../../../studio-ui/three.min.js"),
            ),
            (
                "/quick-take.js",
                include_bytes!("../../../studio-ui/quick-take.js"),
            ),
            (
                "/lighting.js",
                include_bytes!("../../../studio-ui/lighting.js"),
            ),
            (
                "/animation-workspace.js",
                include_bytes!("../../../studio-ui/animation-workspace.js"),
            ),
            (
                "/rig-setup.js",
                include_bytes!("../../../studio-ui/rig-setup.js"),
            ),
            (
                "/movie-model.js",
                include_bytes!("../../../studio-ui/movie-model.js"),
            ),
            (
                "/movie.js",
                include_bytes!("../../../studio-ui/movie.js"),
            ),
            (
                "/tool-jobs.js",
                include_bytes!("../../../studio-ui/tool-jobs.js"),
            ),
            (
                "/captions.js",
                include_bytes!("../../../studio-ui/captions.js"),
            ),
            (
                "/caption-words.js",
                include_bytes!("../../../studio-ui/caption-words.js"),
            ),
            (
                "/cuts.js",
                include_bytes!("../../../studio-ui/cuts.js"),
            ),
            (
                "/word-cut.js",
                include_bytes!("../../../studio-ui/word-cut.js"),
            ),
            (
                "/tighten.js",
                include_bytes!("../../../studio-ui/tighten.js"),
            ),
            (
                "/layer-motion.js",
                include_bytes!("../../../studio-ui/layer-motion.js"),
            ),
            (
                "/choreography.js",
                include_bytes!("../../../studio-ui/choreography.js"),
            ),
            (
                "/motion-sequence.js",
                include_bytes!("../../../studio-ui/motion-sequence.js"),
            ),
            (
                "/editable-session.js",
                include_bytes!("../../../studio-ui/editable-session.js"),
            ),
            (
                "/editable-view.js",
                include_bytes!("../../../studio-ui/editable-view.js"),
            ),
            (
                "/editable-surface.js",
                include_bytes!("../../../studio-ui/editable-surface.js"),
            ),
            (
                "/editable-set.js",
                include_bytes!("../../../studio-ui/editable-set.js"),
            ),
            (
                "/shot-desk.js",
                include_bytes!("../../../studio-ui/shot-desk.js"),
            ),
            (
                "/studio-mcp.js",
                include_bytes!("../../../studio-ui/studio-mcp.js"),
            ),
            (
                "/isolated.js",
                include_bytes!("../../../studio-ui/isolated.js"),
            ),
            (
                "/feature-list.js",
                include_bytes!("../../../studio-ui/feature-list.js"),
            ),
            (
                "/board.js",
                include_bytes!("../../../studio-ui/board.js"),
            ),
            (
                "/insert.js",
                include_bytes!("../../../studio-ui/insert.js"),
            ),
            (
                "/outline.js",
                include_bytes!("../../../studio-ui/outline.js"),
            ),
            (
                "/chat-overlay.js",
                include_bytes!("../../../studio-ui/chat-overlay.js"),
            ),
            (
                "/studio-actions.js",
                include_bytes!("../../../studio-ui/studio-actions.js"),
            ),
            (
                "/copilot.js",
                include_bytes!("../../../studio-ui/copilot.js"),
            ),
            (
                "/assistant.js",
                include_bytes!("../../../studio-ui/assistant.js"),
            ),
            (
                "/assistant-notes.js",
                include_bytes!("../../../studio-ui/assistant-notes.js"),
            ),
            (
                "/channels.js",
                include_bytes!("../../../studio-ui/channels.js"),
            ),
            (
                "/stream-setup.js",
                include_bytes!("../../../studio-ui/stream-setup.js"),
            ),
            (
                "/streamer.js",
                include_bytes!("../../../studio-ui/streamer.js"),
            ),
            (
                "/app-audio.js",
                include_bytes!("../../../studio-ui/app-audio.js"),
            ),
            (
                "/crew.js",
                include_bytes!("../../../studio-ui/crew.js"),
            ),
            (
                "/director.js",
                include_bytes!("../../../studio-ui/director.js"),
            ),
            (
                "/projects.js",
                include_bytes!("../../../studio-ui/projects.js"),
            ),
            (
                "/overlays.js",
                include_bytes!("../../../studio-ui/overlays.js"),
            ),
            (
                "/graphic-style.js",
                include_bytes!("../../../studio-ui/graphic-style.js"),
            ),
            (
                "/designer.js",
                include_bytes!("../../../studio-ui/designer.js"),
            ),
            (
                "/sidebar.js",
                include_bytes!("../../../studio-ui/sidebar.js"),
            ),
            (
                "/header.js",
                include_bytes!("../../../studio-ui/header.js"),
            ),
            (
                "/graphics.js",
                include_bytes!("../../../studio-ui/graphics.js"),
            ),
            (
                "/commands.js",
                include_bytes!("../../../studio-ui/commands.js"),
            ),
            (
                "/timeline.js",
                include_bytes!("../../../studio-ui/timeline.js"),
            ),
            (
                "/control-room.css",
                include_bytes!("../../../studio-ui/control-room.css"),
            ),
            (
                "/safety.css",
                include_bytes!("../../../studio-ui/safety.css"),
            ),
            (
                "/placement.css",
                include_bytes!("../../../studio-ui/placement.css"),
            ),
            (
                "/scanning.css",
                include_bytes!("../../../studio-ui/scanning.css"),
            ),
            (
                "/set-editor.css",
                include_bytes!("../../../studio-ui/set-editor.css"),
            ),
            (
                "/lighting.css",
                include_bytes!("../../../studio-ui/lighting.css"),
            ),
            (
                "/animation-workspace.css",
                include_bytes!("../../../studio-ui/animation-workspace.css"),
            ),
            (
                "/rig-setup.css",
                include_bytes!("../../../studio-ui/rig-setup.css"),
            ),
            (
                "/movie.css",
                include_bytes!("../../../studio-ui/movie.css"),
            ),
            (
                "/tool-jobs.css",
                include_bytes!("../../../studio-ui/tool-jobs.css"),
            ),
            (
                "/captions.css",
                include_bytes!("../../../studio-ui/captions.css"),
            ),
            (
                "/layer-motion.css",
                include_bytes!("../../../studio-ui/layer-motion.css"),
            ),
            (
                "/motion-sequence.css",
                include_bytes!("../../../studio-ui/motion-sequence.css"),
            ),
            (
                "/shot-desk.css",
                include_bytes!("../../../studio-ui/shot-desk.css"),
            ),
            (
                "/editable-set.css",
                include_bytes!("../../../studio-ui/editable-set.css"),
            ),
            (
                "/studio-mcp.css",
                include_bytes!("../../../studio-ui/studio-mcp.css"),
            ),
            (
                "/isolated.css",
                include_bytes!("../../../studio-ui/isolated.css"),
            ),
            (
                "/feature-list.css",
                include_bytes!("../../../studio-ui/feature-list.css"),
            ),
            (
                "/board.css",
                include_bytes!("../../../studio-ui/board.css"),
            ),
            (
                "/insert.css",
                include_bytes!("../../../studio-ui/insert.css"),
            ),
            (
                "/outline.css",
                include_bytes!("../../../studio-ui/outline.css"),
            ),
            (
                "/assistant.css",
                include_bytes!("../../../studio-ui/assistant.css"),
            ),
            (
                "/assistant-notes.css",
                include_bytes!("../../../studio-ui/assistant-notes.css"),
            ),
            (
                "/channels.css",
                include_bytes!("../../../studio-ui/channels.css"),
            ),
            (
                "/streamer.css",
                include_bytes!("../../../studio-ui/streamer.css"),
            ),
            (
                "/app-audio.css",
                include_bytes!("../../../studio-ui/app-audio.css"),
            ),
            (
                "/crew.css",
                include_bytes!("../../../studio-ui/crew.css"),
            ),
            (
                "/director.css",
                include_bytes!("../../../studio-ui/director.css"),
            ),
            (
                "/projects.css",
                include_bytes!("../../../studio-ui/projects.css"),
            ),
            (
                "/designer.css",
                include_bytes!("../../../studio-ui/designer.css"),
            ),
            (
                "/sidebar.css",
                include_bytes!("../../../studio-ui/sidebar.css"),
            ),
            (
                "/tokens.css",
                include_bytes!("../../../studio-ui/tokens.css"),
            ),
            (
                "/workflow.css",
                include_bytes!("../../../studio-ui/workflow.css"),
            ),
            ("/studio.js", include_bytes!("../../../studio-ui/studio.js")),
            (
                "/studio.css",
                include_bytes!("../../../studio-ui/studio.css"),
            ),
            (
                "/logo-mark.svg",
                include_bytes!("../../../studio-ui/logo-mark.svg"),
            ),
            (
                "/Inter.woff2",
                include_bytes!("../../../studio-ui/Inter.woff2"),
            ),
            (
                "/GeistMono.woff2",
                include_bytes!("../../../studio-ui/GeistMono.woff2"),
            ),
        ];
        for (path, expected) in assets {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let state = state.clone();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                connection(&mut stream, &state, "fixture", &AtomicBool::new(false)).unwrap();
            });
            let mut client = TcpStream::connect(address).unwrap();
            write!(
                client,
                "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
                address.port()
            )
            .unwrap();
            let mut response = Vec::new();
            client.read_to_end(&mut response).unwrap();
            assert!(response.starts_with(b"HTTP/1.1 200 OK"));
            let header_end = response
                .windows(4)
                .position(|bytes| bytes == b"\r\n\r\n")
                .unwrap()
                + 4;
            assert_eq!(&response[header_end..], *expected, "{path}");
            server.join().unwrap();
        }
        studio.shutdown().unwrap();
    }
    #[test]
    fn nonblocking_accept_handles_delayed_headers_and_split_body() {
        let root = tempfile::tempdir().unwrap();
        let studio = crate::StudioState::mock().unwrap();
        let state = Phase6::new(studio.clone(), root.path().into());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut stream = loop {
                if let Ok((s, _)) = listener.accept() {
                    break s;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            stream.set_nonblocking(true).unwrap();
            connection(&mut stream, &state, "fixture", &AtomicBool::new(false)).unwrap();
        });
        let mut client = TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let body = br#"{"op":"settings","args":{}}"#;
        write!(client,"POST /api HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Studio-Token: fixture\r\nContent-Length: {}\r\n\r\n",address.port(),body.len()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        client.write_all(&body[..8]).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        client.write_all(&body[8..]).unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        let value: Value =
            serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(value["ok"], true);
        server.join().unwrap();
        studio.shutdown().unwrap();
    }
}
