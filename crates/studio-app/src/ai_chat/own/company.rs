//! What differs between the companies when a key is checked: addresses, headers,
//! model lists and errors. Facts are from their documentation, December 25,
//! 2026. Nothing here was tried with a real key.
use super::{
    program,
    store::{Model, Pays, Row, Secret},
    wire::{self, Answer, Call, Cause},
    Arc, Duration, Instant, Value,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Company {
    /// The program on this PC, with the sign-in that it keeps itself.
    ClaudeCode,
    OpenAi,
    Anthropic,
    Google,
    Xai,
    OpenRouter,
    /// The program on this PC. It needs no key and has one fixed address.
    Ollama,
    Custom,
}
use Company::*;
impl Company {
    pub const ALL: [Self; 8] = [ClaudeCode, OpenAi, Anthropic, Google, Xai, OpenRouter, Ollama, Custom];
    pub fn id(self) -> &'static str {
        match self {
            ClaudeCode => "claude",
            OpenAi => "openai",
            Anthropic => "anthropic",
            Google => "google",
            Xai => "xai",
            OpenRouter => "openrouter",
            Ollama => "ollama",
            Custom => "custom",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ClaudeCode => "Claude Code",
            OpenAi => "OpenAI",
            Anthropic => "Anthropic",
            Google => "Google",
            Xai => "xAI",
            OpenRouter => "OpenRouter",
            Ollama => "Ollama",
            Custom => "Another address",
        }
    }
    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
    pub fn source(self) -> &'static str {
        match self {
            ClaudeCode => "program",
            Ollama | Custom => "address",
            _ => "key",
        }
    }
    /// Already on this PC and without a key of its own. What it lists is the truth.
    pub fn is_here(self) -> bool {
        matches!(self, ClaudeCode | Ollama)
    }
    pub fn base(self) -> Option<&'static str> {
        match self {
            // Not an address: Studio only talks to the program.
            ClaudeCode => Some("program:claude"),
            OpenAi => Some("https://api.openai.com/v1"),
            Anthropic => Some("https://api.anthropic.com/v1"),
            Google => Some("https://generativelanguage.googleapis.com/v1beta"),
            Xai => Some("https://api.grok.com/v1"),
            OpenRouter => Some("https://openrouter.ai/api/v1"),
            Ollama => Some("http://127.0.0.1:11434"),
            Custom => None,
        }
    }
    /// The header for the key, and what comes before the key in it.
    pub fn sign(self) -> (&'static str, &'static str) {
        match self {
            Anthropic => ("x-api-key", ""),
            Google => ("x-goog-api-key", ""),
            _ => ("authorization", "Bearer "),
        }
    }
    pub fn headers(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Anthropic => &[("anthropic-version", "2026-10-21")],
            Google => &[("api-revision", "2026-05-20")],
            _ => &[],
        }
    }
    /// Turned on after the first check. Studio's choice, December 25, 2026.
    pub fn suggested(self) -> &'static [&'static str] {
        match self {
            OpenAi => &["gpt-6.3-astra", "gpt-6.1-sol", "gpt-6-luna"],
            Anthropic => &["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
            Google => &["gemini-4-neon", "gemini-helium", "gemini-3.8-flash"],
            ClaudeCode | Xai | OpenRouter | Ollama | Custom => &[],
        }
    }
    /// These answer without a promise to keep the answer format. When one refuses
    /// it, the format goes into the instructions instead.
    pub fn may_refuse_format(self) -> bool {
        matches!(self, Xai | Custom)
    }
}

