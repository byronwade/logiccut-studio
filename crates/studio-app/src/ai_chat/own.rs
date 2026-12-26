//! Models used with the person's own key, and programs on this PC that answer with
//! their own sign-in. Keys stay in this process and in a file sealed for this
//! Windows user. Pages only get the last four characters.
use super::{json, vault, Arc, AtomicBool, Duration, Instant, Ordering, Path, PathBuf, Value};
mod company;
mod program;
mod stops;
mod store;
#[cfg(test)]
mod tests;
mod turn;
mod wire;
use company::Company;
use store::{Choice, Pays, Prefs, Record, Row, Secret};
pub use program::goodbye;
pub(crate) use turn::turn;

/// Only the main window may spend a person's own key.
pub(crate) const MAIN_ONLY: &str = "Use models with your own key in the main Studio window.";
const OFF: &str = "Network actions are off in verification mode.";
const PREFIX: &str = "own:";
const BAD_KEY: &str = "That does not look like a key. Copy the whole key and paste it again.";
const ADDRESS: &str =
    "Use a web address that starts with https, or http://127.0.0.1 for a model on this PC.";

const NOT_RUNNING: &str = "Ollama is not running. Open it, then try again.";

/// True for a model that needs the person's own key or address.
pub(crate) fn named(model: &Value) -> bool {
    model
        .as_str()
        .is_some_and(|m| m.trim_start().starts_with(PREFIX))
}
fn model_id(company: Company, id: &str) -> String {
    format!("{PREFIX}{}:{id}", company.id())
}
/// The company's own id can contain more colons.
fn split_id(id: &str) -> Option<(Company, &str)> {
    let (company, id) = id.trim().strip_prefix(PREFIX)?.split_once(':')?;
    Some((Company::named(company)?, id)).filter(|(_, id)| !id.is_empty())
}

/// Where the files are. Tests also say where their stand-in servers are.
#[derive(Clone)]
struct Place {
    home: PathBuf,
    #[cfg(test)]
    stand_in: String,
}
impl Place {
    #[cfg(not(test))]
    fn here() -> Result<Self, String> {
        Ok(Self {
            home: super::isolated_home()?,
        })
    }
    #[cfg(test)]
    fn here() -> Result<Self, String> {
        tests::PLACE
            .with(|p| p.borrow().clone())
            .ok_or_else(|| vault::DENIED.into())
    }
    /// The one address this company's key may go to. None for the person's own.
    #[cfg(not(test))]
    fn fixed(&self, company: Company) -> Option<String> {
        company.base().map(str::to_owned)
    }
    #[cfg(test)]
    fn fixed(&self, company: Company) -> Option<String> {
        company
            .base()
            .map(|_| format!("{}/{}", self.stand_in, company.id()))
    }
    /// Whether the saved key belongs to the place it would be sent to now.
    fn bound(&self, row: &Row) -> bool {
        self.fixed(row.company).is_none_or(|base| base == row.address)
    }
}
pub(crate) fn network_off() -> bool {
    std::env::args().any(|a| a == "--verify-ui" || a == "--serve-ui")
}
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
/// An address is one origin and one path. Anything else in it is refused.
fn address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 300
        || text.contains(['?', '#', '@', '\\'])
        || !text.chars().all(|c| c.is_ascii_graphic())
    {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    let local = match url.host()? {
        url::Host::Ipv4(ip) => ip == std::net::Ipv4Addr::LOCALHOST,
        url::Host::Ipv6(ip) => ip == std::net::Ipv6Addr::LOCALHOST,
        url::Host::Domain(_) => false,
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && local) {
        return None;
    }
    let path = url.path().trim_end_matches('/');
    Some(format!("{}{path}", url.origin().ascii_serialization()))
}
fn without_scheme(address: &str) -> &str {
    address.split_once("://").map_or(address, |(_, rest)| rest)
}
/// The words for this company in a sentence.
fn spoken(company: Company, address: &str) -> String {
    match company {
        Company::Custom => without_scheme(address)
            .split('/')
            .next()
            .unwrap_or("")
            .to_owned(),
        _ => company.name().to_owned(),
    }
}

