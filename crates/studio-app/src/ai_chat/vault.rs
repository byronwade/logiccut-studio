//! Studio owns its own account store. Reading a Codex credential requires
//! an explicit local choice. No credential is handed to the frontend.
use super::{json, Engine, Path, PathBuf, Value, URL_SAFE_NO_PAD};
use std::{fs, io::Read, sync::Mutex};
pub(super) const DENIED: &str = "Cannot access protected Studio sign-in storage.";
pub(super) const RECONNECT: &str = "Reconnect to ChatGPT or select an active Codex sign-in.";
pub(super) const SESSION: &str = "studio-session.dpapi";
const PENDING: &str = "previous-sign-in.dpapi";
const MAGIC: &[u8] = b"LC-DPAPI-1\0";
const MAX: u64 = 256 * 1024;
static LOCK: Mutex<()> = Mutex::new(());
pub(super) fn lock() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    LOCK.lock().map_err(|_| DENIED.into())
}
#[cfg(windows)]
pub(super) fn crypt(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    if bytes.is_empty() || bytes.len() > MAX as usize + 8192 {
        return Err(DENIED.into());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: input remains valid during the synchronous Windows call.
    // DPAPI allocates output with LocalAlloc. No machine-wide protection
    // flag is used, so only this Windows user can unseal a saved session.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(DENIED.into());
        }
        let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = data.to_vec();
        for b in data {
            std::ptr::write_volatile(b, 0)
        }
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}
#[cfg(not(windows))]
pub(super) fn crypt(_: &[u8], _: bool) -> Result<Vec<u8>, String> {
    Err(DENIED.into())
}

fn protect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = MAGIC.to_vec();
    out.extend(crypt(bytes, true)?);
    if unseal(&out)? != bytes {
        return Err(DENIED.into());
    }
    Ok(out)
}
#[cfg(all(test, windows))]
pub(super) fn recover_fixture(home: &Path) -> Result<Vec<u8>, String> {
    unseal(&read(&home.join(PENDING))?)
}
fn unseal(data: &[u8]) -> Result<Vec<u8>, String> {
    crypt(data.strip_prefix(MAGIC).ok_or(DENIED)?, false)
}
pub(super) fn read(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| DENIED)?;
    if !metadata.is_file() || metadata.is_symlink() || metadata.len() > MAX + 8192 {
        return Err(DENIED.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(DENIED.into());
        }
    }
    let mut raw = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX + 8193).read_to_end(&mut raw))
        .map_err(|_| DENIED)?;
    if raw.len() as u64 != metadata.len() {
        return Err(DENIED.into());
    }
    Ok(raw)
}
// Windows won't replace a file marked read-only. Every file written here is
// Studio's own, so the mark can go.
fn unlock(path: &Path) -> Result<(), String> {
    let mut access = fs::metadata(path).map_err(|_| DENIED)?.permissions();
    #[cfg(windows)]
    if access.readonly() {
        #[allow(clippy::permissions_set_readonly_false)]
        access.set_readonly(false);
        fs::set_permissions(path, access).map_err(|_| DENIED)?;
    }
    #[cfg(not(windows))]
    let _ = &mut access;
    Ok(())
}
pub(super) fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.try_exists().map_err(|_| DENIED)? {
        read(path)?;
        unlock(path)?;
    }
    crate::productions::atomic(path, bytes).map_err(|_| DENIED.to_string())
}
pub(super) fn separate(home: &Path, shared: &Path) -> Result<(), String> {
    let normalized = |path: &Path| {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        #[cfg(windows)]
        let canonical = PathBuf::from(canonical.to_string_lossy().to_lowercase());
        canonical
    };
    let current = normalized(home);
    let original = normalized(shared);
    if current.starts_with(&original) || original.starts_with(&current) {
        return Err(DENIED.into());
    }
    Ok(())
}
pub(super) fn isolated(home: &Path, original: Option<&Path>) -> Result<(), String> {
    if !home.is_absolute() || home.parent().is_none() {
        return Err(DENIED.into());
    }
    #[cfg(windows)]
    if home.to_string_lossy().starts_with(['\\', '/']) {
        return Err(DENIED.into());
    }
    if original.is_some_and(|o| home.starts_with(o) || o.starts_with(home)) {
        return Err(DENIED.into());
    }
    fs::create_dir_all(home).map_err(|_| DENIED)?;
    let m = fs::symlink_metadata(home).map_err(|_| DENIED)?;
    if !m.is_dir() || m.is_symlink() {
        return Err(DENIED.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(DENIED.into());
        }
    }
    if let Some(original) = original {
        separate(home, original)?;
    }
    let marker = home.join("studio-isolated");
    if !marker.try_exists().map_err(|_| DENIED)? {
        crate::security::private_path(home, true)?;
        write(&marker, b"Studio account storage")?;
    }
    // A pre-upgrade copy may have been created without consent. It is
    // encrypted before first use and it never becomes an active login.
    let old = home.join("auth.json");
    if old.try_exists().map_err(|_| DENIED)? {
        let content = read(&old)?;
        if !content.starts_with(MAGIC) {
            let sealed = protect(if content.is_empty() {
                b"null"
            } else {
                &content
            })?;
            write(&old, &sealed).map_err(|_| {
                format!(
                    "Studio couldn’t protect an earlier sign-in. Delete {} and reopen Studio.",
                    old.display()
                )
            })?;
        }
        let mut target = home.join(PENDING);
        if target.try_exists().map_err(|_| DENIED)? {
            target = home.join(format!("previous-{}.dpapi", uuid::Uuid::new_v4()));
        }
        fs::rename(&old, &target).map_err(|_| DENIED)?;
    }
    Ok(())
}
pub(super) fn source() -> Option<PathBuf> {
    if cfg!(test) || std::env::var_os("LOGICCUT_AUTH_HOME").is_some() {
        return None;
    }
    #[cfg(not(windows))]
    return None;
    #[cfg(windows)]
    {
        let src = super::original_auth_path();
        if !src.is_absolute() {
            return None;
        }
        fs::symlink_metadata(&src)
            .ok()
            .filter(|m| m.is_file() && !m.is_symlink() && m.len() <= MAX)
            .map(|_| src)
    }
}

