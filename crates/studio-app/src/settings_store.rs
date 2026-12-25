//! Guard the two independently writable desktop data files. A bad read must
//! never become an empty file on the next routine preference or channel edit.
use super::{defaults, unprotect, valid_settings, StudioResult};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(super) const PREFERENCES: &str = "phase6-settings.json";
pub(super) const VAULT: &str = "phase6-destinations.json";
const LIMIT: usize = 8 * 1024 * 1024;
const BUSY: &str = "Another window is saving. Try again in a moment.";
const REFRESH: &str = "The file changed in another window. Reopen Studio to load the latest copy.";
const UNREADABLE:&str="Studio cannot read this file. Check its permissions and close any app using it, then reopen Studio.";
const LOCKED: &str = "Another program is using this file, or Windows denied access. The saved copy is unchanged. Try again in a moment.";
const INVALID: &str =
    "Studio could not verify this file. Restore a known good copy, then reopen Studio.";
const UNSAVED: &str = "Studio could not write this file. Check disk space and permissions.";
const SKIPPED:&str="The earlier file could not be verified. It remains in the previous installation. Restore a valid copy in the library and reopen Studio.";

#[derive(Default)]
pub(super) struct Guards {
    pub preferences: Guard,
    pub vault: Guard,
}
#[derive(Default)]
pub(super) struct Guard {
    path: PathBuf,
    previous: Option<Vec<u8>>,
    // Bytes this process tried to write but could not confirm.
    attempted: Option<Vec<u8>>,
    problem: Option<&'static str>,
    recovery: Option<String>,
}
pub(super) type Destinations = BTreeMap<String, Value>;
pub(super) type Secrets = BTreeMap<String, String>;

fn regular(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
            }
            if !m.is_file() || m.is_symlink() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            Ok(true)
        }
    }
}
fn read_exact_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    // Broken links and sharing violations are errors, never a first launch.
    if !regular(path)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > LIMIT as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(bytes))
}

