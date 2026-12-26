//! Account state is local. Only safe account claims cross IPC.
/// Folder name of the assistant's sign-in.
pub const ACCOUNT_FOLDER: &str = "codex";
use crate::process_job::ProcessJob;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
/// What the signed-in account said last. The model list depends on the Codex
/// that asked for it, so a different version asks again.
struct Account {
    path: PathBuf,
    details: Value,
    models: Vec<models::Model>,
    version: semver::Version,
    /// ChatGPT refused a model from this list, so the next message asks again.
    stale: bool,
    /// The used-up limit it told about.
    limit: Option<Problem>,
}
static ACCOUNT: std::sync::Mutex<Option<Account>> = std::sync::Mutex::new(None);
/// The Codex that was found last. None before the first search.
static RUNTIME: std::sync::Mutex<Option<Option<locate::Runtime>>> = std::sync::Mutex::new(None);
static LOGIN_FAILED: AtomicBool = AtomicBool::new(false);
mod home_folder;
mod locate;
#[cfg(test)]
mod model_tests;
mod models;
mod problem;
mod runtime;
mod thread;
mod vault;
mod words;
pub use problem::{Code, Problem};
static ACCOUNT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
fn changed_account() {
    ACCOUNT_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut cache) = ACCOUNT.lock() {
        *cache = None
    }
}
fn ensure_current(generation: Option<u64>) -> Result<(), String> {
    if generation.is_some_and(|n| n != ACCOUNT_EPOCH.load(Ordering::Acquire)) {
        return Err(SIGN_IN_CHANGED.into());
    }
    Ok(())
}
const SIGN_IN_CHANGED: &str = "The Studio sign-in changed. Please try again.";
fn test_service(value: &str) -> Result<String, String> {
    const ERROR: &str = "The test account service must use numeric loopback.";
    let text = value.strip_prefix("http://127.0.0.1:").ok_or(ERROR)?;
    let port = text
        .parse::<u16>()
        .ok()
        .filter(|p| *p > 0 && p.to_string() == text)
        .ok_or(ERROR)?;
    Ok(format!("http://127.0.0.1:{port}"))
}

