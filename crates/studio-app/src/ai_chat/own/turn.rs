//! One message to one company, and the plan out of its answer. The company and
//! the model are never changed on the way, whatever fails.
use super::super::Progress;
use super::{
    company::{cause, Company},
    json, level_name, network_off, settle, split_id, spoken,
    program,
    store::{self, Model, Pays, Row},
    wire::{self, Answer, Call, Cause, Events},
    Arc, AtomicBool, Duration, Instant, Ordering, Place, Value, OFF,
};

pub(super) fn no_key(company: Company) -> String {
    match company {
        Company::Custom => "Add the address in Settings first.".into(),
        Company::Ollama | Company::ClaudeCode => format!("Turn on {} in Settings first.", company.name()),
        _ => format!("Add your {} key in Settings first.", company.name()),
    }
}
/// Returns the plan, the model that wrote it and the name of its company.
pub(crate) fn turn(
    args: &Value,
    prompt: &str,
    tools: Value,
    progress: Progress,
    cancel: Arc<AtomicBool>,
) -> Result<(Value, Value, String), String> {
    let place = Place::here()?;
    let (company, id) = split_id(args["model"].as_str().unwrap_or("")).ok_or_else(|| Cause::Gone.sentence(""))?;
    let gone = || sentence(company, Cause::Gone, company.name());
    let (row, model, told, plain, pays) = {
        let edit = store::edit(&place.home);
        let row = edit
            .row(company)?
            .filter(|r| place.bound(r))
            .ok_or_else(|| no_key(company))?;
        let prefs = edit.prefs()?;
        let record = prefs
            .companies
            .get(company.id())
            .filter(|r| r.address == row.address)
            .ok_or_else(gone)?;
        let model = record.models.iter().find(|m| m.id == id);
        let model = model.ok_or_else(gone)?.clone();
        let (told, plain) = (record.told(&row.address), record.plain);
        (row, model, told, plain, record.pays.clone())
    };
    // For a program it has to be written down, together with who pays.
    if !told && (company == Company::ClaudeCode || args["acknowledged"] != true) {
        return Err(crate::phase6::ASSISTANT_NOTICE.into());
    }
    if network_off() {
        return Err(OFF.into());
    }
    let (level, notice) = choose(&model, args["effort"].as_str());
    let mut used = json!({"id":super::model_id(company,&model.id),"name":model.name,"effort":level,
        "effort_name":level.as_deref().map(level_name),"notice":notice,
        "provider":company.id(),"source":company.source()});
    progress(json!({"type":"progress","stage":"model_chosen","model":used}));
    let ask = Ask {
        row: &row,
        model: &model,
        level: level.as_deref(),
        // Built the same way as for ChatGPT, with the same two privacy filters.
        input: format!(
            "Catalog: {}\nStudio: {}\nUser: {}",
            super::super::home_folder::hidden_in(&tools),
            super::super::home_folder::hidden_in(&obs_bridge::redact_outgoing(args["context"].clone())),
            super::super::home_folder::hidden(prompt)
        ),
        until: Instant::now() + limit(level.as_deref()),
        cancel,
    };
    progress(json!({"type":"progress","stage":"model_started"}));
    let mut models = None;
    let result = if company == Company::ClaudeCode {
        ask.program(&pays, &progress, &mut |now| {
            // An update of the program can put a newer model behind the same choice.
            if let Some(m) = now.iter().find(|m| m.id == model.id && m.name != model.name) {
                used["name"] = json!(m.name);
                progress(json!({"type":"progress","stage":"model_chosen","model":used}));
            }
            models = Some(now);
        })
    } else {
        ask.plan(plain, &progress)
    };
    let state = match &result {
        Ok(_) => Some("works"),
        // It was reached and let in, whatever its row said before.
        Err(Cause::Limit(_) | Cause::Declined | Cause::TooLong | Cause::Format) if company == Company::ClaudeCode => Some("works"),
        Err(cause) => cause.state(),
    };
    if state.is_some() || models.is_some() {
        // A choice file that can't be written must not take the answer away.
        let _ = settle(&place, &row, state, models, None);
    }
    let name = spoken(company, &row.address);
    match result {
        Ok((plan, refused_format)) => {
            if refused_format {
                let _ = remember_plain(&place, &row);
            }
            Ok((plan, used, name))
        }
        Err(cause) => Err(sentence(company, cause, &name)),
    }
}
/// Ollama has no key and needs no connection, so these are said differently.
pub(super) fn sentence(company: Company, cause: Cause, name: &str) -> String {
    match (company, cause) {
        (Company::ClaudeCode, _) => program::sentence(cause),
        (Company::Ollama, Cause::Offline | Cause::Moved) => {
            "Ollama is not running. Open it, then send your message again.".into()
        }
        (Company::Ollama, Cause::Gone) => "This model is not in Ollama any more. Choose another.".into(),
        // It answers the same way when a model cannot be loaded at all.
        (Company::Ollama, Cause::Busy) => "Ollama could not run this model now. Try again, or choose another model.".into(),
        _ => cause.sentence(name),
    }
}
fn remember_plain(place: &Place, row: &Row) -> Result<(), String> {
    let mut edit = store::edit(&place.home);
    let mut prefs = edit.prefs()?;
    if let Some(record) = prefs.companies.get_mut(row.company.id()) {
        if record.address == row.address && !record.plain {
            record.plain = true;
            edit.save_prefs(&prefs)?;
        }
    }
    Ok(())
}
/// The wanted level, or the model's own with a sentence that says so.
fn choose(model: &Model, wanted: Option<&str>) -> (Option<String>, Option<String>) {
    let wanted = wanted.map(str::trim).filter(|e| !e.is_empty());
    match wanted {
        Some(e) if model.levels.iter().any(|l| l == e) => (Some(e.into()), None),
        _ => {
            let notice = wanted.zip(model.default_level.as_deref()).map(|(e, now)| {
                let plain = e.len() <= 20 && e.bytes().all(|b| b.is_ascii_alphanumeric());
                let e = if plain { level_name(e) } else { "such".into() };
                let (name, now) = (&model.name, level_name(now));
                format!("{name} has no {e} thinking level here, so this reply used {now}.")
            });
            (model.default_level.clone(), notice)
        }
    }
}
/// The same limits as for ChatGPT.
fn limit(level: Option<&str>) -> Duration {
    Duration::from_secs(match level {
        Some("minimal" | "low") => 120,
        Some("medium") | None => 300,
        Some("high") => 600,
        Some(_) => 1200,
    })
}

