//! Connected Studio. An opt-in local access grant for exactly one stdio
//! worker. The editor owns every edit. Neither process starts a second OBS.
//! No socket, descriptor, timer, or background worker exists while disabled.
mod catalog;
mod protocol;
#[cfg(test)]
mod tests;
mod wire;

use crate::{Phase6, StudioResult};
use catalog::Access;
use serde_json::{json, Value};
use std::{
    net::{Shutdown, TcpStream},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};
use uuid::Uuid;
use wire::{LinkResult, MAX_REPLY, MAX_REQUEST};

pub use protocol::serve_stdio;

type Notify = Arc<dyn Fn(Value) -> bool + Sync + Send>;
const GONE: &str = "This connection ended. Start a new one in Connected apps.";
const STALE: &str = "This request has expired or was cancelled.";
const DENIED: &str =
    "This session is read only. The operator must start a new session to make edits.";
const LOCKED: &str = "Edits are paused while an output is active.";
const TIMEOUT: &str = "Studio timed out. Inspect the project before repeating this action.";

#[derive(Default, Clone)]
pub struct Connection(Arc<Mutex<Option<Arc<Session>>>>);

struct Pending {
    id: String,
    tool: String,
    args: Value,
    write: bool,
    review: bool,
    claimed: bool,
    deadline: Instant,
    reply: mpsc::SyncSender<Value>,
}
#[derive(Default)]
struct Peer {
    client: String,
    code: String,
    approved: bool,
    pending: Option<Pending>,
    stream: Option<TcpStream>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Inspect,
    Review,
    Edit,
}
impl Mode {
    fn parse(args: &Value) -> LinkResult<Self> {
        match args["mode"].as_str() {
            Some("inspect") => Ok(Self::Inspect),
            Some("review") => Ok(Self::Review),
            Some("edit") => Ok(Self::Edit),
            _ => Err("Choose a permission level."),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::Review => "review",
            Self::Edit => "edit",
        }
    }
    fn review(self, scope: Access) -> LinkResult<bool> {
        match (self, scope) {
            (_, Access::Read) => Ok(false),
            (_, Access::Local) => Err("Unknown operation."),
            (Self::Inspect, _) => Err(DENIED),
            (Self::Edit, Access::Write) => Ok(false),
            _ => Ok(true),
        }
    }
}
struct Session {
    id: String,
    mode: Mode,
    labels: bool,
    until: Instant,
    stopped: AtomicBool,
    peer: Mutex<Peer>,
    notify: Notify,
}
fn invalid(message: impl Into<String>) -> Value {
    json!({"error":message.into()})
}
fn success(data: Value) -> Value {
    json!({"data":data})
}

