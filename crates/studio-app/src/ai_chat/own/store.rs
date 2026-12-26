//! Two files in the account folder: the keys, sealed for this Windows user, and
//! the choices, which hold nothing secret.
use super::{company::Company, vault, Path, PathBuf};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};

pub(super) const KEYS: &str = "model-keys.dpapi";
pub(super) const PREFS: &str = "model-prefs.json";
pub(super) const LOCKED: &str = "Windows could not open your saved keys. Add them again.";
/// What is used without a key is in the same file.
pub(super) fn locked(company: Company) -> String {
    match company.is_here() {
        true => format!("Windows could not open what Studio saved. Turn on {} again in Settings.", company.name()),
        false => LOCKED.into(),
    }
}
const MAGIC: &[u8] = b"LC-KEYS-1\0";
const HELD: &str = "Studio could not use the file with your keys. Close other programs that may use it, then try again.";
const MAX_PREFS: u64 = 8 * 1024 * 1024;

fn wipe(bytes: &mut [u8]) {
    for b in bytes {
        // SAFETY: `b` is a valid, exclusive reference.
        unsafe { std::ptr::write_volatile(b, 0) }
    }
}
struct Wiped(Vec<u8>);
impl Drop for Wiped {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
/// Has no Debug and no Serialize on purpose.
#[derive(Clone)]
pub(super) struct Secret(Vec<u8>);
impl Secret {
    pub fn new(text: String) -> Self {
        let text = Wiped(text.into_bytes());
        Self(text.0.trim_ascii().to_vec())
    }
    pub fn valid(&self) -> bool {
        self.0.len() <= 512 && self.0.iter().all(u8::is_ascii_graphic)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn expose(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("")
    }
    /// A short key would be given away by its end.
    pub fn last4(&self) -> Option<&str> {
        let text = self.expose();
        (text.len() >= 12).then(|| &text[text.len() - 4..])
    }
    pub fn is_in(&self, text: &str) -> bool {
        !self.is_empty() && text.contains(self.expose())
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
/// One key and the only address it may be sent to.
#[derive(Clone)]
pub(super) struct Row {
    pub company: Company,
    pub address: String,
    pub secret: Secret,
}
impl Row {
    pub fn same(&self, other: &Row) -> bool {
        self.company == other.company
            && self.address == other.address
            && crate::security::token_equal(self.secret.expose(), other.secret.expose())
    }
}
#[derive(Serialize)]
struct Sealed<'a> {
    provider: &'a str,
    address: &'a str,
    secret: &'a str,
}
#[derive(Deserialize)]
struct Unsealed {
    provider: String,
    address: String,
    secret: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Model {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub levels: Vec<String>,
    #[serde(default)]
    pub default_level: Option<String>,
    /// guaranteed, requested or unknown.
    pub format: String,
    /// The most the model may write, thinking included. Only Anthropic needs it.
    #[serde(default)]
    pub most: Option<u64>,
}
/// Who pays for a message through a program that has its own sign-in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum Pays {
    #[default]
    Unknown,
    /// The person's plan, with its name.
    Plan(String),
    /// A key, or a company that is not the program's own.
    Other,
}
/// What is known about one company's key. Never the key itself.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Record {
    pub address: String,
    pub state: String,
    pub checked_at: Option<String>,
    pub models: Vec<Model>,
    /// The version of the "what is sent" notice that was read. 0 is none.
    pub notice: u64,
    /// This server refused the answer format, so it goes into the instructions.
    pub plain: bool,
    pub pays: Pays,
    /// Its key was in a file that Windows could not open and that is gone by now.
    pub lost: bool,
}
impl Record {
    pub fn settle(&mut self, company: Company, state: &str, models: Option<Vec<Model>>) {
        self.state = state.into();
        self.checked_at = (state != "unchecked").then(super::now);
        // An empty list is no reason to forget the one from before. Ollama's list is
        // what is on this disk, so there it is the truth.
        if let Some(models) = models.filter(|m| !m.is_empty() || company.is_here()) {
            self.models = models;
        }
    }
    /// The notice says who pays, so it comes again when that has changed.
    pub fn paid_by(&mut self, pays: Pays) {
        if self.pays != pays {
            self.notice = 0;
        }
        self.pays = pays;
    }
    pub fn plan(&self) -> Option<&str> {
        match &self.pays {
            Pays::Plan(name) => Some(name),
            _ => None,
        }
    }
    pub fn told(&self, address: &str) -> bool {
        self.address == address && self.notice >= crate::phase6::NOTICE_VERSION
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Choice {
    Stop { stop: String },
    Model { model: String, effort: Option<String> },
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Prefs {
    pub on: BTreeMap<String, bool>,
    pub favorite: BTreeSet<String>,
    pub default: Option<Choice>,
    pub companies: BTreeMap<String, Record>,
}
impl Prefs {
    /// The levels of a listed model, or None when it is not listed.
    pub fn levels(&self, account: &serde_json::Value, id: &str) -> Option<Vec<String>> {
        if let Some((company, own)) = super::split_id(id) {
            let models = &self.companies.get(company.id())?.models;
            return models.iter().find(|m| m.id == own).map(|m| m.levels.clone());
        }
        let row = account["model_list"]
            .as_array()?
            .iter()
            .find(|m| m["id"] == id)?;
        let levels = row["levels"].as_array().into_iter().flatten();
        Some(
            levels
                .filter_map(|l| l["id"].as_str().map(str::to_owned))
                .collect(),
        )
    }
    /// The file with the keys goes, because Windows cannot open it. Whoever was in it is
    /// still in the list, until it is added again or removed.
    pub fn lose_keys(&mut self) -> Vec<Row> {
        for record in self.companies.values_mut() {
            record.lost = true;
        }
        vec![]
    }
    pub fn forget(&mut self, company: Company) {
        let prefix = super::model_id(company, "");
        self.companies.remove(company.id());
        self.on.retain(|id, _| !id.starts_with(&prefix));
        self.favorite.retain(|id| !id.starts_with(&prefix));
        if matches!(&self.default, Some(Choice::Model { model, .. }) if model.starts_with(&prefix)) {
            self.default = None;
        }
    }
    /// Turns a few models on after the first answer. A choice made since stays.
    pub fn suggest(&mut self, company: Company) {
        let prefix = super::model_id(company, "");
        // OpenRouter has hundreds. What is in Ollama, the person has put there.
        if company.is_here() || company == Company::OpenRouter || self.on.keys().any(|id| id.starts_with(&prefix)) {
            return;
        }
        let Some(record) = self.companies.get(company.id()) else {
            return;
        };
        let mut ids: Vec<String> = vec![];
        for id in company.suggested() {
            if record.models.iter().any(|m| m.id == *id) {
                ids.push((*id).into());
            }
        }
        if ids.is_empty() {
            ids.extend(record.models.first().map(|m| m.id.clone()));
        }
        for id in ids {
            self.on.insert(super::model_id(company, &id), true);
        }
    }
}

type Tickets = BTreeMap<(PathBuf, &'static str), u64>;
static EDIT: Mutex<Tickets> = Mutex::new(BTreeMap::new());
/// Holds the one lock for both files. Never keep it during a network request.
pub(super) struct Edit {
    tickets: MutexGuard<'static, Tickets>,
    home: PathBuf,
}
pub(super) fn edit(home: &Path) -> Edit {
    Edit {
        tickets: EDIT.lock().unwrap_or_else(|e| e.into_inner()),
        home: home.into(),
    }
}
impl Edit {
    /// A later change to the same company makes an earlier slow one void.
    pub fn start(&mut self, company: Company) -> u64 {
        let n = self
            .tickets
            .entry((self.home.clone(), company.id()))
            .or_default();
        *n += 1;
        *n
    }
    pub fn current(&self, company: Company, ticket: u64) -> bool {
        self.tickets.get(&(self.home.clone(), company.id())) == Some(&ticket)
    }
    /// None when Windows cannot open the file for this person any more.
    pub fn keys(&self) -> Result<Option<Vec<Row>>, String> {
        let path = self.home.join(KEYS);
        if !path.try_exists().map_err(|_| HELD)? {
            return Ok(Some(vec![]));
        }
        Ok(unseal(&vault::read(&path).map_err(|_| HELD)?))
    }
    pub fn row(&self, company: Company) -> Result<Option<Row>, String> {
        let rows = self.keys()?.ok_or_else(|| locked(company))?;
        let row = rows.into_iter().find(|r| r.company == company);
        let lost = || self.prefs().is_ok_and(|p| p.companies.get(company.id()).is_some_and(|r| r.lost));
        if row.is_none() && lost() {
            return Err(locked(company));
        }
        Ok(row)
    }
    pub fn save_keys(&mut self, rows: &[Row]) -> Result<(), String> {
        let path = self.home.join(KEYS);
        if rows.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(HELD.into()),
                _ => Ok(()),
            };
        }
        let list: Vec<_> = rows
            .iter()
            .map(|r| Sealed {
                provider: r.company.id(),
                address: &r.address,
                secret: r.secret.expose(),
            })
            .collect();
        // Large enough from the start: growing would leave copies behind.
        let mut plain = Wiped(Vec::with_capacity(16 * 1024));
        serde_json::to_writer(&mut plain.0, &list).map_err(|_| HELD)?;
        let mut sealed = MAGIC.to_vec();
        sealed.extend(vault::crypt(&plain.0, true).map_err(|_| HELD)?);
        let back = Wiped(vault::crypt(&sealed[MAGIC.len()..], false).map_err(|_| HELD)?);
        if back.0 != plain.0 {
            return Err(HELD.into());
        }
        vault::write(&path, &sealed).map_err(|_| HELD.into())
    }
    pub fn prefs(&self) -> Result<Prefs, String> {
        let path = self.home.join(PREFS);
        let damaged = || {
            format!(
                "Studio could not read your model choices. Delete {} and try again. Your keys are in another file and stay.",
                path.display()
            )
        };
        let about = match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Prefs::default()),
            other => other.map_err(|_| damaged())?,
        };
        if !about.is_file() || about.is_symlink() || about.len() > MAX_PREFS {
            return Err(damaged());
        }
        let bytes = std::fs::read(&path).map_err(|_| damaged())?;
        serde_json::from_slice(&bytes).map_err(|_| damaged())
    }
    pub fn save_prefs(&mut self, prefs: &Prefs) -> Result<(), String> {
        const FAILED: &str = "Studio could not save your model choices. Check that the disk has space, then try again.";
        let bytes = serde_json::to_vec(prefs).map_err(|_| FAILED)?;
        crate::productions::atomic(&self.home.join(PREFS), &bytes).map_err(|_| FAILED.into())
    }
}
fn unseal(data: &[u8]) -> Option<Vec<Row>> {
    let plain = Wiped(vault::crypt(data.strip_prefix(MAGIC)?, false).ok()?);
    let rows: Vec<Unsealed> = serde_json::from_slice(&plain.0).ok()?;
    rows.into_iter()
        .map(|r| {
            let secret = Secret::new(r.secret);
            Some(Row {
                company: Company::named(&r.provider)?,
                address: r.address,
                secret,
            })
        })
        .collect()
}