const MAX_TEXT: usize = 65_536;
/// Anthropic counts thinking too, so this is far more than a plan needs.
const MAX_TOKENS: u64 = 64_000;

struct Ask<'a> {
    row: &'a Row,
    model: &'a Model,
    level: Option<&'a str>,
    input: String,
    until: Instant,
    cancel: Arc<AtomicBool>,
}
impl Ask<'_> {
    fn program(&self, pays: &Pays, progress: &Progress, now: &mut dyn FnMut(Vec<Model>)) -> Result<(Value, bool), Cause> {
        let schema = schema()?;
        let message = program::Message {
            model: &self.model.id,
            level: self.level,
            input: &self.input,
            schema: &schema,
            pays,
            until: self.until,
            cancel: self.cancel.clone(),
        };
        let plan = program::answer(&message, progress, now)?;
        if !jsonschema::is_valid(&schema, &plan) {
            return Err(Cause::Format);
        }
        Ok((plan, false))
    }
    /// The plan, and whether this server just refused the answer format.
    fn plan(&self, plain: bool, progress: &Progress) -> Result<(Value, bool), Cause> {
        let schema = schema()?;
        let may_refuse = self.row.company.may_refuse_format();
        // xAI also answers 400 to a wrong key, and that is no reason to ask twice.
        let wrong = |body: &Value| {
            self.row.company == Company::Xai && cause(Company::Xai, 400, body, false) != Cause::Rejected
        };
        let mut refused_format = false;
        let text = match self.send(&schema, may_refuse && plain, progress)? {
            Ok(text) => text,
            // The only repeat. A 400 comes before the model starts.
            Err((400, body)) if may_refuse && !plain && !wrong(&body) => {
                refused_format = true;
                self.send(&schema, true, progress)?
                    .map_err(|(status, body)| cause(self.row.company, status, &body, false))?
            }
            Err((status, body)) => return Err(cause(self.row.company, status, &body, false)),
        };
        // Some servers put the answer into a code block.
        let mut json = text.trim();
        if self.model.format != "guaranteed" {
            if let Some(inner) = json.strip_prefix("```").and_then(|t| t.strip_suffix("```")) {
                json = inner.strip_prefix("json").unwrap_or(inner);
            }
        }
        if self.row.secret.is_in(json) {
            return Err(Cause::Format);
        }
        let plan: Value = serde_json::from_str(json).map_err(|_| Cause::Format)?;
        // read_plan refuses more than 12 steps, with a sentence that helps.
        if !jsonschema::is_valid(&schema, &plan) {
            return Err(Cause::Format);
        }
        Ok((plan, refused_format))
    }
    #[allow(clippy::type_complexity)]
    fn send(&self, schema: &Value, plain: bool, progress: &Progress) -> Result<Result<String, (u16, Value)>, Cause> {
        let (path, body) = self.body(schema, plain);
        let call = Call {
            row: self.row,
            path,
            query: &[],
            body: Some(body),
            until: self.until,
            cancel: self.cancel.clone(),
        };
        let mut events = Events::in_lines(self.row.company == Company::Ollama);
        let mut reader = Reader { company: self.row.company, text: String::new(), seen: false, declined: false };
        let mut words = super::super::words::Words::default();
        let mut done = false;
        let answer = wire::send(&call, &mut |piece| {
            done = events.feed(piece, &mut |data| {
                let before = reader.text.chars().count();
                let finished = reader.event(data)?;
                let now = reader.text.chars().count();
                // Of the text itself only the words of the answer, and never the key.
                if now > before {
                    progress(json!({"type":"model_delta","characters":now-before,"total_characters":now}));
                    if let Some(event) = words.more(&reader.text, |text| self.row.secret.is_in(text)) {
                        progress(event);
                    }
                }
                Ok(finished)
            })?;
            Ok(done)
        })?;
        if self.cancel.load(Ordering::Acquire) {
            return Err(Cause::Cancelled);
        }
        match answer {
            Answer::Failed(status, body) => Ok(Err((status, body))),
            Answer::Read if done => Ok(Ok(reader.text)),
            Answer::Read if reader.seen => Err(Cause::Broken),
            Answer::Read => Err(Cause::Format),
        }
    }
    fn body(&self, schema: &Value, plain: bool) -> (&'static str, Value) {
        let policy = crate::assistant::POLICY;
        let (model, input, level) = (&self.model.id, &self.input, self.level);
        let named = json!({"name":"studio_plan","strict":true,"schema":schema});
        match self.row.company {
            // Not a request at all. See program.rs.
            Company::ClaudeCode => ("", Value::Null),
            Company::OpenAi => {
                let mut format = named;
                format["type"] = json!("json_schema");
                let mut body = json!({"model":model,"instructions":policy,"input":input,
                    "store":false,"stream":true,"text":{"format":format}});
                if let Some(level) = level {
                    body["reasoning"] = json!({"effort":level});
                }
                ("/responses", body)
            }
            Company::Anthropic => {
                let most = self.model.most.unwrap_or(MAX_TOKENS).clamp(1, MAX_TOKENS);
                let mut body = json!({"model":model,"max_tokens":most,"system":policy,"stream":true,
                    "messages":[{"role":"user","content":input}],
                    "output_config":{"format":{"type":"json_schema","schema":schema}}});
                if let Some(level) = level {
                    body["output_config"]["effort"] = json!(level);
                }
                ("/messages", body)
            }
            Company::Google => {
                let mut body = json!({"model":model,"system_instruction":policy,"input":input,
                    "store":false,"stream":true,"response_format":{"type":"text",
                        "mime_type":"application/json","schema":schema}});
                if let Some(level) = level {
                    body["generation_config"] = json!({"thinking_level":level});
                }
                ("/interactions", body)
            }
            // Not its copy of OpenAI's interface: only here can the room for the message
            // be asked for. Without that it is 4096 tokens on most PCs, and the
            // beginning, with the actions, would be cut off in silence. A small model gets
            // less room than asked for. Without `shift` it then refuses instead of cutting.
            Company::Ollama => ("/api/chat", json!({"model":model,"stream":true,"format":schema,"shift":false,
                "options":{"num_ctx":room(policy.len() + input.len())},
                "messages":[{"role":"system","content":policy},{"role":"user","content":input}]})),
            Company::Xai | Company::OpenRouter | Company::Custom => {
                let system = if plain {
                    format!("{policy}\nAnswer with one JSON object and nothing else. It must match this JSON Schema: {schema}")
                } else {
                    policy.to_owned()
                };
                let mut body = json!({"model":model,"stream":true,"messages":[
                    {"role":"system","content":system},{"role":"user","content":input}]});
                if !plain {
                    body["response_format"] = json!({"type":"json_schema","json_schema":named});
                }
                if self.row.company == Company::OpenRouter {
                    body["provider"] = json!({"require_parameters":true});
                    if let Some(level) = level {
                        body["reasoning"] = json!({"effort":level});
                    }
                }
                ("/chat/completions", body)
            }
        }
    }
}
/// Tokens for a message of this many bytes and its answer. In few, large steps,
/// because Ollama loads the model again whenever this changes.
fn room(bytes: usize) -> usize {
    (bytes / 3 + 4096).next_power_of_two().clamp(16_384, 131_072)
}
/// Without `maxItems`, which Anthropic answers with 400.
fn schema() -> Result<Value, Cause> {
    let text = include_str!("../../../../../studio-ui/ai-response.schema.json");
    let mut schema: Value = serde_json::from_str(text).map_err(|_| Cause::Format)?;
    if let Some(calls) = schema["properties"]["calls"].as_object_mut() {
        calls.remove("maxItems");
    }
    Ok(schema)
}