// Keep the unreadable original in place so even a second launch remains
// protected. Use one verified sibling per distinct damaged byte sequence.
fn preserve(path: &Path, bytes: &[u8]) -> Option<String> {
    let hash = format!("{:x}", Sha256::digest(bytes));
    let name = format!(
        "{}.unreadable-{}.bak",
        path.file_name()?.to_str()?,
        &hash[..16]
    );
    let backup = path.with_file_name(&name);
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&backup) {
        Ok(mut file) => {
            file.write_all(bytes).ok()?;
            file.sync_all().ok()?;
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    (read_exact_file(&backup).ok()?.as_deref() == Some(bytes)).then_some(name)
}

// Duplicate keys are ambiguous in hand-edited or interrupted JSON. Check
// the input before decoding it into a map that would discard one value.
struct Unique;
impl<'de> serde::Deserialize<'de> for Unique {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Unique;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("Studio settings")
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Unique, E> {
                Ok(Unique)
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Unique, E> {
                Ok(Unique)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Unique, E> {
                Ok(Unique)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Unique, E> {
                Ok(Unique)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Unique, E> {
                Ok(Unique)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Unique, E> {
                Ok(Unique)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Unique, A::Error> {
                while seq.next_element::<Unique>()?.is_some() {}
                Ok(Unique)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Unique, A::Error> {
                let mut seen = std::collections::HashSet::new();
                while let Some(k) = map.next_key::<String>()? {
                    if !seen.insert(k) {
                        return Err(serde::de::Error::custom("duplicate field"));
                    }
                    map.next_value::<Unique>()?;
                }
                Ok(Unique)
            }
        }
        de.deserialize_any(Visitor)
    }
}

impl Guard {
    fn load<T>(
        base: &Path,
        file: &str,
        skipped: &[String],
        fallback: impl FnOnce() -> T,
        decode: impl FnOnce(&Value) -> Option<T>,
    ) -> (Self, T) {
        let mut out = Self {
            path: base.join(file),
            ..Self::default()
        };
        match read_exact_file(&out.path) {
            Ok(None) if skipped.iter().any(|s| s == file) => out.problem = Some(SKIPPED),
            Ok(None) => {}
            Err(_) => out.problem = Some(UNREADABLE),
            Ok(Some(bytes)) => {
                let parsed = serde_json::from_slice::<Unique>(&bytes)
                    .ok()
                    .and_then(|_| serde_json::from_slice::<Value>(&bytes).ok());
                if let Some(data) = parsed.as_ref().and_then(decode) {
                    out.previous = Some(bytes);
                    return (out, data);
                }
                out.problem = Some(INVALID);
                out.recovery = preserve(&out.path, &bytes);
            }
        }
        (out, fallback())
    }
    pub fn notice(&self) -> Value {
        if let Some(message) = self.problem {
            json!({"file":self.path.file_name().and_then(|n|n.to_str()),"message":message,"backup":self.recovery})
        } else {
            Value::Null
        }
    }
    pub fn writable(&self) -> StudioResult<()> {
        match self.problem {
            Some(message) => Err(message.into()),
            None => Ok(()),
        }
    }
    // The entries in memory are the ones last verified on disk, so a stream can
    // use them even while the file itself can't be changed.
    pub fn loaded(&self) -> StudioResult<()> {
        if self.previous.is_some() {
            Ok(())
        } else {
            self.writable()
        }
    }
    fn stop(&mut self, description: &'static str) -> StudioResult<()> {
        self.problem = Some(description);
        Err(description.into())
    }
    pub fn store(&mut self, value: &Value) -> StudioResult<()> {
        self.writable()?;
        let bytes = serde_json::to_vec_pretty(value).map_err(|_| UNSAVED)?;
        if bytes.len() > LIMIT {
            return Err("This settings file exceeds the 8 MB limit.".into());
        }
        let parent = self.path.parent().ok_or(UNSAVED)?;
        // A lock, a backup tool or a full disk passes. Only a file that is no
        // longer the one Studio loaded stops later saves.
        fs::create_dir_all(parent).map_err(|_| UNSAVED)?;
        // Separate process lock, then compare the actual bytes that this
        // process loaded. Deletion, replacement and late corruption all fail
        // closed. Hold the lock through the atomic rename and readback.
        let lock_path = self.path.with_extension("json.writer.lock");
        regular(&lock_path).map_err(|_| UNSAVED)?;
        let lock = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|_| UNSAVED)?;
        if lock.try_lock().is_err() {
            return Err(BUSY.into());
        }
        match read_exact_file(&self.path) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput
                ) =>
            {
                return self.stop(UNREADABLE)
            }
            Err(_) => return Err(LOCKED.into()),
            Ok(current) if current == self.previous => {}
            Ok(current) if current.is_some() && current == self.attempted => {
                self.previous = current;
            }
            Ok(_) => return self.stop(REFRESH),
        }
        if self.previous.as_ref() == Some(&bytes) {
            return Ok(());
        }
        self.attempted = Some(bytes.clone());
        crate::productions::atomic(&self.path, &bytes).map_err(|_| {
            if self.path.exists() {
                LOCKED
            } else {
                UNSAVED
            }
        })?;
        match read_exact_file(&self.path) {
            Ok(Some(saved)) if saved == bytes => {}
            Ok(_) => return self.stop(UNREADABLE),
            Err(_) => return Err(LOCKED.into()),
        }
        self.attempted = None;
        self.previous = Some(bytes);
        Ok(())
    }
}

fn parse_destinations(value: &Value) -> Option<(Destinations, Secrets)> {
    if value.as_object()?.len() != 2 {
        return None;
    }
    let rows: Destinations = serde_json::from_value(value.get("destinations")?.clone()).ok()?;
    let keys: Secrets = serde_json::from_value(value.get("keys")?.clone()).ok()?;
    if rows.len() > 8 || keys.keys().any(|k| !rows.contains_key(k)) {
        return None;
    }
    for (id, v) in &rows {
        if id.is_empty()
            || v["id"].as_str() != Some(id.as_str())
            || v["name"].as_str()?.trim().is_empty()
            || !v["enabled"].is_boolean()
            || v["key_present"].as_bool()? != keys.contains_key(id)
            || v.get("stream_key")
                .is_some_and(|k| !k.is_null() && !matches!(k.as_str(), Some("********" | "")))
        {
            return None;
        }
        let url = url::Url::parse(v["server_url"].as_str()?).ok()?;
        if !matches!(url.scheme(), "rtmps" | "rtmp")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        if let Some(k) = keys.get(id) {
            if unprotect(k).ok()?.is_empty() {
                return None;
            }
        }
    }
    Some((rows, keys))
}
impl Guards {
    pub fn load(root: &Path, skipped: &[String]) -> (Self, Value, Destinations, Secrets) {
        let (preferences, settings) = Guard::load(root, PREFERENCES, skipped, defaults, |v| {
            valid_settings(v).ok()?;
            Some(v.clone())
        });
        let (vault, (destinations, keys)) =
            Guard::load(root, VAULT, skipped, Default::default, parse_destinations);
        (Self { preferences, vault }, settings, destinations, keys)
    }
    pub fn status(&self) -> Value {
        json!({"settings":self.preferences.notice(),"destinations":self.vault.notice()})
    }
    pub fn write_destinations(&mut self, rows: &Destinations, keys: &Secrets) -> StudioResult<()> {
        self.vault.writable()?;
        let v = json!({"destinations":rows,"keys":keys});
        parse_destinations(&v).ok_or("Check the server address and connect a valid stream key.")?;
        self.vault.store(&v)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::{artifact_dir, Phase6, StudioState};
    fn make(path: &Path, studio: &StudioState) -> Phase6 {
        Phase6::new(studio.clone(), path.to_owned())
    }
    fn target() -> Value {
        json!({"name":"Test channel","server_url":"rtmps://localhost/live","stream_key":"synthetic-test-key"})
    }
    #[test]
    fn damaged_files_are_untouched_and_copies_survive_relaunch() {
        let app = StudioState::mock().unwrap();
        for bytes in [
            b"{".as_slice(),
            b"null",
            b"",
            br#"{"layout":{},"shortcuts":{},"shortcuts":{}}"#,
            br#"{"layout":{"left_open":"oops"},"shortcuts":{}}"#,
        ] {
            let t = tempfile::tempdir().unwrap();
            let base = artifact_dir(t.path());
            fs::create_dir_all(&base).unwrap();
            fs::write(base.join(PREFERENCES), bytes).unwrap();
            fs::write(base.join(VAULT), bytes).unwrap();
            for _ in 0..2 {
                let state = make(t.path(), &app);
                let status = state.request("storage_status", json!({})).unwrap();
                assert!(state.request("settings", defaults()).is_err());
                assert!(state.request("destination_save", target()).is_err());
                assert!(state
                    .request("destination_remove", json!({"id":"a"}))
                    .is_err());
                assert_eq!(
                    state.request("destinations", json!({})).unwrap()["targets"],
                    json!([])
                );
                for (k, name) in [("settings", PREFERENCES), ("destinations", VAULT)] {
                    assert_eq!(status[k]["file"], name);
                    let copy = base.join(status[k]["backup"].as_str().unwrap());
                    assert_eq!(fs::read(copy).unwrap(), bytes);
                    assert_eq!(fs::read(base.join(name)).unwrap(), bytes);
                }
            }
            assert_eq!(fs::read_dir(&base).unwrap().count(), 4);
        }
        app.shutdown().unwrap();
    }
    #[test]
    fn locked_preferences_do_not_erase_the_vault_or_become_defaults_on_disk() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let base = artifact_dir(t.path());
        fs::create_dir_all(&base).unwrap();
        let app = StudioState::mock().unwrap();
        let mut values = defaults();
        values["appearance"]["accent"] = json!("emerald");
        let owner = make(t.path(), &app);
        owner.request("settings", values.clone()).unwrap();
        owner.request("destination_save", target()).unwrap();
        for (label, file) in [("settings", PREFERENCES), ("destinations", VAULT)] {
            let path = base.join(file);
            let original = fs::read(&path).unwrap();
            let lock = OpenOptions::new()
                .share_mode(0)
                .read(true)
                .open(&path)
                .unwrap();
            let readonly = make(t.path(), &app);
            let health = readonly.request("storage_status", json!({})).unwrap();
            assert_eq!(health[label]["message"], UNREADABLE);
            assert!(health[label]["backup"].is_null());
            drop(lock);
            if file == PREFERENCES {
                assert!(readonly.request("settings", defaults()).is_err());
                assert_eq!(
                    readonly.request("destinations", json!({})).unwrap()["targets"][0]["name"],
                    "Test channel"
                );
            } else {
                assert!(readonly.request("destination_save", target()).is_err());
                assert_eq!(readonly.request("settings", json!({})).unwrap(), values);
            }
            assert_eq!(fs::read(&path).unwrap(), original);
            assert!(make(t.path(), &app)
                .request("storage_status", json!({}))
                .unwrap()[label]
                .is_null());
        }
        app.shutdown().unwrap();
    }
    #[test]
    fn concurrent_edit_keeps_new_values_and_the_last_known_session() {
        let t = tempfile::tempdir().unwrap();
        let base = artifact_dir(t.path());
        let app = StudioState::mock().unwrap();
        let first = make(t.path(), &app);
        first.request("settings", defaults()).unwrap();
        let saved = first.request("destination_save", target()).unwrap();
        let other = make(t.path(), &app);
        let mut settings = defaults();
        settings["layout"]["left"] = json!(300);
        first.request("settings", settings.clone()).unwrap();
        let mut updated = saved["targets"][0].clone();
        updated["name"] = json!("Changed elsewhere");
        updated["stream_key"] = json!("");
        first.request("destination_save", updated.clone()).unwrap();
        let vault = fs::read(base.join(VAULT)).unwrap();
        assert!(other.request("settings", defaults()).is_err());
        assert!(other
            .request("destination_remove", json!({"id":updated["id"]}))
            .is_err());
        assert_eq!(
            other.request("destinations", json!({})).unwrap()["targets"],
            saved["targets"]
        );
        assert_eq!(fs::read(base.join(VAULT)).unwrap(), vault);
        let fresh = make(t.path(), &app);
        assert_eq!(fresh.request("settings", json!({})).unwrap(), settings);
        assert_eq!(
            fresh.request("destinations", json!({})).unwrap()["targets"][0]["name"],
            "Changed elsewhere"
        );
        app.shutdown().unwrap();
    }
    #[test]
    fn missing_file_is_distinct_from_deleted_malformed_and_unmigrated() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let (mut guards, _, _, _) = Guards::load(dir, &[VAULT.to_owned()]);
        assert!(guards.vault.writable().is_err());
        guards.preferences.store(&defaults()).unwrap();
        fs::remove_file(dir.join(PREFERENCES)).unwrap();
        assert!(guards.preferences.store(&defaults()).is_err());
        assert!(!dir.join(PREFERENCES).exists());
        for bytes in [br#"{"destinations":{},"keys":{},"keys":{}}"#.as_slice(),br#"{"destinations":{},"keys":{"orphan":"bad"}}"#,br#"{"destinations":{},"keys":null}"#,br#"{"destinations":{"a":{"id":"a","name":"test","server_url":"rtmps://localhost","enabled":true,"key_present":true}},"keys":{"a":"bad"}}"#]{
            fs::write(dir.join(VAULT),bytes).unwrap();
            let (mut state,_,_,_)=Guards::load(dir,&[]);
            assert!(state.write_destinations(&Destinations::new(),&Secrets::new()).is_err());
            assert_eq!(fs::read(dir.join(VAULT)).unwrap(),bytes);
        }
    }
    #[test]
    fn late_sharing_error_does_not_commit_the_in_memory_change() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let dir = artifact_dir(t.path());
        let app = StudioState::mock().unwrap();
        let state = make(t.path(), &app);
        let old = state.request("destination_save", target()).unwrap();
        let bytes = fs::read(dir.join(VAULT)).unwrap();
        let lock = OpenOptions::new()
            .share_mode(0)
            .read(true)
            .open(dir.join(VAULT))
            .unwrap();
        assert!(state.request("destination_save", target()).is_err());
        drop(lock);
        let now = state.request("destinations", json!({})).unwrap();
        assert_eq!(now["targets"], old["targets"]);
        assert_eq!(fs::read(dir.join(VAULT)).unwrap(), bytes);
        // The file is fine again, so the same session can save and go live.
        assert!(now["unavailable"].is_null());
        // A backup tool shares reading but not replacing.
        let lock = OpenOptions::new()
            .share_mode(1)
            .read(true)
            .open(dir.join(VAULT))
            .unwrap();
        assert!(state.request("destination_save", target()).is_err());
        assert_eq!(fs::read(dir.join(VAULT)).unwrap(), bytes);
        drop(lock);
        let mut two = state.request("destination_save", target()).unwrap();
        assert_eq!(two["targets"].as_array().unwrap().len(), 2);
        // Going live doesn't write, so a locked file can't prevent it.
        let lock = OpenOptions::new()
            .share_mode(0)
            .read(true)
            .open(dir.join(VAULT))
            .unwrap();
        assert!(state
            .request(
                "destination_remove",
                json!({"id":two["targets"][0]["id"].take()})
            )
            .is_err());
        let listed = state.request("destinations", json!({})).unwrap();
        let review: Vec<_> = listed["targets"].as_array().unwrap().iter()
            .map(|d| json!({"id":d["id"],"revision":d["revision"]})).collect();
        let live = state.request("destination_start", json!({"expected":review})).unwrap();
        assert_eq!(live["active"].as_array().unwrap().len(), 2);
        state.request("destination_stop", json!({})).unwrap();
        drop(lock);
        let mut settings = defaults();
        state.request("settings", settings.clone()).unwrap();
        settings["layout"]["left"] = json!(310);
        let path = dir.join(PREFERENCES);
        let mut access = fs::metadata(&path).unwrap().permissions();
        access.set_readonly(true);
        fs::set_permissions(&path, access.clone()).unwrap();
        assert!(state.request("settings", settings.clone()).is_err());
        #[allow(clippy::permissions_set_readonly_false)]
        access.set_readonly(false);
        fs::set_permissions(&path, access).unwrap();
        state.request("settings", settings).unwrap();
        app.shutdown().unwrap();
    }
}