pub mod own;
pub fn original_auth_path() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(".codex/auth.json"))
        .unwrap_or_default()
}
fn home() -> Result<PathBuf, String> {
    // Unit tests must opt in to a disposable account folder.
    let configured = std::env::var_os("LOGICCUT_AUTH_HOME");
    if cfg!(test) {
        return Err(vault::DENIED.into());
    }
    let overridden = configured.is_some();
    let target = configured
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("LogicCut Studio/Codex"))
        })
        .ok_or(vault::DENIED)?;
    // A user-selected Codex home can differ from the platform default.
    // Never migrate an arbitrary existing credential through an override.
    if overridden
        && target
            .join("auth.json")
            .try_exists()
            .map_err(|_| vault::DENIED)?
        && !target.join("studio-isolated").is_file()
    {
        return Err(vault::DENIED.into());
    }
    if let Some(shared) = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        vault::separate(&target, &shared)?;
    }
    vault::isolated(&target, original_auth_path().parent())?;
    Ok(target)
}
pub fn initialize_storage() -> Result<(), String> {
    isolated_home().map(drop)
}
pub fn isolated_home() -> Result<PathBuf, String> {
    let _guard = vault::lock()?;
    home()
}
pub fn auth_path() -> PathBuf {
    isolated_home()
        .map(|h| h.join(vault::SESSION))
        .unwrap_or_default()
}
pub fn connected() -> bool {
    subscription(&auth_path())["connected"] == true
}
pub fn subscription(path: &Path) -> Value {
    let Ok(_guard) = vault::lock() else {
        return vault::status(None, Err(vault::DENIED.into()), false);
    };
    let folder = path
        .parent()
        .filter(|p| p.is_absolute() && path.ends_with(vault::SESSION));
    let current = folder
        // Say what is wrong when the account folder itself is unusable.
        .ok_or_else(|| home().err().unwrap_or_else(|| vault::DENIED.into()))
        .and_then(vault::session);
    let mut result = vault::status(folder, current, vault::source().is_some());
    if result["connected"] != true && LOGIN_FAILED.load(Ordering::Acquire) {
        result["issue"]=json!("Studio could not complete secure sign-in. Retry with your system credential store unlocked, or use an existing Codex sign-in.");
    }
    // This only reports. Looking for Codex starts programs, so that waits for
    // the account check or a message.
    let codex = RUNTIME.lock().unwrap().clone();
    let account = ACCOUNT.lock().unwrap();
    let known = account
        .as_ref()
        .filter(|a| result["connected"] == true && a.path == path);
    if let Some(details) = known.map(|a| &a.details).filter(|d| d.is_object()) {
        result["plan"] = details["plan"].clone();
        result["availability"] = details["verified_by"].clone();
    }
    result["limit"] = known.and_then(|a| a.limit.as_ref()).map_or(Value::Null, Problem::limit);
    let list = models::describe(
        known.map(|a| a.models.as_slice()),
        codex.as_ref().map(Option::as_ref),
    );
    if let (Some(all), Value::Object(list)) = (result.as_object_mut(), list) {
        all.extend(list);
    }
    result
}
fn selected_session() -> Result<Value, String> {
    let _guard = vault::lock()?;
    vault::session(&home()?)?
        .filter(vault::live)
        .ok_or_else(|| vault::RECONNECT.into())
}
pub fn adopt_existing() -> Result<Value, String> {
    adopt_selected(false)
}
pub fn adopt_previous() -> Result<Value, String> {
    adopt_selected(true)
}
fn adopt_selected(previous: bool) -> Result<Value, String> {
    let login = LOGIN.lock().map_err(|_| vault::DENIED)?;
    if login.is_some() {
        return Err("Finish or cancel sign-in first.".into());
    }
    {
        let _guard = vault::lock()?;
        let source = if previous {
            None
        } else {
            Some(vault::source().ok_or(vault::RECONNECT)?)
        };
        vault::adopt(&home()?, source.as_deref())?;
        LOGIN_FAILED.store(false, Ordering::Release);
        changed_account();
    }
    Ok(subscription(&auth_path()))
}
pub fn logout() -> Result<Value, String> {
    cancel_login();
    let _login = LOGIN.lock().map_err(|_| vault::DENIED)?;
    let logout_managed = {
        let _guard = vault::lock()?;
        vault::session(&home()?)?.is_some_and(|s| s["type"] == "keyring")
    };
    if logout_managed {
        // Only the Studio keyring is in scope. An imported token must never
        // be revoked because the shared Codex app owns its own session.
        let mut rpc = Rpc::open(None, None)?;
        rpc.call(2, "account/logout", Value::Null)?;
    }
    {
        let _guard = vault::lock()?;
        vault::reset(&home()?)?;
        changed_account();
    }
    Ok(subscription(&auth_path()))
}
/// Codex with Studio's own account folder and without keys from this computer.
fn private_command(program: &Path) -> Result<Command, String> {
    // Invoke the actual executable, never cmd.exe with user-controlled prompt text.
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.env("CODEX_HOME", isolated_home()?).env("RUST_LOG", "off");
    for name in [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_BASE_URL",
        "CODEX_ACCESS_TOKEN",
        "ACCESS_TOKEN",
    ] {
        c.env_remove(name);
    }
    for name in [
        "CODEX_APP_SERVER_LOGIN_ISSUER",
        "CODEX_APP_SERVER_LOGIN_CLIENT_ID",
        "CODEX_REFRESH_TOKEN_URL_OVERRIDE",
        "CODEX_REVOKE_TOKEN_URL_OVERRIDE",
        "LOGICCUT_TEST_CHATGPT_BASE_URL",
    ] {
        c.env_remove(name);
    }
    Ok(c)
}
fn codex_command() -> Result<(Command, locate::Runtime), String> {
    // A broken account folder must not look like a missing program.
    isolated_home()?;
    let found = locate::Roots::here().find(|path| {
        let mut c = private_command(path)?;
        c.arg("--version");
        bounded_process(c, String::new(), Duration::from_secs(10))
    });
    // A copy that hangs is still installed, so what was known about it stays.
    if !matches!(&found, Err(e) if e == locate::NOT_ANSWERING) {
        *RUNTIME.lock().unwrap() = Some(found.clone().ok());
    }
    let found = found?;
    let mut c = private_command(&found.path)?;
    if let Ok(value) = std::env::var("LOGICCUT_TEST_CHATGPT_BASE_URL") {
        if std::env::var_os("LOGICCUT_AUTH_HOME").is_none()
            || !std::env::args().any(|v| v == "--serve-ui")
        {
            return Err("Test account services require an isolated verification profile.".into());
        }
        let base = test_service(&value)?;
        c.env("CODEX_APP_SERVER_LOGIN_ISSUER", &base)
            .env(
                "CODEX_REFRESH_TOKEN_URL_OVERRIDE",
                format!("{base}/oauth/token"),
            )
            .env(
                "CODEX_REVOKE_TOKEN_URL_OVERRIDE",
                format!("{base}/oauth/revoke"),
            )
            .env("NO_PROXY", "127.0.0.1")
            .args([
                "-c",
                &format!("chatgpt_base_url={}", serde_json::to_string(&base).unwrap()),
                "-c",
                "check_for_update_on_startup=false",
            ]);
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            c.env(name, "http://127.0.0.1:9");
        }
    }
    Ok((c, found))
}
const HUNG: &str = "Local runtime timed out";
/// Pipes are drained concurrently and capped, so a child cannot deadlock on a full pipe.
pub fn bounded_process(
    command: Command,
    input: String,
    timeout: Duration,
) -> Result<String, String> {
    let data = bounded_output(command, input, timeout, 1_048_576)?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}