/// Runs one page request. An error means that the request itself was wrong or
/// the saved choices are damaged. Everything else is `problem` in the answer.
fn request(
    place: &Place,
    chatgpt: &dyn Fn() -> Value,
    op: &str,
    mut args: Value,
) -> Result<Value, String> {
    // The key must not stay in a value that could be written anywhere.
    let secret = match args.get_mut("secret").map(Value::take) {
        Some(Value::String(s)) => Secret::new(s),
        _ => Secret::new(String::new()),
    };
    let company = Company::named(args["provider"].as_str().unwrap_or(""))
        .ok_or_else(|| "Choose a company from the list.".to_string());
    let done = match op {
        "list" => Ok(()),
        "prefs" => return change_prefs(place, chatgpt, &args),
        "key_set" => company.and_then(|c| key_set(place, c, secret, &args)),
        "key_check" => company.and_then(|c| key_check(place, c)),
        "key_remove" => company.and_then(|c| key_remove(place, c)),
        "notice_read" => company.and_then(|c| notice_read(place, c, &args)),
        "notice_again" => notice_again(place),
        _ => return Err("Unknown model action.".into()),
    };
    snapshot(place, &chatgpt(), done.err())
}
fn key_set(place: &Place, company: Company, secret: Secret, args: &Value) -> Result<(), String> {
    use wire::Cause::*;
    let here = company.is_here();
    // These ask for none, so none is kept, whatever the page sent.
    let secret = if here { Secret::new(String::new()) } else { secret };
    if !secret.valid() || secret.is_empty() && !here && company != Company::Custom {
        return Err(BAD_KEY.into());
    }
    let address = match place.fixed(company) {
        Some(base) => base,
        None => address(args["address"].as_str().unwrap_or("")).ok_or(ADDRESS)?,
    };
    if network_off() {
        return Err(OFF.into());
    }
    let ticket = store::edit(&place.home).start(company);
    let row = Row {
        company,
        address,
        secret,
    };
    let name = spoken(company, &row.address);
    let own = company == Company::Custom;
    let mut pays = Pays::Unknown;
    let (state, models) = match company::list(&row) {
        Ok(found) => {
            pays = found.pays;
            (found.state, Some(found.models))
        }
        Err(cause) if company == Company::ClaudeCode => return Err(program::sentence(cause)),
        Err(_) if here => return Err(NOT_RUNNING.into()),
        Err(Refused | NotAllowed) if row.secret.is_empty() => {
            return Err(format!("{name} asks for a key. Nothing was saved."))
        }
        Err(Refused | NotAllowed) => {
            return Err(format!("{name} did not accept this key. It was not saved."))
        }
        Err(NoCredit) => ("no_credit", None),
        Err(Moved) if own => {
            return Err(
                "This address points to another one. Use the final address. Nothing was saved."
                    .into(),
            )
        }
        Err(Gone | Format | Rejected | Declined | TooLong) if own => {
            return Err("No list of models was found at this address. Check it, for example that it ends with /v1. Nothing was saved.".into())
        }
        Err(_) => ("unchecked", None),
    };
    let mut edit = store::edit(&place.home);
    // Removed or replaced while this one was being checked.
    if !edit.current(company, ticket) {
        return Ok(());
    }
    let mut prefs = edit.prefs()?;
    // A file that Windows cannot open any more starts again with this key.
    let mut rows = edit.keys()?.unwrap_or_else(|| prefs.lose_keys());
    let old = prefs.companies.get(company.id());
    if old.is_some_and(|r| r.address != row.address) {
        prefs.forget(company);
    }
    rows.retain(|r| r.company != company);
    let record = prefs.companies.entry(company.id().into()).or_default();
    record.address = row.address.clone();
    record.lost = false;
    record.settle(company, state, models);
    record.paid_by(pays);
    prefs.suggest(company);
    rows.push(row);
    edit.save_keys(&rows)?;
    edit.save_prefs(&prefs)
}
/// How many models Ollama has on this PC, or None when it does not answer. For the
/// list of what is here, before anybody has added it.
pub(crate) fn ollama_models() -> Option<usize> {
    let place = Place::here().ok()?;
    let address = place.fixed(Company::Ollama)?;
    if network_off() {
        return None;
    }
    let row = Row { company: Company::Ollama, address, secret: Secret::new(String::new()) };
    company::list(&row).ok().map(|found| found.models.len())
}
fn key_check(place: &Place, company: Company) -> Result<(), String> {
    use wire::Cause::*;
    let row = store::edit(&place.home)
        .row(company)?
        .filter(|r| place.bound(r))
        .ok_or_else(|| turn::no_key(company))?;
    if network_off() {
        return Err(OFF.into());
    }
    match company::list(&row) {
        Ok(found) => settle(place, &row, Some(found.state), Some(found.models), Some(found.pays)),
        Err(cause) if company == Company::ClaudeCode => match cause.state() {
            Some(state) => settle(place, &row, Some(state), None, None),
            None => Err(program::sentence(cause)),
        },
        Err(Refused | NotAllowed) => settle(place, &row, Some("refused"), None, None),
        Err(NoCredit) => settle(place, &row, Some("no_credit"), None, None),
        Err(Busy) => Err(Busy.sentence(&spoken(company, &row.address))),
        Err(_) => settle(place, &row, Some("offline"), None, None),
    }
}
/// Writes down how a request went, unless the key has changed since. Who pays is only
/// written when the person looks, because the notice has to say it before a message.
fn settle(
    place: &Place,
    row: &Row,
    state: Option<&str>,
    models: Option<Vec<store::Model>>,
    pays: Option<Pays>,
) -> Result<(), String> {
    let mut edit = store::edit(&place.home);
    if !edit.row(row.company)?.is_some_and(|now| now.same(row)) {
        return Ok(());
    }
    let mut prefs = edit.prefs()?;
    let record = prefs
        .companies
        .entry(row.company.id().into())
        .or_default();
    let state = state.map_or_else(|| record.state.clone(), str::to_owned);
    let same = record.state == state && models.as_ref().is_none_or(|m| *m == record.models);
    if pays.is_none() && same && record.address == row.address {
        return Ok(());
    }
    record.address = row.address.clone();
    record.settle(row.company, &state, models);
    if let Some(pays) = pays {
        record.paid_by(pays);
    }
    prefs.suggest(row.company);
    edit.save_prefs(&prefs)
}
fn key_remove(place: &Place, company: Company) -> Result<(), String> {
    let mut edit = store::edit(&place.home);
    edit.start(company);
    let mut prefs = edit.prefs()?;
    // A file that cannot be opened goes as a whole. Left behind, a removed key
    // could work again later.
    let mut rows = edit.keys()?.unwrap_or_else(|| prefs.lose_keys());
    rows.retain(|r| r.company != company);
    edit.save_keys(&rows)?;
    prefs.forget(company);
    edit.save_prefs(&prefs)
}
/// For a program the page says which plan the person has read about, because only the
/// program knows who pays, and that can change while the notice is open.
fn notice_read(place: &Place, company: Company, args: &Value) -> Result<(), String> {
    let mut edit = store::edit(&place.home);
    let row = edit.row(company)?.ok_or_else(|| turn::no_key(company))?;
    let mut prefs = edit.prefs()?;
    let record = prefs.companies.entry(company.id().into()).or_default();
    if company == Company::ClaudeCode && record.plan() != args["plan"].as_str() {
        return Err(program::sentence(wire::Cause::Payer));
    }
    record.address = row.address.clone();
    record.notice = crate::phase6::NOTICE_VERSION;
    edit.save_prefs(&prefs)
}
/// Settings, Privacy: every company's notice comes once more before a message.
fn notice_again(place: &Place) -> Result<(), String> {
    let edit = &mut store::edit(&place.home);
    let mut prefs = edit.prefs()?;
    for record in prefs.companies.values_mut() {
        record.notice = 0;
    }
    edit.save_prefs(&prefs)
}
fn change_prefs(place: &Place, chatgpt: &dyn Fn() -> Value, args: &Value) -> Result<Value, String> {
    let account = chatgpt();
    let result = {
        let mut edit = store::edit(&place.home);
        let mut prefs = edit.prefs()?;
        apply_prefs(&mut prefs, &account, args).and_then(|()| edit.save_prefs(&prefs))
    };
    snapshot(place, &account, result.err())
}
fn apply_prefs(prefs: &mut Prefs, account: &Value, args: &Value) -> Result<(), String> {
    const UNREADABLE: &str = "Studio could not read that choice. Nothing was changed.";
    const GONE: &str = "That model is not in your list any more. Choose another.";
    let flags = |name: &str| -> Result<Vec<(String, bool)>, String> {
        let Some(v) = args.get(name).filter(|v| !v.is_null()) else {
            return Ok(vec![]);
        };
        let map = v
            .as_object()
            .filter(|m| m.len() <= 1000)
            .ok_or(UNREADABLE)?;
        map.iter()
            .map(|(id, on)| {
                let on = on.as_bool().ok_or(UNREADABLE)?;
                if prefs.levels(account, id).is_none() {
                    return Err(GONE.into());
                }
                Ok((id.clone(), on))
            })
            .collect()
    };
    let (on, favorite) = (flags("on")?, flags("favorite")?);
    let choice = match args.get("default").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(if let Some(stop) = v["stop"].as_str() {
            Choice::Stop {
                stop: stops::slot(stop).ok_or(UNREADABLE)?.into(),
            }
        } else {
            let model = v["model"].as_str().ok_or(UNREADABLE)?;
            let levels = prefs.levels(account, model).ok_or(GONE)?;
            let effort = v["effort"].as_str().map(str::to_owned);
            if effort.as_ref().is_some_and(|e| !levels.contains(e)) {
                return Err("That model has no such thinking level. Nothing was changed.".into());
            }
            Choice::Model {
                model: model.into(),
                effort,
            }
        }),
    };
    for (id, on) in on {
        if !on && matches!(&prefs.default, Some(Choice::Model { model, .. }) if *model == id) {
            prefs.default = None;
        }
        prefs.on.insert(id, on);
    }
    for (id, on) in favorite {
        if on {
            prefs.favorite.insert(id);
        } else {
            prefs.favorite.remove(&id);
        }
    }
    if let Some(choice) = choice {
        if let Choice::Model { model, .. } = &choice {
            prefs.on.insert(model.clone(), true);
        }
        prefs.default = Some(choice);
    }
    Ok(())
}
/// OpenAI's pages call "low" Light, and so does the ChatGPT list.
fn level_name(id: &str) -> String {
    match id {
        "low" => "Light".into(),
        "xhigh" => "Extra high".into(),
        other => {
            let mut letters = other.chars();
            letters.next().map_or_else(String::new, |c| {
                c.to_uppercase().chain(letters).collect()
            })
        }
    }
}
fn snapshot(place: &Place, account: &Value, problem: Option<String>) -> Result<Value, String> {
    let (prefs, keys) = {
        let edit = store::edit(&place.home);
        (edit.prefs()?, edit.keys().ok().flatten())
    };
    let connected = account["connected"] == true;
    let mut models = vec![];
    let plan = account["model_list"].as_array().into_iter().flatten();
    for row in plan.filter(|_| connected) {
        let Some(id) = row["id"].as_str() else {
            continue;
        };
        let mut row = row.clone();
        let thinks = row["levels"].as_array().is_some_and(|l| !l.is_empty());
        row["provider"] = json!("chatgpt");
        row["source"] = json!("plan");
        row["abilities"] = json!({"thinking":thinks,"format":"guaranteed"});
        row["on"] = json!(prefs.on.get(id).copied().unwrap_or(true));
        row["favorite"] = json!(prefs.favorite.contains(id));
        models.push(row);
    }
    let mut providers = vec![];
    for company in Company::ALL {
        let row = keys.iter().flatten().find(|r| r.company == company && place.bound(r));
        let known = prefs.companies.get(company.id());
        // A record without a readable key file had a key before.
        let state = match (row, known) {
            (None, Some(r)) if keys.is_none() || r.lost => "locked",
            (None, _) => "empty",
            (Some(row), Some(r)) if r.address == row.address => r.state.as_str(),
            _ => "unchecked",
        };
        let blank = Record::default();
        let record = known
            .filter(|r| row.is_none_or(|row| r.address == row.address))
            .unwrap_or(&blank);
        let address = row.map_or(record.address.as_str(), |r| r.address.as_str());
        let own = company == Company::Custom && state != "empty";
        let here = company == Company::Ollama;
        let program = company == Company::ClaudeCode;
        let name = if own { spoken(company, address) } else { company.name().into() };
        let has_key = row.is_some_and(|r| !r.secret.is_empty());
        let message = match state {
            // It has signed somebody in. Whether it answers, only a message can tell.
            "works" if program => match record.plan() {
                Some(plan) => format!("Signed in with your {plan} plan"),
                None => "Uses the sign-in or key it is set up with".into(),
            },
            "empty" if program => "Not added yet".into(),
            "offline" if program => "Could not reach its service".into(),
            "no_credit" if program => "No credit left, or on hold".into(),
            "signed_out" => format!("Not signed in to {name}"),
            "missing" => format!("{name} is not on this PC any more"),
            "old" => format!("{name} needs an update"),
            "payer" => "Uses another plan or key than before".into(),
            "managed" => "Managed by your organization, so Studio cannot use it".into(),
            "works" if here => "Running on this PC".into(),
            "offline" if here => "Ollama is not running".into(),
            "empty" if here => "Not added yet".into(),
            "works" if has_key => "Key works".into(),
            "works" => "Address works".into(),
            "refused" => format!("{name} did not accept this key"),
            "offline" if has_key => format!("Could not reach {name}. Your key is still saved."),
            "offline" => format!("Could not reach {name}. The address is still saved."),
            "no_credit" => "No credit left, or limit reached".into(),
            "locked" if company.is_here() => "Windows could not open what Studio saved".into(),
            "locked" => store::LOCKED.to_owned(),
            "empty" => "No key yet".into(),
            _ => "Saved, not checked yet".into(),
        };
        providers.push(json!({"id":company.id(),"name":company.name(),"state":state,
            "message":message,"has_key":has_key,"last4":row.and_then(|r|r.secret.last4()),
            "host":own.then(||without_scheme(address)),"local":(own||here)&&address.starts_with("http://"),
            "notice_due":row.is_none_or(|r|!record.told(&r.address)),
            "plan":record.plan(),
            "checked_at":record.checked_at}));
        if state == "empty" {
            continue;
        }
        let blocked = match state {
            "refused" => Some(format!("{name} did not accept this key.")),
            "locked" => Some(store::locked(company)),
            _ => None,
        };
        for m in &record.models {
            let id = model_id(company, &m.id);
            let levels: Vec<_> = m
                .levels
                .iter()
                .map(|l| json!({"id":l,"name":level_name(l),"description":""}))
                .collect();
            models.push(json!({"id":id,"provider":company.id(),"name":m.name,
                "description":m.description,"levels":levels,"default_level":m.default_level,
                "abilities":{"thinking":!m.levels.is_empty(),"format":m.format},
                "source":company.source(),"on":prefs.on.get(&id).copied().unwrap_or(company.is_here()),
                "favorite":prefs.favorite.contains(&id),
                "available":blocked.is_none(),"notice":blocked}));
        }
    }
    let stops = if connected { stops::make(account) } else { vec![] };
    let mut default = match &prefs.default {
        Some(Choice::Model { model, effort }) if connected || model.starts_with(PREFIX) => {
            json!({"stop":null,"model":model,"effort":effort})
        }
        Some(Choice::Stop { stop }) => stops::nearest(&stops, stop),
        _ => stops::nearest(&stops, "balanced"),
    };
    // Whoever has only a key or Ollama can write at once. A ChatGPT sign-in that ran
    // out is no reason to move new chats to a key: that would cost money unasked.
    if default.is_null() && !connected && account["needs_refresh"] != true && account["storage"] != "unavailable" {
        if let Some(m) = models.iter().find(|m| m["on"] == true && m["available"] == true) {
            default = json!({"stop":null,"model":m["id"],"effort":m["default_level"]});
        }
    }
    let codex = account.get("codex").cloned();
    Ok(json!({"stops":stops,"default":default,
        "chatgpt":{"connected":connected,
            "models_from":account["models_from"].as_str().unwrap_or("starting"),
            "codex":codex.unwrap_or_else(||json!({"status":"unchecked"}))},
        "providers":providers,"models":models,"problem":problem}))
}
/// Not part of `Phase6::request`, so the local control server never gets here.
#[tauri::command]
pub async fn studio_models(
    window: tauri::Window,
    op: String,
    args: Option<Value>,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("Change models in the main window.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let account = || super::subscription(&super::auth_path());
        request(
            &Place::here()?,
            &account,
            &op,
            args.unwrap_or_else(|| json!({})),
        )
    })
    .await
    .map_err(|_| "Studio could not finish that. Try again.".to_string())?
}
