//! What the account can use, and which model and thinking level a turn gets.
//! Names, levels and defaults come from the account's own model/list answer.
use super::{locate::Runtime, thread::CHAT, Code, Problem, Rpc};
use semver::Version;
use serde_json::{json, Value};

/// New chats use this when the account has it and the installed Codex can run it.
const PREFERRED: &str = "gpt-6.3-astra";
/// The oldest Codex for a ChatGPT sign-in. model/list does not say this. Source,
/// read December 24, 2026: help.openai.com/en/articles/20001275-agentic-tools-in-chatgpt
/// and, for Terra, learn.chatgpt.com/docs/models. Every model needs CHAT.oldest, too.
const NEEDS: &[(&str, Version)] = &[
    (PREFERRED, Version::new(0, 177, 1)),
    ("gpt-6.2-astra", Version::new(0, 166, 0)),
    ("gpt-6.2-sol", Version::new(0, 166, 0)),
    ("gpt-6.1-terra", Version::new(0, 159, 0)),
];
/// Shown only until the account answers for the first time. Never used for a turn.
const STARTING: &[(&str, &str)] = &[
    (PREFERRED, "medium"),
    ("gpt-6.2-astra", "low"),
    ("gpt-6.2-sol", "low"),
    ("gpt-6.1-sol", "low"),
];
/// These start helper agents or keep working for hours. A Studio reply is one
/// bounded answer, and a helper's messages would be mistaken for it.
const NOT_FOR_CHAT: &[&str] = &["ultra", "persistent"];
pub(super) const NONE: &str = "Your ChatGPT account has no model that Studio can use right now. Check your plan on chatgpt.com, then try again.";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Model {
    pub id: String,
    pub name: String,
    pub about: String,
    /// Each level and what the account says about it.
    pub levels: Vec<(String, String)>,
    pub level: Option<String>,
    pub account_default: bool,
}
/// The model and level of one turn, and what to tell the person about them.
#[derive(Clone, Debug)]
pub(super) struct Used {
    pub id: String,
    pub name: String,
    pub effort: Option<String>,
    pub notice: Option<String>,
}
impl Used {
    pub fn json(&self) -> Value {
        json!({"id":self.id,"name":self.name,"effort":self.effort,
            "effort_name":self.effort.as_deref().map(level_name),"notice":self.notice,"provider":"chatgpt","source":"plan"})
    }
}