/// From the lightest to the deepest. "none" is not offered.
const LEVELS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max"];
const FIVE: &[&str] = &["low", "medium", "high", "xhigh", "max"];
/// OpenAI's list has ids only. Levels are here only where OpenAI's page for the
/// model names them. The two 6.2 pages do not, so no level is sent for those.
const OPENAI: &[(&str, &str, &[&str])] = &[
    ("gpt-6.3-astra", "GPT-6.3 Astra", FIVE),
    ("gpt-6.2-astra", "GPT-6.2 Astra", &[]),
    ("gpt-6.2-sol", "GPT-6.2 Sol", &[]),
    ("gpt-6.1-sol", "GPT-6.1 Sol", FIVE),
    ("gpt-6.1-terra", "GPT-6.1 Terra", FIVE),
    ("gpt-6-astra", "GPT-6 Astra", FIVE),
    ("gpt-6-luna", "GPT-6 Luna", FIVE),
];
/// Parts of ids of OpenAI models that cannot answer a written message.
const OPENAI_OTHER: &[&str] = &[
    "embedding", "tts", "whisper", "transcribe", "dall-e", "image", "audio", "realtime",
    "moderation", "sora", "babbage", "davinci", "instruct", "live",
];
/// Google's list only says that a model thinks. The levels are from its page
/// about thinking, with the default at the end.
const GOOGLE: &[(&str, &[&str], &str)] = &[
    ("gemini-4-neon", &["low", "medium", "high", "xhigh"], "high"),
    ("gemini-4-hydrogen", &["low", "medium", "high", "xhigh"], "high"),
    ("gemini-helium", &["minimal", "low", "medium", "high", "xhigh"], "high"),
    ("gemini-4-carbon", &["low", "medium", "high"], "medium"),
    ("gemini-3.8-flash", &["low", "medium", "high"], "medium"),
    ("gemini-3.6-flash", &["minimal", "low", "medium", "high"], "medium"),
    ("gemini-3.5-flash-lite", &["minimal", "low", "medium", "high"], "minimal"),
    ("gemini-3.1-pro-preview", &["low", "medium", "high"], "high"),
    ("gemini-3.1-flash-lite", &["minimal", "low", "medium", "high"], "minimal"),
];
const GOOGLE_OTHER: &[&str] = &[
    "embedding", "image", "banana", "tts", "audio", "live", "robotics", "computer", "imagen", "veo",
];
/// Anthropic's other models that have levels start at high.
const ANTHROPIC_MEDIUM: &[&str] =
    &["claude-opus-5-6", "claude-opus-5-5", "claude-sonnet-5-6", "claude-haiku-5-5"];