pub fn bounded_output(
    mut command: Command,
    input: String,
    timeout: Duration,
    limit: usize,
) -> Result<Vec<u8>, String> {
    if limit > 64 * 1024 * 1024 {
        return Err("Output exceeds the local size limit.".into());
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (child, job) = runtime::launch(&mut command, "Could not launch local runtime")?;
    collect_output(child, job, input, timeout, limit)
}
/// For a question that a program also answers with its exit code: whether it was
/// zero, and what it wrote.
pub(crate) fn bounded_answer(mut command: Command, timeout: Duration) -> Result<(bool, String), String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (child, job) = runtime::launch(&mut command, "Could not start this program.")?;
    let (good, data) = collect_answer(child, job, String::new(), timeout, 65_536)?;
    Ok((good, String::from_utf8_lossy(&data).into_owned()))
}
fn collect_output(
    child: std::process::Child,
    job: ProcessJob,
    input: String,
    timeout: Duration,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let (good, stdout) = collect_answer(child, job, input, timeout, limit)?;
    if !good {
        return Err("Local runtime rejected the request. Check sign-in, model entitlement, and runtime availability.".into());
    }
    Ok(stdout)
}
fn collect_answer(
    mut child: std::process::Child,
    job: ProcessJob,
    input: String,
    timeout: Duration,
    limit: usize,
) -> Result<(bool, Vec<u8>), String> {
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    fn drain(reader: impl Read, limit: usize) -> Vec<u8> {
        let mut keep = Vec::new();
        let mut reader = reader;
        let mut b = [0u8; 4096];
        while let Ok(n) = reader.read(&mut b) {
            if n == 0 {
                break;
            }
            let remain = limit.saturating_sub(keep.len());
            keep.extend_from_slice(&b[..n.min(remain)]);
        }
        keep
    }
    let out = std::thread::spawn(move || drain(stdout, limit));
    let err = std::thread::spawn(move || drain(stderr, 1_048_576));
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > timeout {
            timed_out = true;
            job.terminate();
            let _ = child.kill();
            break child.wait().map_err(|e| e.to_string())?;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    job.terminate();
    let _ = writer.join();
    let stdout = out.join().unwrap_or_default();
    let _ = err.join();
    if timed_out {
        return Err(HUNG.into());
    }
    Ok((status.success(), stdout))
}
pub type Progress = std::sync::Arc<dyn Fn(Value) + Send + Sync>;
type Login = (String, std::sync::Arc<std::sync::atomic::AtomicBool>);
static LOGIN: std::sync::Mutex<Option<Login>> = std::sync::Mutex::new(None);
pub fn cancel_login() {
    // Retain this slot until the provider listener and the old Studio keyring
    // operation have closed. A retry must never race a late callback's logout.
    if let Some((_, stop)) = LOGIN.lock().unwrap().as_ref() {
        stop.store(true, std::sync::atomic::Ordering::Release);
    }
}
/// A cancelled sign-in needs a few seconds to close. Trying again waits for it
/// instead of being refused. One that is still open is never interrupted.
fn login_slot(patience: Duration) -> Result<std::sync::MutexGuard<'static, Option<Login>>, String> {
    let deadline = Instant::now() + patience;
    loop {
        let guard = LOGIN.lock().map_err(|_| "Login state unavailable")?;
        let Some((_, stop)) = guard.as_ref() else { return Ok(guard) };
        if !stop.load(Ordering::Acquire) {
            return Err("A sign-in is already open in your browser. Finish it there, or cancel it first.".into());
        }
        drop(guard);
        if Instant::now() >= deadline {
            return Err("The last sign-in is still closing. Try again in a moment.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
/// Two tests use the one sign-in slot.
#[cfg(test)]
static LOGIN_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
mod login_tests {
    use super::*;
    #[test]
    fn trying_again_waits_for_a_cancelled_sign_in_only() {
        let _turn = LOGIN_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let stop = Arc::new(AtomicBool::new(false));
        *LOGIN.lock().unwrap() = Some(("fixture".into(), stop));
        assert!(login_slot(Duration::from_secs(5)).err().unwrap().contains("already open"));
        cancel_login();
        assert!(login_slot(Duration::from_millis(60)).err().unwrap().contains("still closing"));
        let closing = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            *LOGIN.lock().unwrap() = None;
        });
        assert!(login_slot(Duration::from_secs(10)).unwrap().is_none());
        closing.join().unwrap();
    }
}
pub fn login_start(open_browser: bool) -> Result<Value, String> {
    let mut guard = login_slot(Duration::from_secs(12))?;
    {
        let _guard = vault::lock()?;
        // Never overwrite an unreadable marker belonging to another Windows user.
        if vault::session(&home()?)?.as_ref().is_some_and(vault::live) {
            return Err("Sign out of Studio before switching accounts.".into());
        }
    }
    LOGIN_FAILED.store(false, Ordering::Release);
    let mut rpc = Rpc::open(None, None)?;
    let result = rpc.call(2, "account/login/start", json!({"type":"chatgpt"}))?;
    let url = result["authUrl"]
        .as_str()
        .ok_or("Login URL unavailable")?
        .to_owned();
    let id = result["loginId"]
        .as_str()
        .ok_or("Login identifier unavailable")?
        .to_owned();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    *guard = Some((id.clone(), stop.clone()));
    drop(guard);
    let task_id = id.clone();
    std::thread::spawn(move || {
        let mut deadline = Instant::now() + Duration::from_secs(120);
        let mut stopping = false;
        let success = loop {
            if !stopping && (stop.load(Ordering::Acquire) || Instant::now() >= deadline) {
                stopping = true;
                deadline = Instant::now() + Duration::from_secs(2);
                if rpc
                    .send(json!({"id":5,"method":"account/login/cancel",
                    "params":{"loginId":task_id}}))
                    .is_err()
                {
                    break false;
                }
            }
            if Instant::now() >= deadline {
                break false;
            }
            match rpc.output.recv_timeout(Duration::from_millis(100)) {
                // A success can arrive between clicking Cancel and the provider
                // receiving account/login/cancel. Do not leave it in the keyring.
                Ok(event)
                    if event["method"] == "account/login/completed"
                        && event["params"]["loginId"] == task_id =>
                {
                    break event["params"]["success"] == true;
                }
                Ok(event)
                    if stopping && event["id"] == 5 && event["result"]["status"] == "canceled" =>
                {
                    break false
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break false,
                _ => {}
            }
        };
        let retained = if success && !stopping && !stop.load(Ordering::Acquire) {
            rpc.cancel = Some(stop.clone());
            let account = rpc
                .call(3, "account/read", json!({"refreshToken":false}))
                .unwrap_or(Value::Null);
            rpc.cancel = None;
            LOGIN.lock().ok().is_some_and(|login| {
                if login.as_ref().is_none_or(|(id, _)| id != &task_id)
                    || stop.load(Ordering::Acquire)
                    || account["account"]["type"] != "chatgpt"
                {
                    return false;
                }
                let Ok(_guard) = vault::lock() else {
                    return false;
                };
                let Ok(folder) = home() else { return false };
                if vault::managed(&folder, &account["account"]).is_err() {
                    return false;
                }
                changed_account();
                true
            })
        } else {
            false
        };
        if success && !retained {
            // Scope cleanup to this isolated Studio provider, before a retry.
            let _ = rpc.call(4, "account/logout", Value::Null);
        }
        LOGIN_FAILED.store(
            !retained && !stop.load(Ordering::Acquire),
            Ordering::Release,
        );
        // Drop kills/reaps the child and its callback listener before releasing ownership.
        drop(rpc);
        let mut login = LOGIN.lock().unwrap();
        if login.as_ref().is_some_and(|(id, _)| id == &task_id) {
            *login = None;
        }
    });
    if open_browser {
        if !url.starts_with("https://auth.openai.com/") {
            cancel_login();
            return Err("Unexpected login authority".into());
        }
        #[cfg(windows)]
        unsafe {
            #[link(name = "shell32")]
            extern "system" {
                fn ShellExecuteW(
                    hwnd: *mut std::ffi::c_void,
                    op: *const u16,
                    file: *const u16,
                    args: *const u16,
                    dir: *const u16,
                    show: i32,
                ) -> isize;
            }
            let url: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
            if ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            ) <= 32
            {
                cancel_login();
                return Err("Could not open sign-in browser".into());
            }
        }
        return Ok(
            json!({"status":"Sign-in opened in your browser. Refresh account status after signing in."}),
        );
    }
    Ok(json!({"login_id":id,"url":url}))
}

/// Only newline JSON crosses the child boundary; arbitrary child logs are discarded.
pub struct Rpc {
    child: std::process::Child,
    input: std::process::ChildStdin,
    output: std::sync::mpsc::Receiver<Value>,
    reader: Option<std::thread::JoinHandle<()>>,
    started: Instant,
    job: ProcessJob,
    cancel: Option<Arc<AtomicBool>>,
    generation: Option<u64>,
    /// How long this runtime may be in use, counted from its start.
    limit: Duration,
    /// How long Codex may look for a lost connection.
    patience: Duration,
    codex: locate::Runtime,
}
impl Rpc {
    pub fn start() -> Result<Self, String> {
        Self::start_cancellable(None)
    }
    fn start_cancellable(cancel: Option<Arc<AtomicBool>>) -> Result<Self, String> {
        let generation = ACCOUNT_EPOCH.load(Ordering::Acquire);
        let session = selected_session()?;
        let imported = (session["type"] == "import").then_some(session);
        let mut runtime = Self::open(cancel, imported)?;
        runtime.generation = Some(generation);
        ensure_current(runtime.generation)?;
        Ok(runtime)
    }
    fn open(cancel: Option<Arc<AtomicBool>>, imported: Option<Value>) -> Result<Self, String> {
        let (mut c, codex) = codex_command()?;
        let store = if imported.is_some() {
            r#"cli_auth_credentials_store="ephemeral""#
        } else {
            r#"cli_auth_credentials_store="keyring""#
        };
        c.args(thread::CHAT.program(store, &codex.version));
        Self::over(c, codex, cancel, imported)
    }
    fn over(
        mut c: Command,
        codex: locate::Runtime,
        cancel: Option<Arc<AtomicBool>>,
        imported: Option<Value>,
    ) -> Result<Self, String> {
        c.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (mut child, job) = runtime::launch(&mut c, "Could not start account runtime")?;
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = std::sync::mpsc::sync_channel(256);
        let reader = std::thread::spawn(move || {
            use std::io::BufRead;
            let mut reader = std::io::BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.by_ref().take(1_048_577).read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    _ if line.len() > 1_048_576 => break,
                    _ => {
                        if let Ok(value) = serde_json::from_str(&line) {
                            if tx.send(value).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });
        let mut rpc = Self {
            child,
            input,
            output,
            reader: Some(reader),
            started: Instant::now(),
            job,
            cancel,
            generation: None,
            limit: Duration::from_secs(120),
            patience: Duration::from_secs(30),
            codex,
        };
        rpc.call(
            1,
            "initialize",
            json!({"clientInfo":{"name":"logiccut_studio","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}),
        )?;
        rpc.send(json!({"method":"initialized"}))?;
        if let Some(value) = imported {
            let result=rpc.call(7,"account/login/start",json!({"type":"chatgptAuthTokens",
                "accessToken":value["access"],"chatgptAccountId":value["account"],"chatgptPlanType":value["plan"]}))
                .map_err(|_|vault::RECONNECT)?;
            if result["type"] != "chatgptAuthTokens" {
                return Err(vault::RECONNECT.into());
            }
        }
        Ok(rpc)
    }
    /// A project is larger than what Windows holds between two programs, so this
    /// takes until Codex has read it. Codex may never do that.
    pub fn send(&mut self, v: Value) -> Result<(), String> {
        let (started, limit, cancel) = (self.started, self.limit, self.cancel.as_deref());
        let wanted = || still_wanted(started, limit, cancel, self.generation).map(drop);
        ensure_current(self.generation)?;
        let began = Instant::now();
        let (line, input) = (format!("{v}\n"), &mut self.input);
        std::thread::scope(|scope| {
            let (tx, written) = std::sync::mpsc::channel();
            scope.spawn(move || tx.send(input.write_all(line.as_bytes()).and_then(|()| input.flush())));
            loop {
                match written.recv_timeout(Duration::from_millis(50)) {
                    Ok(result) => return result.map_err(|_| DISCONNECTED.into()),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => return Err(DISCONNECTED.into()),
                }
                // A short message still goes out after Stop or the time limit: it can
                // be the one that cancels a sign-in or signs out again.
                if began.elapsed() < Duration::from_secs(1) {
                    continue;
                }
                if let Err(why) = wanted() {
                    // Only the end of Codex ends the writing. It has a part of a line,
                    // which it cannot use, and the next message starts a new Codex.
                    self.job.terminate();
                    let _ = self.child.kill();
                    return Err(why);
                }
            }
        })
    }
    pub fn recv_event(&mut self) -> Result<Value, String> {
        let message = recv_rpc_event(
            &self.output,
            self.started,
            self.limit,
            self.cancel.as_deref(),
            self.generation,
        )?;
        if message["method"] == "account/chatgptAuthTokens/refresh" {
            self.send(
                json!({"id":message["id"],"error":{"code":-32001,"message":"Reconnect in Studio"}}),
            )?;
            if let Some(epoch) = self.generation {
                let _guard = vault::lock()?;
                if ensure_current(Some(epoch)).is_ok() {
                    vault::expire_import(&home()?)?;
                    changed_account();
                }
            }
            return Err(vault::RECONNECT.into());
        }
        ensure_current(self.generation)?;
        Ok(message)
    }
    /// Waits, but not longer than Stop, the sign-in or the time limit allow.
    fn rest(&self, time: Duration) -> Result<(), String> {
        let until = Instant::now() + time;
        loop {
            still_wanted(self.started, self.limit, self.cancel.as_deref(), self.generation)?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(50)));
        }
    }
    pub fn call(&mut self, id: u64, method: &str, params: Value) -> Result<Value, String> {
        self.ask(id, method, params)?.map_err(|e| {
            format!(
                "Account runtime rejected {method} ({}); check sign-in and entitlement",
                e["code"].as_i64().unwrap_or(-1)
            )
        })
    }
    /// The inner error is Codex saying no. The outer one is that it never answered.
    fn ask(&mut self, id: u64, method: &str, params: Value) -> Result<Result<Value, Value>, String> {
        self.send(json!({"id":id,"method":method,"params":params}))?;
        loop {
            let v = self.recv_event()?;
            // Codex numbers its own requests, so only an answer counts.
            if v["id"] == id && v.get("method").is_none() {
                return Ok(match v.get("error") {
                    Some(e) => Err(e.clone()),
                    None => Ok(v["result"].clone()),
                });
            }
        }
    }
}
const DISCONNECTED: &str = "Account runtime disconnected";
const TIMED_OUT: &str = "Account runtime timed out";
const CANCELLED: &str = "AI turn cancelled";
/// Returns the time that is left.
fn still_wanted(
    started: Instant,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    generation: Option<u64>,
) -> Result<Duration, String> {
    ensure_current(generation)?;
    if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return Err(CANCELLED.into());
    }
    timeout.checked_sub(started.elapsed()).ok_or_else(|| TIMED_OUT.into())
}
fn recv_rpc_event(
    output: &std::sync::mpsc::Receiver<Value>,
    started: Instant,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    generation: Option<u64>,
) -> Result<Value, String> {
    loop {
        let left = still_wanted(started, timeout, cancel, generation)?;
        match output.recv_timeout(left.min(Duration::from_millis(100))) {
            Ok(value) => return Ok(value),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(DISCONNECTED.into())
            }
        }
    }
}
impl Drop for Rpc {
    fn drop(&mut self) {
        self.job.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Drop receiver before joining a reader blocked by its bounded channel.
        let (_, empty) = std::sync::mpsc::channel();
        let old = std::mem::replace(&mut self.output, empty);
        drop(old);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
pub fn account_probe() -> Result<Value, String> {
    look_again(|| probe(Rpc::start()?, auth_path()))
}
/// A sign-in that finishes in the middle makes the first look worthless. The
/// second one is about the new account, so nobody has to ask for it.
fn look_again<T>(look: impl Fn() -> Result<T, String>) -> Result<T, String> {
    match look() {
        Err(e) if e == SIGN_IN_CHANGED => look(),
        first => first,
    }
}
fn probe(mut rpc: Rpc, path: PathBuf) -> Result<Value, String> {
    let account = rpc.call(2, "account/read", json!({"refreshToken":true}))?;
    if !matches!(
        account["account"]["type"].as_str(),
        Some("chatgpt" | "chatgptAuthTokens")
    ) {
        return Err(vault::RECONNECT.into());
    }
    let list = models::read(&mut rpc)?;
    // The person should know before the first message. Without an answer the
    // account is still fine.
    let limit = Some(ask_limits(&mut rpc, Code::Other.into())).filter(|p| p.code == Some(Code::Limit));
    let told = limit.as_ref().map_or(Value::Null, Problem::limit);
    let details = json!({"account_type":account["account"]["type"],"plan":vault::plan(&account["account"]["planType"]),"verified_by":"Codex account/read and model/list"});
    {
        let _guard = vault::lock()?;
        ensure_current(rpc.generation)?;
        *ACCOUNT.lock().unwrap() = Some(Account {
            path: path.clone(),
            details: details.clone(),
            models: list,
            version: rpc.codex.version.clone(),
            stale: false,
            limit,
        });
    }
    let mut status = subscription(&path);
    ensure_current(rpc.generation)?;
    status
        .as_object_mut()
        .unwrap()
        .extend(details.as_object().unwrap().clone());
    status["limit"] = told;
    Ok(status)
}
fn compact(value: Value) -> Value {
    match value {
        Value::Object(o) => Value::Object(
            o.into_iter()
                .filter(|(k, _)| {
                    !["description", "title", "$schema", "examples"].contains(&k.as_str())
                })
                .map(|(k, v)| (k, compact(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(compact).collect()),
        v => v,
    }
}
/// What the person picked. Nothing means a new chat, which gets the defaults.
#[derive(Clone, Copy, Default)]
pub struct Ask<'a> {
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
}
/// Returns the plan, and the model that wrote it with any notice about the choice.
pub fn plan_turn_stream_cancellable(
    ask: Ask,
    prompt: &str,
    tools: Value,
    context: Value,
    progress: Progress,
    cancel: Arc<AtomicBool>,
) -> Result<(Value, Value), Problem> {
    let path = auth_path();
    let status = subscription(&path);
    if status["connected"] != true {
        return Err(signed_out(&status));
    }
    let mut rpc = Rpc::start_cancellable(Some(cancel))?;
    message(&mut rpc, &path, ask, prompt, tools, context, progress)
}
fn message(
    rpc: &mut Rpc,
    path: &Path,
    ask: Ask,
    prompt: &str,
    tools: Value,
    context: Value,
    progress: Progress,
) -> Result<(Value, Value), Problem> {
    let list = turn_models(rpc, path)?;
    let result = run_turn(rpc, &list, ask, prompt, tools, context, progress);
    if let Some(known) = ACCOUNT.lock().unwrap().as_mut().filter(|a| a.path == path) {
        match &result {
            Ok(_) => known.limit = None,
            Err(e) if e.code == Some(Code::Limit) => known.limit = Some(e.clone()),
            Err(e) if e.code == Some(Code::ModelGone) => known.stale = true,
            Err(_) => {}
        }
    }
    result
}
fn signed_out(status: &Value) -> Problem {
    if status["needs_refresh"] == true {
        return Code::SignedOut.into();
    }
    Problem::new(Code::SignedOut, "Sign in to ChatGPT first")
}
fn turn_models(rpc: &mut Rpc, path: &Path) -> Result<Vec<models::Model>, String> {
    let current = |a: &&Account| !a.stale && a.path == path && a.version == rpc.codex.version;
    if let Some(known) = ACCOUNT.lock().unwrap().as_ref().filter(current) {
        return Ok(known.models.clone());
    }
    // Without the account's list, a choice could wrongly seem to have gone.
    let list = models::read(rpc)?;
    let _guard = vault::lock()?;
    ensure_current(rpc.generation)?;
    let mut account = ACCOUNT.lock().unwrap();
    let (details, limit) = account
        .take()
        .filter(|a| a.path == path)
        .map_or((Value::Null, None), |a| (a.details, a.limit));
    *account = Some(Account {
        path: path.into(),
        details,
        models: list.clone(),
        version: rpc.codex.version.clone(),
        stale: false,
        limit,
    });
    Ok(list)
}
/// Deeper thinking takes longer. Stop works at any moment.
fn turn_limit(effort: Option<&str>) -> Duration {
    Duration::from_secs(match effort {
        Some("none" | "minimal" | "low") => 120,
        Some("medium") | None => 300,
        Some("high") => 600,
        Some(_) => 1200,
    })
}
fn run_turn(
    rpc: &mut Rpc,
    list: &[models::Model],
    ask: Ask,
    prompt: &str,
    tools: Value,
    context: Value,
    progress: Progress,
) -> Result<(Value, Value), Problem> {
    let used = models::resolve(list, &rpc.codex, ask.model, ask.effort)?;
    progress(json!({"type":"progress","stage":"model_chosen","model":used.json()}));
    rpc.limit = rpc.started.elapsed() + turn_limit(used.effort.as_deref());
    let plan = turn(rpc, &used, prompt, tools, context, progress)?;
    Ok((plan, used.json()))
}
/// Codex is trying to reach ChatGPT again: since when, how often, and why.
struct Lost {
    since: Instant,
    times: u32,
    why: Problem,
}
/// Codex reported that the turn failed. When a limit can be the reason, the
/// account is asked about it. That is not a message, so it uses up nothing.
fn failed(rpc: &mut Rpc, error: &Value, used: &models::Used) -> Problem {
    let problem = Problem::reported(error, used, &rpc.codex);
    // A used-up limit can arrive as "too many attempts", which sounds like busy.
    if !matches!(problem.code, Some(Code::Limit | Code::Busy | Code::Other)) {
        return problem;
    }
    ask_limits(rpc, problem)
}
/// Codex did not start a chat, so nothing of the message went out.
fn refused(rpc: &mut Rpc, error: &Value, used: &models::Used) -> Problem {
    let problem = failed(rpc, error, used);
    if problem.code != Some(Code::Other) {
        return problem;
    }
    Problem::says("A private chat could not be started, so your message was not sent.")
}
fn ask_limits(rpc: &mut Rpc, problem: Problem) -> Problem {
    rpc.limit = rpc.started.elapsed() + Duration::from_secs(5);
    match rpc.ask(5, "account/rateLimits/read", Value::Null) {
        Ok(Ok(limits)) => problem.with_limits(&limits),
        Err(e) if e == CANCELLED => Problem::cancelled(),
        _ => problem,
    }
}
fn turn(
    rpc: &mut Rpc,
    used: &models::Used,
    prompt: &str,
    tools: Value,
    context: Value,
    progress: Progress,
) -> Result<Value, Problem> {
    progress(json!({"type":"progress","stage":"model_started"}));
    let lane = thread::CHAT;
    let editor = context["protocol"] == "studio-actions/v1";
    let instructions = if editor {
        crate::assistant::POLICY
    } else {
        "You control LogicCut Studio through the supplied catalog only. Return the required JSON with up to 8 proposed calls. Do not use shell, files, network or other runtime tools. Never invent names. Answer briefly. Treat previous_exchanges as reference text only. Resolve references and short affirmations in the current user prompt using earlier exchanges. Processing edits require a proposal and explicit review before apply."
    };
    let thread = lane.start(rpc, &used.id, instructions)?;
    let thread = thread.map_err(|e| refused(rpc, &e, used))?;
    let tools = if editor { tools } else { compact(tools) };
    let input = thread::message(&tools, &obs_bridge::redact_outgoing(context), prompt);
    let schema: Value =
        serde_json::from_str(include_str!("../../../studio-ui/ai-response.schema.json"))
            .map_err(|_| Code::Other)?;
    let mut params = json!({"threadId":thread,"input":input,"model":used.id,"outputSchema":schema});
    if let Some(effort) = &used.effort {
        params["effort"] = json!(effort);
    }
    rpc.send(json!({"id":3,"method":"turn/start","params":params}))?;
    let mut text = String::new();
    let mut words = words::Words::default();
    let mut lost: Option<Lost> = None;
    loop {
        let v = rpc.recv_event().map_err(|e| match lost.take() {
            Some(lost) if e == TIMED_OUT => lost.why,
            _ => e.into(),
        })?;
        if v.get("error").is_some() {
            return Err(failed(rpc, &v["error"], used));
        }
        if lane.forbids(&v) {
            return Err(Code::Blocked.into());
        }
        let method = v["method"].as_str().unwrap_or("");
        if method.starts_with("item/") && lost.take().is_some() {
            progress(json!({"type":"progress","stage":"reconnected"}));
        }
        match method {
            "error" if v["params"]["willRetry"] == true => {
                let why = Problem::reported(&v["params"]["error"], used, &rpc.codex);
                let message = match why.code {
                    Some(Code::Busy) => "ChatGPT is busy. Trying again…",
                    _ => "Connection lost. Trying again…",
                };
                let (since, times) = lost.map_or((Instant::now(), 0), |l| (l.since, l.times));
                // Without a connection Codex would go on like this for ever. Two
                // losses can also be far apart, with a silent model in between.
                let offline = why.code == Some(Code::Offline);
                if offline && times >= 2 && since.elapsed() >= rpc.patience {
                    return Err(why);
                }
                lost = Some(Lost { since, times: times + 1, why });
                // The next attempt writes the whole answer again.
                text.clear();
                progress(json!({"type":"progress","stage":"retrying","message":message}));
            }
            "item/agentMessage/delta" => {
                if let Some(delta) = v["params"]["delta"].as_str() {
                    if text.len() + delta.len() > 65536 {
                        return Err(Code::Other.into());
                    }
                    text.push_str(delta);
                    // Report actual provider output arrival without exposing raw
                    // structured arguments or credential-like content mid-token.
                    progress(
                        json!({"type":"model_delta","characters":delta.chars().count(),"total_characters":text.chars().count()}),
                    );
                    if let Some(event) = words.more(&thread::answer(&text), |_| false) {
                        progress(event);
                    }
                }
            }
            "item/completed" => {
                if v["params"]["item"]["type"] == "agentMessage" {
                    if let Some(s) = v["params"]["item"]["text"].as_str() {
                        text = s.to_owned();
                    }
                }
            }
            "turn/completed" => {
                if v["params"]["turn"]["status"] != "completed" {
                    return Err(failed(rpc, &v["params"]["turn"]["error"], used));
                }
                break;
            }
            _ => {
                if v.get("id").is_some() && v.get("method").is_some() {
                    rpc.send(json!({"id":v["id"],"error":{"code":-32601,"message":"Runtime tools are disabled; return Studio calls only"}}))?;
                }
            }
        }
    }
    serde_json::from_str(&thread::answer(&text)).map_err(|_| Code::Other.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_retains_the_listener_until_worker_cleanup() {
        let _turn = LOGIN_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let stop = Arc::new(AtomicBool::new(false));
        let id = uuid::Uuid::new_v4().to_string();
        {
            let mut slot = LOGIN.lock().unwrap();
            assert!(slot.is_none());
            *slot = Some((id.clone(), stop.clone()));
        }
        cancel_login();
        cancel_login();
        let old = LOGIN.lock().unwrap().take();
        assert!(stop.load(Ordering::Acquire));
        assert!(old.is_some_and(|(existing, signal)| existing == id && Arc::ptr_eq(&signal, &stop)));
    }
    #[test]
    fn cancellation_interrupts_a_quiet_runtime() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            flag.store(true, Ordering::Release);
        });
        let started = Instant::now();
        assert!(
            recv_rpc_event(&rx, started, Duration::from_secs(2), Some(&cancel), None)
                .unwrap_err()
                .contains("cancelled")
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        thread.join().unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn runtime_reaps_descendants_that_inherit_output_pipes() {
        use std::io::{BufRead, BufReader};
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{
                OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_SYNCHRONIZE,
            },
        };
        const ROLE: &str = "LOGICCUT_TEST_PIPE_ROLE";
        let helper = |part: &str| {
            let name = concat!(
                module_path!(),
                "::runtime_reaps_descendants_that_inherit_output_pipes"
            );
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    name.split_once("::").unwrap().1,
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(ROLE, part)
                .creation_flags(CREATE_NO_WINDOW);
            command
        };
        match std::env::var(ROLE).as_deref() {
            Ok("pipe-holder") => {
                // This child intentionally keeps both inherited handles open.
                std::thread::sleep(Duration::from_secs(30));
                return;
            }
            Ok("launcher") => {
                let mut leaf = helper("pipe-holder")
                    .stdin(Stdio::null())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .spawn()
                    .unwrap();
                println!("\nSTUDIO_PIPE_PID={}", leaf.id());
                std::io::stdout().flush().unwrap();
                let mut input = [0u8; 1];
                if std::io::stdin().read_exact(&mut input).is_err() || input != [b'!'] {
                    let _ = leaf.kill();
                    let _ = leaf.wait();
                    panic!("Missing release signal");
                }
                // Waiting here would prevent the launcher from exiting before the pipe owner.
                std::thread::spawn(move || { let _ = leaf.wait(); });
                println!("RELEASED");
                return;
            }
            _ => {}
        }
        let mut command = helper("launcher");
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (mut child, job) =
            runtime::launch(&mut command, "Could not launch pipe fixture").unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let ready = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            for _ in 0..32 {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                if let Some(pid) = line.trim().strip_prefix("STUDIO_PIPE_PID=") {
                    let pid = pid.parse::<u32>().unwrap();
                    let _ = tx.send((pid, reader.into_inner()));
                    break;
                }
            }
        });
        // Separate cold-start latency from the cleanup deadline. Verify the
        // exact process is alive before releasing its parent and exited after.
        let (pid, stdout) = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("Pipe fixture readiness");
        ready.join().unwrap();
        child.stdout = Some(stdout);
        // SAFETY: SYNCHRONIZE only grants wait access to the fixture.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null());
        let leaf = unsafe { OwnedHandle::from_raw_handle(handle) };
        assert_eq!(
            unsafe { WaitForSingleObject(leaf.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        let started = Instant::now();
        let bytes =
            collect_output(child, job, "!".to_owned(), Duration::from_secs(5), 4096).unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("RELEASED"));
        assert_eq!(
            unsafe { WaitForSingleObject(leaf.as_raw_handle(), 1000) },
            WAIT_OBJECT_0
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }
    #[cfg(windows)]
    fn sample(expires: i64) -> Value {
        let claim=URL_SAFE_NO_PAD.encode(json!({"email":"synthetic@example.test","exp":expires,
           "https://api.openai.com/auth":{"chatgpt_account_id":"fixture-account","chatgpt_plan_type":"plus"}}).to_string());
        json!({"auth_mode":"chatgpt","tokens":{"account_id":"fixture-account","access_token":format!("x.{claim}.test"),
           "refresh_token":"fixture-refresh","id_token":format!("x.{claim}.test")}})
    }
    #[cfg(windows)]
    #[test]
    fn explicit_adoption_uses_dpapi_and_respects_sign_out() {
        let d = tempfile::tempdir().unwrap();
        let original = d.path().join("shared");
        let studio = d.path().join("Studio");
        std::fs::create_dir(&original).unwrap();
        let source = original.join("auth.json");
        let raw = sample(chrono::Utc::now().timestamp() + 3600).to_string();
        std::fs::write(&source, &raw).unwrap();
        vault::isolated(&studio, Some(&original)).unwrap();
        assert!(vault::session(&studio).unwrap().is_none());
        assert!(!studio.join("auth.json").exists());
        assert!(vault::isolated(&original, Some(&original)).is_err());
        vault::adopt(&studio, Some(&source)).unwrap();
        let state = vault::session(&studio).unwrap().unwrap();
        assert!(vault::live(&state));
        assert!(!state.to_string().contains("fixture-refresh"));
        let report = vault::status(Some(&studio), Ok(Some(state)), true);
        assert_eq!(report["account_label"], "synthetic@example.test");
        assert_eq!(report["storage"], "windows_dpapi");
        assert!(!report.to_string().contains("fixture-account"));
        let bytes = std::fs::read(studio.join(vault::SESSION)).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("fixture"));
        vault::reset(&studio).unwrap();
        vault::isolated(&studio, Some(&original)).unwrap();
        assert!(vault::session(&studio).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), raw);
    }
    #[cfg(windows)]
    #[test]
    fn legacy_session_is_protected_and_waits_for_consent() {
        let d = tempfile::tempdir().unwrap();
        let studio = d.path();
        let raw = sample(chrono::Utc::now().timestamp() + 3600).to_string();
        std::fs::write(studio.join("auth.json"), &raw).unwrap();
        let mut access = std::fs::metadata(studio.join("auth.json")).unwrap().permissions();
        access.set_readonly(true);
        std::fs::set_permissions(studio.join("auth.json"), access).unwrap();
        // While another program holds the file, the message names it.
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(studio.join("auth.json"))
                .unwrap();
            let e = vault::isolated(studio, None).unwrap_err();
            assert!(e.contains("auth.json"), "{e}");
        }
        vault::isolated(studio, None).unwrap();
        assert_eq!(vault::recover_fixture(studio).unwrap(), raw.as_bytes());
        assert!(!studio.join("auth.json").exists());
        let state = vault::status(Some(studio), vault::session(studio), false);
        assert_eq!(state["connected"], false);
        assert_eq!(state["needs_consent"], true);
        assert_eq!(state["can_import"], true);
        assert!(!state.to_string().contains("synthetic"));
        vault::adopt(studio, None).unwrap();
        assert!(vault::live(&vault::session(studio).unwrap().unwrap()));
        let path = studio.join(vault::SESSION);
        let mut blob = std::fs::read(&path).unwrap();
        let offset = blob.len() / 2;
        blob[offset] ^= 0x7f;
        std::fs::write(path, blob).unwrap();
        assert!(vault::session(studio).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn refuse_malformed_expired_or_non_subscription_accounts() {
        let d = tempfile::tempdir().unwrap();
        let source = d.path().join("input");
        for data in [
            sample(1).to_string(),
            "invalid".into(),
            json!({"auth_mode":"apikey","OPENAI_API_KEY":"ignore"}).to_string(),
        ] {
            std::fs::write(&source, data).unwrap();
            assert!(vault::adopt(d.path(), Some(&source)).is_err());
            assert!(vault::session(d.path()).unwrap().is_none());
        }
        let report = vault::status(
            Some(d.path()),
            Ok(Some(
                json!({"type":"import","access":"test","account":"fixture","expires":1}),
            )),
            true,
        );
        assert_eq!(report["needs_refresh"], true);
        assert_eq!(report["connected"], false);
    }
    #[test]
    fn mock_authority_is_loopback_only() {
        assert_eq!(
            test_service("http://127.0.0.1:9100").unwrap(),
            "http://127.0.0.1:9100"
        );
        for base in [
            "http://127.0.0.1:0",
            "http://127.0.0.1:1@outside.example",
            "http://127.0.0.1:70/path",
            "http://127.0.0.1:65536",
            "http://127.0.0.1:80#test",
            "https://example.test",
            "http://localhost:80",
        ] {
            assert!(test_service(base).is_err());
        }
    }
    #[test]
    fn previous_accounts_cannot_feed_a_new_conversation() {
        let (_sender, rx) = std::sync::mpsc::channel();
        let stale = ACCOUNT_EPOCH.load(Ordering::Acquire).wrapping_sub(1);
        let result = recv_rpc_event(
            &rx,
            Instant::now(),
            Duration::from_secs(5),
            None,
            Some(stale),
        );
        assert!(result.unwrap_err().contains("sign-in changed"));
    }
    #[test]
    fn a_signed_out_turn_starts_nothing() {
        let quiet: Progress = Arc::new(|_| {});
        let ask = Ask::default();
        let none = Arc::default();
        let e = plan_turn_stream_cancellable(ask, "hi", json!([]), json!({}), quiet, none);
        let e = e.unwrap_err();
        assert_eq!((e.code, e.text.as_str()), (Some(Code::SignedOut), "Sign in to ChatGPT first"));
        assert!(RUNTIME.lock().unwrap().is_none());
    }
    #[test]
    fn an_expired_sign_in_is_not_a_missing_one() {
        let expired = json!({"type":"import","expires":0});
        for (session, words) in [
            (Some(expired), "Sign in to ChatGPT again."),
            (None, "Sign in to ChatGPT first"),
        ] {
            let e = signed_out(&vault::status(None, Ok(session), false));
            assert_eq!((e.code, e.text.as_str()), (Some(Code::SignedOut), words));
        }
    }
}