impl Session {
    fn create(args: &Value, notify: Notify) -> LinkResult<Arc<Self>> {
        let minutes = args["minutes"]
            .as_u64()
            .filter(|v| matches!(*v, 5 | 15 | 30 | 60))
            .ok_or("Choose a session length.")?;
        let mode = Mode::parse(args)?;
        Ok(Arc::new(Self {
            id: Uuid::new_v4().to_string(),
            mode,
            notify,
            until: Instant::now() + Duration::from_secs(60 * minutes),
            labels: args["labels"] == true,
            stopped: AtomicBool::default(),
            peer: Mutex::new(Peer::default()),
        }))
    }
    fn active(&self) -> bool {
        !self.stopped.load(Ordering::Acquire) && Instant::now() < self.until
    }
    fn peer(&self) -> LinkResult<MutexGuard<'_, Peer>> {
        if !self.active() {
            return Err(GONE);
        }
        self.peer.lock().map_err(|_| GONE)
    }
    fn stop(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut p) = self.peer.lock() {
            if let Some(s) = p.stream.take() {
                let _ = s.shutdown(Shutdown::Both);
            }
            p.pending = None;
        }
        let _ = (self.notify)(json!({"kind":"closed","session":self.id}));
    }
    fn summary(&self, external: bool) -> LinkResult<Value> {
        let p = self.peer()?;
        let mode = if p.approved {
            "connected"
        } else if !p.code.is_empty() {
            "approval"
        } else {
            "waiting"
        };
        let mut out = json!({
         "status":mode,"mode":self.mode.name(),"labels":self.labels,
         "expiresIn":self.until.saturating_duration_since(Instant::now()).as_secs()
        });
        if mode == "approval" {
            out["pairingCode"] = json!(p.code);
            out["next"]=json!("Compare this code in Connected apps and approve there. Call studio_connect again to check.");
        }
        if !external {
            out["session"] = json!(self.id);
            out["client"] = json!(p.client);
            if let Some(q) = p.pending.as_ref() {
                out["request"] = json!(q.id);
            }
        }
        Ok(out)
    }
    fn approve(&self, args: &Value) -> LinkResult<Value> {
        {
            let mut p = self.peer()?;
            if p.approved || p.code.is_empty() || args["code"] != p.code {
                return Err(STALE);
            }
            p.approved = true;
            p.code.clear();
        }
        self.summary(false)
    }
    fn handle(&self, s: &mut TcpStream) -> LinkResult<()> {
        let hello = wire::read(s, 1024)?;
        let name = hello["client"].as_str().unwrap_or_default();
        if hello["protocol"] != "studio/1" || name.is_empty() || name.len() > 96 {
            return Err(GONE);
        }
        {
            let mut p = self.peer()?;
            p.client = name
                .chars()
                .filter(|v| v.is_ascii_alphanumeric() || " ._-/".contains(*v))
                .take(40)
                .collect();
            if p.client.trim().is_empty() {
                p.client = "Local client".to_owned();
            }
            p.code = Uuid::new_v4().simple().to_string()[..6].to_ascii_uppercase();
            p.stream = Some(s.try_clone().map_err(|_| GONE)?);
        }
        if !(self.notify)(json!({"kind":"pair","session":self.id})) {
            return Err(GONE);
        }
        wire::send(s, &success(self.summary(true)?), MAX_REPLY)?;
        let wait = Instant::now() + Duration::from_secs(75);
        while self.active() {
            if Instant::now() >= wait && !self.peer()?.approved {
                return Err(GONE);
            }
            if !wire::readable(s, Duration::from_millis(200))? {
                continue;
            }
            let msg = wire::read(s, MAX_REQUEST)?;
            let tool = msg["name"].as_str().unwrap_or("");
            let args = &msg["arguments"];
            let result = match catalog::validate(tool, args) {
                Err(e) => invalid(e),
                Ok(_) if tool == "studio_disconnect" => {
                    wire::send(s, &success(json!({"status":"closed"})), MAX_REPLY)?;
                    return Ok(());
                }
                Ok(_) if tool == "studio_connect" => success(self.summary(true)?),
                Ok(_) if !self.peer()?.approved => {
                    invalid("Waiting for operator approval. Check studio_connect.")
                }
                Ok(access) => match self.mode.review(access) {
                    Err(e) => invalid(e),
                    Ok(review) => self.ask_editor(s, tool, args, access != Access::Read, review)?,
                },
            };
            if !self.active() {
                return Err(GONE);
            }
            wire::send(s, &result, MAX_REPLY)?;
        }
        Ok(())
    }
    fn ask_editor(
        &self,
        s: &TcpStream,
        tool: &str,
        args: &Value,
        write: bool,
        review: bool,
    ) -> LinkResult<Value> {
        let id = Uuid::new_v4().to_string();
        let (tx, rx) = mpsc::sync_channel(1);
        let deadline = Instant::now() + Duration::from_secs(if write { 50 } else { 15 });
        {
            let mut p = self.peer()?;
            if !p.approved || p.pending.is_some() {
                return Err(STALE);
            }
            p.pending = Some(Pending {
                id: id.clone(),
                tool: tool.to_string(),
                args: args.clone(),
                write,
                review,
                claimed: false,
                deadline,
                reply: tx,
            });
        }
        if !(self.notify)(json!({"kind":"request","session":self.id,"request":id})) {
            return Err(GONE);
        }
        loop {
            match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(data) => return Ok(data),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(GONE),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !self.active() || wire::readable(s, Duration::from_millis(2))? {
                        return Err(GONE);
                    }
                    if Instant::now() >= deadline {
                        self.peer()?.pending = None;
                        let _ = (self.notify)(
                            json!({"kind":"cancelled","session":self.id,"request":id}),
                        );
                        return Ok(invalid(TIMEOUT));
                    }
                }
            }
        }
    }
    fn request(&self, action: &str, args: &Value, phase: Option<&Phase6>) -> LinkResult<Value> {
        // Payloads originate in the native owner, never in the WebView event.
        // Recheck the native owner before giving a one-time edit permit.
        let write = {
            let p = self.peer()?;
            if !p.approved {
                return Err(STALE);
            }
            let req = p
                .pending
                .as_ref()
                .filter(|r| args["request"] == r.id && r.deadline > Instant::now())
                .ok_or(STALE)?;
            req.write
        };
        if action == "claim" && write {
            if let Some(phase) = phase {
                if output_active(phase)? {
                    return Err(LOCKED);
                }
            }
        }
        let mut p = self.peer()?;
        let q = p
            .pending
            .as_mut()
            .filter(|r| args["request"] == r.id && r.deadline > Instant::now())
            .ok_or(STALE)?;
        match action {
            "read" if !q.claimed => Ok(json!({
               "name":q.tool,"args":q.args,"review":q.review,"write":q.write,"request":q.id,
               "remaining":q.deadline.saturating_duration_since(Instant::now()).as_millis()
            })),
            "claim" if !q.claimed => {
                if q.review && args["approved"] != true {
                    return Err("Review this change in Studio first.");
                }
                q.claimed = true;
                Ok(json!(true))
            }
            "reject" | "complete" => {
                if action == "complete" && !q.claimed {
                    return Err(STALE);
                }
                let data = if action == "reject" {
                    let reason=match args["reason"].as_str(){
             Some("stale")=>"A newer edit exists. Inspect the project again.",
             Some("busy")=>"Finish the current edit before retrying.",
             Some("output")=>LOCKED,
             Some("invalid")=>"The requested layer, clip, scene or shot is unavailable or locked. Inspect first.",
             Some("unavailable")=>"This tool is unavailable in the open project.",
             Some("partial")=>"Studio could only apply part of the change. Inspect and check project versions.",
             Some("failed")=>"Studio could not confirm that change. Inspect the project before retrying.",
             Some("timeout")=>TIMEOUT,
             _=>"The operator declined this request."
           };
                    invalid(reason)
                } else {
                    let value = &args["data"];
                    if value.is_object() && value.to_string().len() < MAX_REPLY - 1024 {
                        success(value.clone())
                    } else {
                        invalid("Narrow this request or use a smaller page size.")
                    }
                };
                let sender = q.reply.clone();
                p.pending = None;
                sender.try_send(data).map_err(|_| STALE)?;
                Ok(json!(true))
            }
            _ => Err(STALE),
        }
    }
}