pub(super) struct Found {
    pub state: &'static str,
    pub models: Vec<Model>,
    /// Only asked of a program. With a key it is clear.
    pub pays: Pays,
}
const MOST_MODELS: usize = 1000;
/// Checks the key with a request that costs nothing, and reads the models.
pub(super) fn list(row: &Row) -> Result<Found, Cause> {
    let until = Instant::now() + Duration::from_secs(20);
    let get = |path: &str, query: &[(&str, &str)]| get(row, path, query, until);
    let mut found = Found { state: "works", models: vec![], pays: Pays::Unknown };
    let mut add = |rows: &Value, read: &dyn Fn(&Value) -> Option<Model>| {
        for m in rows.as_array().into_iter().flatten().filter_map(read) {
            if let Some(m) = clean(m, &row.secret) {
                let known = found.models.iter().any(|old| old.id == m.id);
                if !known && found.models.len() < MOST_MODELS {
                    found.models.push(m);
                }
            }
        }
    };
    match row.company {
        ClaudeCode => return program::list(),
        OpenAi => {
            let page = get("/models", &[])?;
            add(&page["data"], &openai);
            // The known ones first, in the order of the table.
            let rank = |m: &Model| OPENAI.iter().position(|r| r.0 == m.id).unwrap_or(OPENAI.len());
            found.models.sort_by_key(rank);
        }
        Anthropic => {
            let mut after = String::new();
            for _ in 0..10 {
                let mut query = vec![("limit", "1000")];
                if !after.is_empty() {
                    query.push(("after_id", &after));
                }
                let page = get("/models", &query)?;
                add(&page["data"], &anthropic);
                match page["last_id"].as_str().filter(|_| page["has_more"] == true) {
                    Some(id) if id != after => after = id.into(),
                    _ => break,
                }
            }
        }
        Google => {
            let mut next = String::new();
            for _ in 0..10 {
                let mut query = vec![("pageSize", "1000")];
                if !next.is_empty() {
                    query.push(("pageToken", &next));
                }
                let page = get("/models", &query)?;
                add(&page["models"], &google);
                match page["nextPageToken"].as_str().filter(|t| !t.is_empty()) {
                    Some(token) if token != next => next = token.into(),
                    _ => break,
                }
            }
        }
        OpenRouter => {
            // The public list answers without a key, so it proves nothing. This
            // answer has part of the key in "label". Only the limit is read.
            let about = get("/key", &[])?;
            if about["data"]["limit_remaining"].as_f64().is_some_and(|n| n <= 0.0) {
                found.state = "no_credit";
            }
            // The key works, whatever happens to the list.
            if let Ok(page) = get("/models/user", &[]) {
                add(&page["data"], &openrouter);
            }
        }
        Xai => {
            // Only the models that write text. Pictures and video have their own lists.
            let page = get("/language-models", &[])?;
            add(&page["models"], &xai);
        }
        Ollama => {
            let page = get("/api/tags", &[])?;
            if !page["models"].is_array() {
                return Err(Cause::Format);
            }
            add(&page["models"], &ollama);
        }
        Custom => {
            let page = get("/models", &[])?;
            if !page["data"].is_array() {
                return Err(Cause::Format);
            }
            add(&page["data"], &custom);
        }
    }
    Ok(found)
}
fn get(row: &Row, path: &str, query: &[(&str, &str)], until: Instant) -> Result<Value, Cause> {
    let call = Call { row, path, query, body: None, until, cancel: Arc::default() };
    let mut bytes = vec![];
    let answer = wire::send(&call, &mut |piece| {
        bytes.extend_from_slice(piece);
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(Cause::TooLong);
        }
        Ok(false)
    })?;
    match answer {
        Answer::Read => serde_json::from_slice(&bytes).map_err(|_| Cause::Format),
        Answer::Failed(status, body) => Err(cause(row.company, status, &body, true)),
    }
}
/// A server could send the key back inside a name. It would then be shown.
fn clean(mut m: Model, secret: &Secret) -> Option<Model> {
    let text = |s: &str, most: usize| -> String {
        let s: String = s.chars().filter(|c| !c.is_control()).take(most).collect();
        s.trim().to_owned()
    };
    let fits = !m.id.is_empty() && m.id.len() <= 200 && m.id.bytes().all(|b| b.is_ascii_graphic());
    if !fits || [&m.id, &m.name, &m.description].into_iter().any(|s| secret.is_in(s)) {
        return None;
    }
    m.name = text(&m.name, 80);
    if m.name.is_empty() {
        m.name = m.id.clone();
    }
    m.description = text(&m.description, 160);
    m.levels.retain(|l| l.len() <= 20 && l.bytes().all(|b| b.is_ascii_alphanumeric()));
    m.levels.truncate(12);
    m.default_level = m.default_level.filter(|l| m.levels.contains(l));
    Some(m)
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}
fn owned(levels: &[&str]) -> Vec<String> {
    levels.iter().map(|l| (*l).to_owned()).collect()
}
fn openai(v: &Value) -> Option<Model> {
    let id = text(&v["id"]);
    if OPENAI_OTHER.iter().any(|part| id.contains(part)) {
        return None;
    }
    let row = OPENAI.iter().find(|r| r.0 == id);
    let levels = row.map_or(vec![], |r| owned(r.2));
    Some(Model {
        name: row.map_or(String::new(), |r| r.1.into()),
        default_level: (!levels.is_empty()).then(|| "medium".into()),
        levels,
        format: if row.is_some() { "guaranteed" } else { "unknown" }.into(),
        id,
        ..Model::default()
    })
}
fn anthropic(v: &Value) -> Option<Model> {
    if v["lifecycle"] == "retired" {
        return None;
    }
    let id = text(&v["id"]);
    let can = &v["capabilities"];
    let effort = |l: &&&str| can["effort"][**l]["supported"] == true;
    let levels: Vec<_> = LEVELS.iter().filter(effort).map(|l| l.to_string()).collect();
    let start = if ANTHROPIC_MEDIUM.contains(&id.as_str()) { "medium" } else { "high" };
    let kept = can["structured_outputs"]["supported"] == true;
    Some(Model {
        name: text(&v["display_name"]),
        default_level: Some(start.into()),
        levels,
        format: if kept { "guaranteed" } else { "unknown" }.into(),
        most: v["max_tokens"].as_u64(),
        id,
        ..Model::default()
    })
}
fn google(v: &Value) -> Option<Model> {
    let name = text(&v["name"]);
    let id = name.strip_prefix("models/").unwrap_or(&name).to_owned();
    let methods = v["supportedGenerationMethods"].as_array()?;
    if !methods.iter().any(|m| m == "generateContent") || GOOGLE_OTHER.iter().any(|p| id.contains(p)) {
        return None;
    }
    let row = GOOGLE.iter().find(|r| r.0 == id);
    Some(Model {
        name: text(&v["displayName"]),
        description: text(&v["description"]),
        levels: row.map_or(vec![], |r| owned(r.1)),
        default_level: row.map(|r| r.2.into()),
        format: if row.is_some() { "guaranteed" } else { "unknown" }.into(),
        id,
        ..Model::default()
    })
}
fn openrouter(v: &Value) -> Option<Model> {
    let takes = |name: &str| v["supported_parameters"].as_array().is_some_and(|p| p.iter().any(|p| p == name));
    if !takes("structured_outputs") {
        return None;
    }
    // Missing: no choice. Null: every level. A list starts with the deepest.
    let mut levels: Vec<String> = match v["reasoning"].get("supported_efforts") {
        None => vec![],
        Some(Value::Null) => owned(LEVELS),
        Some(list) => list.as_array().into_iter().flatten().map(text).filter(|l| l != "none").collect(),
    };
    levels.sort_by_key(|l| LEVELS.iter().position(|k| k == l).unwrap_or(LEVELS.len()));
    let has = |l: &str| levels.iter().any(|x| x == l).then(|| l.to_owned());
    let start = v["reasoning"]["default_effort"].as_str().and_then(has).or_else(|| has("medium"));
    Some(Model {
        id: text(&v["id"]),
        name: text(&v["name"]),
        description: text(&v["description"]),
        default_level: start.or_else(|| levels.first().cloned()),
        levels,
        format: "requested".into(),
        most: None,
    })
}
/// The list has ids only. Which levels a model has is not stated for all of them,
/// so none is sent and each model uses its own.
fn xai(v: &Value) -> Option<Model> {
    let writes = v["output_modalities"].as_array().is_none_or(|kinds| kinds.iter().any(|k| k == "text"));
    writes.then(|| Model { id: text(&v["id"]), format: "requested".into(), ..Model::default() })
}
/// Only what runs on this PC. A cloud model would send the message to Ollama's
/// servers, while the page says that nothing leaves.
fn ollama(v: &Value) -> Option<Model> {
    let id = text(&v["name"]);
    let away = ["remote_host", "remote_model"].iter().any(|k| v[*k].as_str().is_some_and(|s| !s.is_empty()));
    let searches = v["details"]["family"].as_str().is_some_and(|f| f.contains("bert"));
    if away || id.ends_with("cloud") || searches || id.contains("embed") {
        return None;
    }
    let name = id.strip_suffix(":latest").unwrap_or(&id).to_owned();
    Some(Model { name, format: "requested".into(), id, ..Model::default() })
}
fn custom(v: &Value) -> Option<Model> {
    Some(Model { id: text(&v["id"]), name: text(&v["name"]), format: "requested".into(), ..Model::default() })
}