/// Collects the last written message. True only at the company's own signal
/// that the answer is complete.
struct Reader {
    company: Company,
    text: String,
    seen: bool,
    declined: bool,
}
impl Reader {
    fn event(&mut self, data: &[u8]) -> Result<bool, Cause> {
        if data == b"[DONE]" {
            return Ok(false);
        }
        let v: Value = serde_json::from_slice(data).map_err(|_| Cause::Format)?;
        self.seen = true;
        match self.company {
            Company::OpenAi => self.openai(&v),
            Company::Anthropic => self.anthropic(&v),
            Company::Google => self.google(&v),
            Company::Ollama => self.ollama(&v),
            Company::Xai | Company::OpenRouter | Company::Custom => self.chat(&v),
            // It has its own way, in program.rs.
            Company::ClaudeCode => Err(Cause::Format),
        }
    }
    fn push(&mut self, piece: &Value) -> Result<(), Cause> {
        let piece = piece.as_str().unwrap_or("");
        if self.text.len() + piece.len() > MAX_TEXT {
            return Err(Cause::TooLong);
        }
        self.text.push_str(piece);
        Ok(())
    }
    fn fail(&self, body: &Value) -> Cause {
        cause(self.company, 0, body, false)
    }
    fn openai(&mut self, v: &Value) -> Result<bool, Cause> {
        match v["type"].as_str().unwrap_or("") {
            "response.output_item.added" if v["item"]["type"] == "message" => self.text.clear(),
            "response.output_text.delta" => self.push(&v["delta"])?,
            "response.refusal.delta" | "response.refusal.done" => self.declined = true,
            "response.completed" if self.declined => return Err(Cause::Declined),
            "response.completed" => return Ok(true),
            "response.incomplete" => {
                let why = &v["response"]["incomplete_details"]["reason"];
                return Err(if why == "content_filter" { Cause::Declined } else { Cause::TooLong });
            }
            "response.failed" => return Err(self.fail(&v["response"])),
            "error" if v["error"].is_object() => return Err(self.fail(v)),
            "error" => return Err(self.fail(&json!({"error":{"code":v["code"]}}))),
            _ => {}
        }
        Ok(false)
    }
    fn anthropic(&mut self, v: &Value) -> Result<bool, Cause> {
        match v["type"].as_str().unwrap_or("") {
            "content_block_start" if v["content_block"]["type"] == "text" => self.text.clear(),
            "content_block_delta" if v["delta"]["type"] == "text_delta" => self.push(&v["delta"]["text"])?,
            "message_delta" => match v["delta"]["stop_reason"].as_str() {
                None => {}
                Some("end_turn") => return Ok(true),
                Some("refusal") => return Err(Cause::Declined),
                Some("max_tokens" | "model_context_window_exceeded") => return Err(Cause::TooLong),
                Some(_) => return Err(Cause::Format),
            },
            "error" => return Err(self.fail(v)),
            _ => {}
        }
        Ok(false)
    }
    fn google(&mut self, v: &Value) -> Result<bool, Cause> {
        let status = |s: &Value| match s.as_str() {
            Some("completed") => Ok(true),
            Some("incomplete") => Err(Cause::TooLong),
            Some("failed" | "cancelled" | "requires_action") => Err(Cause::Broken),
            _ => Ok(false),
        };
        match v["event_type"].as_str().unwrap_or("") {
            "step.start" if v["step"]["type"] == "model_output" => self.text.clear(),
            "step.delta" if v["delta"]["type"] == "text" => self.push(&v["delta"]["text"])?,
            "interaction.completed" => return status(&v["interaction"]["status"]),
            "error" => return Err(self.fail(v)),
            _ => {}
        }
        Ok(false)
    }
    fn ollama(&mut self, v: &Value) -> Result<bool, Cause> {
        if !v["error"].is_null() {
            return Err(self.fail(v));
        }
        self.push(&v["message"]["content"])?;
        match (v["done"] == true, v["done_reason"].as_str()) {
            (true, Some("length")) => Err(Cause::TooLong),
            (done, _) => Ok(done),
        }
    }
    fn chat(&mut self, v: &Value) -> Result<bool, Cause> {
        let choice = &v["choices"][0];
        for part in [v, choice] {
            if !part["error"].is_null() {
                return Err(self.fail(part));
            }
        }
        self.push(&choice["delta"]["content"])?;
        if choice["delta"]["refusal"].as_str().is_some_and(|r| !r.is_empty()) {
            self.declined = true;
        }
        match choice["finish_reason"].as_str() {
            None => Ok(false),
            Some("stop") if self.declined => Err(Cause::Declined),
            Some("stop") => Ok(true),
            Some("length") => Err(Cause::TooLong),
            Some("content_filter") => Err(Cause::Declined),
            Some("error") => Err(Cause::Broken),
            Some(_) => Err(Cause::Format),
        }
    }
}