fn is_word(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_./:".contains(&c))
}
fn word(v: &Value) -> Option<String> {
    v.as_str().filter(|s| is_word(s)).map(str::to_owned)
}
fn line(v: &Value, max: usize) -> String {
    let text = v.as_str().unwrap_or("").chars();
    let text: String = text.filter(|c| !c.is_control()).take(max).collect();
    text.trim().to_owned()
}
fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(letters).collect()
    })
}
/// "GPT-6.3-Astra" reads "GPT-6.3 Astra", the way OpenAI writes it.
fn readable(name: &str) -> String {
    name.strip_prefix("GPT-").map_or_else(
        || name.to_owned(),
        |rest| format!("GPT-{}", rest.replace('-', " ")),
    )
}
/// A name for a model that no list describes any more.
fn name_of(id: &str) -> String {
    match id.strip_prefix("gpt-") {
        Some(rest) => {
            let words: Vec<_> = rest.split('-').map(capital).collect();
            format!("GPT-{}", words.join(" "))
        }
        None => id.to_owned(),
    }
}
/// OpenAI's pages call "low" Light.
fn level_name(id: &str) -> String {
    match id {
        "low" => "Light".into(),
        "xhigh" => "Extra high".into(),
        other => capital(other),
    }
}
fn parse(data: &Value, into: &mut Vec<Model>) {
    let rows = data.as_array().into_iter().flatten();
    for m in rows.filter(|m| m["hidden"] != true) {
        let Some(id) = word(&m["model"]) else {
            continue;
        };
        if into.len() >= 100 || into.iter().any(|old| old.id == id) {
            continue;
        }
        let levels: Vec<_> = m["supportedReasoningEfforts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| Some((word(&e["reasoningEffort"])?, line(&e["description"], 200))))
            .filter(|(e, _)| !NOT_FOR_CHAT.contains(&e.as_str()))
            .take(12)
            .collect();
        let has = |want: &str| levels.iter().any(|(e, _)| e == want).then(|| want.to_owned());
        let level = m["defaultReasoningEffort"]
            .as_str()
            .and_then(has)
            .or_else(|| has("medium"))
            .or_else(|| levels.first().map(|(e, _)| e.clone()));
        let name = line(&m["displayName"], 60);
        into.push(Model {
            name: if name.is_empty() {
                name_of(&id)
            } else {
                readable(&name)
            },
            about: line(&m["description"], 240),
            level,
            levels,
            account_default: m["isDefault"] == true,
            id,
        });
    }
}
pub(super) fn read(rpc: &mut Rpc) -> Result<Vec<Model>, String> {
    let mut models = vec![];
    let mut params = json!({"limit":100,"includeHidden":false});
    for page in 0..5 {
        let answer = rpc.call(20 + page, "model/list", params.clone())?;
        parse(&answer["data"], &mut models);
        if !answer["nextCursor"].is_string() {
            break;
        }
        params["cursor"] = answer["nextCursor"].clone();
    }
    if models.is_empty() {
        return Err(NONE.into());
    }
    Ok(models)
}
pub(super) fn starting() -> Vec<Model> {
    let levels = ["low", "medium", "high", "xhigh", "max"].map(|e| (e.to_owned(), String::new()));
    STARTING
        .iter()
        .map(|(id, level)| Model {
            id: (*id).into(),
            name: name_of(id),
            about: String::new(),
            levels: levels.to_vec(),
            level: Some((*level).into()),
            account_default: false,
        })
        .collect()
}
/// The version Codex would have to be, if this one is too old for the model.
fn needs(id: &str, version: Option<&Version>) -> Option<&'static Version> {
    let v = version?;
    // Codex leaves "-alpha.6" out when it tells the service its version.
    let whole = Version::new(v.major, v.minor, v.patch);
    let own = NEEDS.iter().find(|(m, _)| *m == id).map(|(_, least)| least);
    let least = own.map_or(CHAT.oldest, |own| own.max(CHAT.oldest));
    (whole < *least).then_some(least)
}
fn default<'a>(models: &'a [Model], version: Option<&Version>) -> Option<&'a Model> {
    let usable = || models.iter().filter(|m| needs(&m.id, version).is_none());
    usable()
        .find(|m| m.id == PREFERRED)
        .or_else(|| usable().find(|m| m.account_default))
        .or_else(|| usable().next())
}
/// The command is the last line, so copying it never takes other words along.
pub(super) fn too_old(name: &str, least: Option<&Version>, codex: &Runtime, now: &str) -> String {
    let least = least.map_or_else(String::new, |v| format!(": version {v} or later"));
    format!(
        "Studio needs a newer Codex for {name}{least}. This PC has {}.{now} To update it, run this in PowerShell, then try again:\n{}",
        codex.version, codex.update
    )
}
/// A choice that has gone is never an error. The default takes over and says so.
pub(super) fn resolve(
    models: &[Model],
    codex: &Runtime,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<Used, Problem> {
    let version = Some(&codex.version);
    let asked = model.map(str::trim).filter(|id| !id.is_empty());
    let listed = asked.and_then(|id| models.iter().find(|m| m.id == id));
    let old = asked.and_then(|id| needs(id, version));
    let asked_name = match (listed, asked) {
        (Some(m), _) => m.name.clone(),
        (None, Some(id)) if is_word(id) => name_of(id),
        _ => "That model".into(),
    };
    let mut notice = None;
    let used = match listed.filter(|_| old.is_none()) {
        Some(m) => m,
        None => {
            let Some(m) = default(models, version) else {
                // Every listed model needs a newer Codex, or there is none.
                let blocked = models
                    .iter()
                    .find_map(|m| Some((&m.name, needs(&m.id, version)?)));
                return Err(blocked.map_or_else(
                    || Problem::says(NONE),
                    |(name, least)| {
                        Problem::new(Code::CodexOld, too_old(name, Some(least), codex, ""))
                    },
                ));
            };
            if let Some(least) = old {
                let now = format!(" This reply used {}.", m.name);
                notice = Some(too_old(&asked_name, Some(least), codex, &now));
            } else if asked.is_some() {
                notice = Some(format!(
                    "{asked_name} is no longer offered on your account, so this reply used {}.",
                    m.name
                ));
            }
            m
        }
    };
    let wanted = effort.map(str::trim).filter(|e| !e.is_empty());
    let has = |e: &&str| used.levels.iter().any(|(id, _)| id == e);
    let level = wanted
        .filter(has)
        .map(str::to_owned)
        .or_else(|| used.level.clone());
    // A model without levels has nothing to choose, so nothing was replaced.
    if let (None, Some(e), Some(now)) = (&notice, wanted.filter(|e| !has(e)), &level) {
        let e = if is_word(e) { level_name(e) } else { "such".into() };
        notice = Some(format!(
            "{} has no {e} thinking level here, so this reply used {}.",
            used.name,
            level_name(now)
        ));
    }
    Ok(Used {
        id: used.id.clone(),
        name: used.name.clone(),
        effort: level,
        notice,
    })
}
/// What the pages show. `codex` is None until Codex was looked for, and
/// Some(None) when this PC has none.
pub(super) fn describe(models: Option<&[Model]>, codex: Option<Option<&Runtime>>) -> Value {
    let first = starting();
    let list = models.unwrap_or(&first);
    let found = codex.flatten();
    let version = found.map(|c| &c.version);
    let mut ids = vec![];
    let mut rows = vec![];
    for m in list {
        let least = needs(&m.id, version);
        if least.is_none() {
            ids.push(&m.id);
        }
        let levels: Vec<_> = m
            .levels
            .iter()
            .map(|(id, about)| json!({"id":id,"name":level_name(id),"description":about}))
            .collect();
        rows.push(json!({"id":m.id,"name":m.name,"description":m.about,
            "levels":levels,"default_level":m.level,
            "available":least.is_none(),"needs_codex":least.map(Version::to_string),
            "notice":least.zip(found).map(|(least,c)|too_old(&m.name,Some(least),c,""))}));
    }
    let state = match codex {
        None => json!({"status":"unchecked"}),
        Some(None) => json!({"status":"missing","message":super::locate::missing()}),
        Some(Some(c)) => match needs(PREFERRED, version) {
            Some(least) => {
                json!({"status":"update","version":c.version.to_string(),"needs":least.to_string(),
                "message":too_old(&name_of(PREFERRED),Some(least),c,""),"command":c.update})
            }
            None => json!({"status":"ready","version":c.version.to_string()}),
        },
    };
    json!({"models":ids,"model_list":rows,"default_model":default(list,version).map(|m|&m.id),
        "models_from":if models.is_some(){"account"}else{"starting"},"codex":state})
}