fn output_active(phase: &Phase6) -> LinkResult<bool> {
    let _output = phase.output_lock.lock().map_err(|_| LOCKED)?;
    let dest = phase
        .request("destinations", json!({}))
        .map_err(|_| LOCKED)?;
    if !dest["active"].as_array().is_some_and(Vec::is_empty) {
        return Ok(true);
    }
    phase
        .studio
        .execute(|inner| {
            let controller = &inner.server.controller;
            let status = controller.feature_status();
            Ok(controller.recording_status().is_some_and(|r| r.active || r.finalize_pending)
                || ["stream", "virtual_cam", "replay_buffer"]
                    .iter()
                    .any(|&k| status[k]["active"] != false))
        })
        .map_err(|_| LOCKED)
}

impl Connection {
    fn start(&self, dir: &Path, args: &Value, notify: Notify) -> LinkResult<Value> {
        let mut guard = self.0.lock().map_err(|_| GONE)?;
        if guard.as_ref().is_some_and(|s| s.active()) {
            return Err("Disconnect the current session first.");
        }
        let session = Session::create(args, notify)?;
        let endpoint = wire::Endpoint::create(dir)?;
        let worker = session.clone();
        thread::Builder::new()
            .name("studio-mcp-local".into())
            .spawn(move || {
                while worker.active() {
                    if let Some(mut s) = endpoint.accept() {
                        if worker.active() {
                            let _ = worker.handle(&mut s);
                        }
                        break;
                    }
                    thread::park_timeout(Duration::from_millis(85));
                }
                drop(endpoint);
                worker.stop();
            })
            .map_err(|_| "Could not open the local connection.")?;
        let result = session.summary(false);
        *guard = Some(session);
        result
    }
    fn active(&self) -> Option<Arc<Session>> {
        self.0.lock().ok()?.as_ref().filter(|s| s.active()).cloned()
    }
    fn command(
        &self,
        action: &str,
        args: &Value,
        phase: &Phase6,
        notify: Notify,
    ) -> LinkResult<Value> {
        match action {
            "info" => {
                let path = std::env::current_exe().map_err(|_| GONE)?;
                let exe = path.to_str().ok_or("Choose a local installation path.")?;
                let session = self
                    .active()
                    .and_then(|v| v.summary(false).ok())
                    .unwrap_or(Value::Null);
                return Ok(
                    json!({"command":exe.strip_prefix(r"\\?\").unwrap_or(exe),"args":["--studio-mcp"],"session":session}),
                );
            }
            "start" => return self.start(&crate::artifact_dir(&phase.root), args, notify),
            "stop" => {
                if let Some(s) = self.active().filter(|s| args["session"] == s.id) {
                    s.stop();
                }
                return Ok(json!(true));
            }
            _ => (),
        }
        let s = self
            .active()
            .filter(|s| args["session"] == s.id)
            .ok_or(GONE)?;
        match action {
            "status" => s.summary(false),
            "approve" => s.approve(args),
            _ => s.request(action, args, Some(phase)),
        }
    }
}
#[tauri::command]
pub async fn studio_mcp(
    window: tauri::Window,
    state: tauri::State<'_, Phase6>,
    hub: tauri::State<'_, Connection>,
    action: String,
    args: Option<Value>,
) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Use Connected apps in the main Studio window.".into());
    }
    let app = window.app_handle().clone();
    let phase = state.inner().clone();
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let notify: Notify =
            Arc::new(move |message| app.emit_to("main", "studio-mcp", message).is_ok());
        hub.command(&action, &args.unwrap_or(Value::Null), &phase, notify)
            .map_err(String::from)
    })
    .await
    .map_err(|_| "The connection stopped.".to_string())?
}