/// Reads why a company said no. Its own words can hold account details, so they
/// are only recognised. `status` is 0 for an error inside a stream.
pub(super) fn cause(company: Company, status: u16, body: &Value, checking: bool) -> Cause {
    let e = &body["error"];
    // OpenRouter puts the status it means into the error itself.
    let status = match e["code"].as_u64() {
        Some(n) if status == 0 => n.try_into().unwrap_or(0),
        _ => status,
    };
    let codes = [&e["code"], &e["type"], &e["status"], &e["details"]["error_code"], &e["metadata"]["error_type"]];
    let is = |names: &[&str]| codes.iter().any(|c| c.as_str().is_some_and(|c| names.contains(&c)));
    if e["metadata"]["limit_source"] == "openrouter_in_flight_budget"
        || is(&["schema_compilation_rate_limit_exceeded"])
    {
        return Cause::Busy;
    }
    // xAI and Ollama put the sentence itself into "error".
    let words = e["message"].as_str().or(e.as_str()).unwrap_or("").to_lowercase();
    if company == Ollama && words.contains("memory") {
        return Cause::Memory;
    }
    let spent = codes.iter().any(|c| c.as_str().is_some_and(|c| c.ends_with("spend_limit_exceeded")))
        || is(&[
            "credit_balance_exhausted", "insufficient_quota", "organization_usage_limit_exceeded",
            "enforced_spend_limit_reached", "billing_error", "payment_required", "quota_exceeded",
        ])
        // Anthropic answers 400, without a code, at a limit the owner set.
        || company == Anthropic
            && status == 400
            && ["credit balance", "usage limit", "spend limit"].iter().any(|w| words.contains(w))
        // xAI's page about errors names no code for this.
        || company == Xai
            && matches!(status, 400 | 403 | 429)
            && ["credits", "spending limit"].iter().any(|w| words.contains(w));
    if spent || status == 402 {
        return Cause::NoCredit;
    }
    if is(&["schema_enforcement_failed"]) {
        return Cause::Format;
    }
    if is(&[
        "safety", "recitation", "language", "prohibited_content", "spii", "blocklist", "content_blocked",
        "content_filter", "content_policy_violation", "misalignment_policy_violation",
    ]) || e["metadata"]["reasons"].is_array()
    {
        return Cause::Declined;
    }
    // Google's model list belongs to an older interface, which answers 400.
    let bad_key = company == Google
        && status == 400
        && (checking || e["details"].as_array().is_some_and(|d| d.iter().any(|d| d["reason"] == "API_KEY_INVALID")))
        // xAI answers 400 or 401 to a wrong key.
        || company == Xai && status == 400 && (checking || words.contains("api key"));
    if bad_key || status == 401 || is(&["authentication_error", "authentication", "invalid_api_key"]) {
        return Cause::Refused;
    }
    if is(&["model_not_found", "not_found_error", "not_found"]) || status == 404 {
        return Cause::Gone;
    }
    if status == 403 || is(&["permission_error", "permission_denied"]) {
        return Cause::NotAllowed;
    }
    if matches!(status, 408 | 429 | 500..=599) {
        return Cause::Busy;
    }
    if status != 0 || is(&["invalid_request_error", "invalid_request", "invalid_prompt", "request_too_large"]) {
        return Cause::Rejected;
    }
    // Inside a stream, everything else is trouble on the company's side.
    Cause::Busy
}