pub(super) fn session(home: &Path) -> Result<Option<Value>, String> {
    let path = home.join(SESSION);
    if !path.try_exists().map_err(|_| DENIED)? {
        return Ok(None);
    }
    let data = read(&path)?;
    #[cfg(not(windows))]
    if data == b"managed" {
        return Ok(Some(json!({"type":"keyring"})));
    }
    let v: Value = serde_json::from_slice(&unseal(&data)?).map_err(|_| DENIED)?;
    if !matches!(v["type"].as_str(), Some("keyring" | "import")) {
        return Err(DENIED.into());
    }
    Ok(Some(v))
}
fn store(home: &Path, v: &Value) -> Result<(), String> {
    let plain = serde_json::to_vec(v).map_err(|_| DENIED)?;
    write(&home.join(SESSION), &protect(&plain)?)
}
pub(super) fn managed(home: &Path, account: &Value) -> Result<(), String> {
    #[cfg(windows)]
    return store(
        home,
        &json!({"type":"keyring","label":label(&account["email"]),"plan":plan(&account["planType"])}),
    );
    #[cfg(not(windows))]
    {
        let _ = account;
        write(&home.join(SESSION), b"managed")
    }
}
fn label(v: &Value) -> &str {
    v.as_str()
        .filter(|s| s.len() <= 180 && !s.chars().any(char::is_control) && s.contains('@'))
        .unwrap_or("ChatGPT account")
}
pub(super) fn plan(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        matches!(
            *s,
            "free" | "plus" | "pro" | "promax" | "team" | "business" | "enterprise" | "edu" | "go"
        )
    })
}
fn claims(v: &Value) -> Value {
    v.as_str()
        .and_then(|s| s.split('.').nth(1))
        .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or(Value::Null)
}
fn import_value(auth: &Value) -> Result<Value, String> {
    if auth["auth_mode"] != "chatgpt" {
        return Err(RECONNECT.into());
    }
    let tokens = &auth["tokens"];
    let access = &tokens["access_token"];
    let data = claims(access);
    let profile = claims(&tokens["id_token"]);
    let details = &data["https://api.openai.com/auth"];
    let account = tokens["account_id"]
        .as_str()
        .or_else(|| details["chatgpt_account_id"].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .ok_or(RECONNECT)?;
    if details["chatgpt_account_id"]
        .as_str()
        .is_some_and(|s| s != account)
    {
        return Err(RECONNECT.into());
    }
    let exp = data["exp"].as_i64().ok_or(RECONNECT)?;
    if exp <= chrono::Utc::now().timestamp() {
        return Err(RECONNECT.into());
    }
    let email = profile.get("email").unwrap_or(&data["email"]);
    // No API key, ID token or shared refresh token is adopted. Refreshing a
    // shared credential can rotate it out from under its original owner.
    Ok(
        json!({"type":"import","access":access,"expires":exp,"account":account,
        "label":label(email),"plan":plan(&details["chatgpt_plan_type"])}),
    )
}
pub(super) fn adopt(home: &Path, source: Option<&Path>) -> Result<(), String> {
    if session(home)?.is_some_and(|s| live(&s)) {
        return Err("Sign out of Studio before switching accounts.".into());
    }
    let raw = if let Some(origin) = source {
        read(origin)?
    } else {
        unseal(&read(&home.join(PENDING))?)?
    };
    let auth = serde_json::from_slice(&raw).map_err(|_| RECONNECT)?;
    store(home, &import_value(&auth)?)
}
pub(super) fn live(v: &Value) -> bool {
    v["type"] == "keyring"
        || (v["type"] == "import"
            && v["expires"]
                .as_i64()
                .is_some_and(|e| e > chrono::Utc::now().timestamp())
            && v["access"].is_string()
            && v["account"].is_string())
}
pub(super) fn expire_import(home: &Path) -> Result<(), String> {
    if session(home)?.is_some_and(|s| s["type"] == "import") {
        store(home, &json!({"type":"import","expires":0}))?;
    }
    Ok(())
}
pub(super) fn reset(home: &Path) -> Result<(), String> {
    let path = home.join(SESSION);
    if path.try_exists().map_err(|_| DENIED)? {
        read(&path)?;
        fs::remove_file(&path).map_err(|_| DENIED)?;
    }
    Ok(())
}
pub(super) fn status(
    home: Option<&Path>,
    state: Result<Option<Value>, String>,
    offer: bool,
) -> Value {
    let issue = state.is_err();
    let reason = state.as_ref().err().cloned().unwrap_or_default();
    let current = state.ok().flatten().unwrap_or(Value::Null);
    let pending = home.is_some_and(|p| p.join(PENDING).is_file());
    let connected = live(&current);
    let expired = !connected && current["type"] == "import";
    let storage = if issue {
        "unavailable"
    } else if current["type"] == "keyring" {
        "keyring"
    } else if current["type"] == "import" || pending {
        "windows_dpapi"
    } else {
        "none"
    };
    let status = if connected {
        "ready"
    } else if expired {
        "reauthenticate"
    } else {
        "signed_out"
    };
    json!({"connected":connected,"auth_mode":if connected{"chatgpt"}else{"signed_out"},
        "account_label":label(&current["label"]),"plan":plan(&current["plan"]),"status":status,
        "storage":storage,"can_import":!issue&&!connected&&(offer||pending),"needs_consent":!issue&&!connected&&pending,
        "has_current_codex":offer,
        "needs_refresh":expired,
        "availability":if issue{reason.as_str()}else if expired{RECONNECT}else{"Codex checks model availability on each turn"}})
}
