//! Claude Code, the program on this PC, answers in the chat with the sign-in that
//! the person has in it. Studio starts the unchanged program, writes one message
//! and reads the answer. The sign-in itself stays in the program.
//!
//! It is closed: none of its own tools, connected apps, hooks, plugins, skills or
//! notes of the person, and no file that a message names with "@". Read in its
//! documentation and seen with versions 2.1.268 and 2.1.358 against a stand-in
//! service, December 25, 2026. A company can switch some of these on for everybody on
//! a PC. So its settings are read before a message goes to it, and what it says about
//! itself is read again from every answer, before anything of that is used.
use super::super::{problem::clock, runtime, Progress};
use super::{
    company::Found,
    json,
    store::{Model, Pays},
    wire::Cause,
    Arc, AtomicBool, Duration, Instant, Ordering, PathBuf, Value,
};
use std::sync::atomic::AtomicUsize;
use crate::{accounts, process_job::ProcessJob};
use std::io::{BufRead, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;

/// What every start has. A word that a version does not know ends it at once.
pub(super) const CLOSED: &[&str] = &[
    "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
    "--include-partial-messages", "--include-hook-events", "--tools", "", "--strict-mcp-config", "--setting-sources", "",
    "--disable-slash-commands", "--no-session-persistence", "--permission-prompts", "none",
];
pub(super) const SWITCHES: &[(&str, &str)] = &[
    // Without this it opens every file that a message names with "@", also with all
    // tools off, and sends what is in it.
    ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
    ("CLAUDE_CODE_DISABLE_ARTIFACT", "1"),
    ("ENABLE_CLAUDEAI_MCP_SERVERS", "false"),
    ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
    ("CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS", "1"),
    // The model that the person chose answers, or none.
    ("CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK", "1"),
    ("CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK", "1"),
];
/// These keep it short. With another value from a company it is still closed.
pub(super) const CALM: &[(&str, &str)] = &[
    // It would ask a second time, for a title that nobody sees.
    ("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1"),
    ("MAX_STRUCTURED_OUTPUT_RETRIES", "2"),
    ("CLAUDE_CODE_MAX_RETRIES", "2"),
    ("DISABLE_AUTOUPDATER", "1"),
    ("NoDefaultCurrentDirectoryInExePath", "1"),
];
/// With one of these it writes the message or its answer down, or sends them to a
/// collector.
pub(super) const LOGS: &[&str] = &[
    "OTEL_LOG_RAW_API_BODIES", "OTEL_LOG_USER_PROMPTS", "OTEL_LOG_ASSISTANT_RESPONSES", "OTEL_LOG_TOOL_CONTENT",
    "OTEL_LOG_TOOL_DETAILS", "ENABLE_BETA_TRACING_DETAILED", "DEBUG",
];
/// Of its own many variables only these stay: the sign-in, the way to the service and
/// what is off. The others can load plugins, turn tools on or write a message to disk,
/// and every version brings new ones.
const STAYS: &[&str] = &[
    "OAUTH_", "USE_", "SKIP_", "CLIENT_", "CERT_STORE", "API_KEY_HELPER_", "CUSTOM_HEADERS_", "PROXY_",
    "PROVIDER_", "GATEWAY_", "GOOGLE_", "AWS_", "ATTRIBUTION_HEADER", "CONNECT_TIMEOUT", "GZIP_REQUEST_BODIES",
    "DISABLE_",
];
/// Where a plan is used. Another address is not the plan.
const SERVICE: &str = "https://api.anthropic.com";
const ADDRESS: &str = "ANTHROPIC_BASE_URL";
/// Whatever is in it goes along with each message, and can be another sign-in.
pub(super) const HEADERS: &str = "ANTHROPIC_CUSTOM_HEADERS";
/// The one way in which it may answer.
const ANSWER: &str = "StructuredOutput";
const MAX_LINE: u64 = 4 * 1024 * 1024;
const MAX_TEXT: usize = 65_536;
/// How long it may take to end by itself. It could be saving a renewed sign-in.
const GOODBYE: Duration = Duration::from_secs(3);

pub(super) struct Program {
    pub path: PathBuf,
    /// Words before its own, and what a stand-in needs.
    #[cfg(test)]
    pub lead: Vec<String>,
    #[cfg(test)]
    pub around: Vec<(String, String)>,
}
impl Program {
    #[cfg(not(test))]
    fn here() -> Result<Self, Cause> {
        let path = accounts::claude().map_err(|lacks| match lacks {
            accounts::Lacks::Program => Cause::Missing,
            accounts::Lacks::Update => Cause::Old,
            accounts::Lacks::Answer => Cause::Silent,
        })?;
        Ok(Self { path })
    }
    #[cfg(test)]
    fn here() -> Result<Self, Cause> {
        super::tests::program::here()
    }
    fn command(&self, more: &[&str]) -> Command {
        let mut command = Command::new(&self.path);
        #[cfg(test)]
        command.args(&self.lead);
        command.args(CLOSED).args(more);
        if let Some(folder) = accounts::calm_folder() {
            command.current_dir(folder);
        }
        for (name, _) in std::env::vars_os() {
            if !stays(&name.to_string_lossy()) {
                command.env_remove(name);
            }
        }
        command.envs(SWITCHES.iter().chain(CALM).copied());
        #[cfg(test)]
        command.envs(self.around.iter().map(|(k, v)| (k, v)));
        command
    }
    /// What the person has set for it.
    fn outside(&self, name: &str) -> Option<String> {
        // The place where the tests run can have some of its own.
        #[cfg(test)]
        return self.around.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone());
        #[cfg(not(test))]
        std::env::var_os(name).map(|value| value.to_string_lossy().into_owned())
    }
    /// The same again as settings: a file of its own can have values for its variables,
    /// and those win over the ones that it is started with.
    pub fn settings(&self, plan: bool) -> String {
        let all = SWITCHES.iter().chain(CALM);
        let mut env: serde_json::Map<_, _> = all.map(|(name, value)| ((*name).into(), json!(value))).collect();
        for name in LOGS.iter().chain(&["BETA_TRACING_ENDPOINT", "CLAUDE_CODE_ENABLE_TELEMETRY", "CLAUDE_CODE_PLUGIN_DIRS"]) {
            env.insert((*name).into(), json!(""));
        }
        if plan {
            env.insert(ADDRESS.into(), json!(SERVICE));
            // There is another sign-in in it, or nothing that this address needs.
            env.insert(HEADERS.into(), json!(""));
        }
        json!({"env":env}).to_string()
    }
    fn elsewhere(&self, settings: &Value) -> bool {
        elsewhere(&|name| self.outside(name), settings)
    }
}
/// Everything about the sign-in stays as the person has it.
pub(super) fn stays(name: &str) -> bool {
    // Windows makes no difference between large and small letters here.
    let name = name.to_ascii_uppercase();
    match name.strip_prefix("CLAUDE_CODE_") {
        Some(rest) => STAYS.iter().any(|start| rest.starts_with(start)),
        None => {
            let other = ["CLAUDECODE", "BETA_TRACING_ENDPOINT"].contains(&&*name) || LOGS.contains(&&*name);
            !other && !name.starts_with("OTEL_LOG_") && !name.starts_with("LOGICCUT_")
        }
    }
}
/// A new folder for its small files, whose path does not have the person's name. It
/// can tell its service where this folder is, and the usual one is in the home folder.
struct Room(Option<PathBuf>);
/// How many are there now.
static ROOMS: AtomicUsize = AtomicUsize::new(0);
impl Room {
    fn new() -> Self {
        let place = |name, below: &str| {
            std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).map(|p| p.join(below))
        };
        let places = if cfg!(windows) {
            // Everybody may write in each of these. In the first, others cannot look.
            [place("SystemRoot", "Temp"), place("ProgramData", ""), place("PUBLIC", "")]
        } else {
            [Some("/tmp".into()), None, None]
        };
        let own = format!("logiccut-{}", uuid::Uuid::new_v4().simple());
        ROOMS.fetch_add(1, Ordering::AcqRel);
        Self(places.into_iter().flatten().map(|p| p.join(&own)).find(|p| std::fs::create_dir(p).is_ok()))
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        // A virus scan can still hold one of its files.
        for _ in 0..10 {
            if self.0.as_ref().is_none_or(|folder| std::fs::remove_dir_all(folder).is_ok() || !folder.exists()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        ROOMS.fetch_sub(1, Ordering::AcqRel);
    }
}
/// Studio is closing. A program that was just stopped gets the time that it has been
/// promised, and its folder goes. Without one this takes no time.
pub fn goodbye() {
    let end = Instant::now() + GOODBYE + Duration::from_secs(1);
    while ROOMS.load(Ordering::Acquire) > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What it says before a message goes to it.
struct Hello {
    account: Value,
    models: Value,
    /// Without the person's own, so only what a company set for this PC. There can be
    /// secrets in it: only single fields are read.
    settings: Value,
}
/// One started program. It ends when this goes.
struct Talk {
    lines: Option<mpsc::Sender<String>>,
    events: mpsc::Receiver<Value>,
    child: Option<(Child, ProcessJob, Room)>,
    /// Whether it ended because a company does not let it start like this.
    refused: mpsc::Receiver<bool>,
    until: Instant,
    cancel: Arc<AtomicBool>,
    /// A message is on its way, and its answer is not here yet.
    busy: bool,
}
impl Talk {
    fn start(program: &Program, more: &[&str], until: Instant, cancel: Arc<AtomicBool>) -> Result<Self, Cause> {
        // Finding the program can take a while.
        if cancel.load(Ordering::Acquire) {
            return Err(Cause::Cancelled);
        }
        let mut command = program.command(more);
        let room = Room::new();
        if let Some(folder) = &room.0 {
            command.env("CLAUDE_CODE_TMPDIR", folder);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, job) = runtime::launch(&mut command, "").map_err(|_| {
            // Windows can refuse a start, for example when there is little memory.
            if program.path.is_file() { Cause::Silent } else { Cause::Missing }
        })?;
        let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (lines, to_write) = mpsc::channel();
        let (seen, events) = mpsc::sync_channel(256);
        let (said, refused) = mpsc::channel();
        if let (Some(input), Some(output), Some(errors)) = (input, output, errors) {
            std::thread::spawn(move || write(input, to_write));
            std::thread::spawn(move || read(output, seen));
            std::thread::spawn(move || said.send(refuses(errors)));
        }
        Ok(Self { lines: Some(lines), events, child: Some((child, job, room)), refused, until, cancel, busy: false })
    }
    fn send(&self, line: Value) {
        if let Some(lines) = &self.lines {
            let _ = lines.send(format!("{line}\n"));
        }
    }
    /// None when the program has ended.
    fn next(&self) -> Result<Option<Value>, Cause> {
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return Err(Cause::Cancelled);
            }
            let left = self.until.checked_duration_since(Instant::now()).ok_or(Cause::Slow)?;
            match self.events.recv_timeout(left.min(Duration::from_millis(100))) {
                Ok(event) => return Ok(Some(event)),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }
    /// Asks what it has, who is signed in and what is set for it. No model is asked for
    /// this. The program itself talks to its service about the account, as always.
    fn greet(&mut self) -> Result<Hello, Cause> {
        for (id, what) in [("hello", "initialize"), ("settings", "get_settings")] {
            self.send(json!({"type":"control_request","request_id":id,"request":{"subtype":what}}));
        }
        let (mut hello, mut settings) = (None, None);
        while let Some(mut event) = self.next()? {
            // The person's own hooks are off, so this one is their company's.
            if a_hook(&event) {
                self.cut();
                return Err(Cause::Managed);
            }
            let answer = &mut event["response"];
            let part = match answer["request_id"].as_str() {
                Some("hello") => &mut hello,
                Some("settings") => &mut settings,
                _ => continue,
            };
            // Without its settings nobody knows whether it is closed.
            if answer["subtype"] != "success" || !answer["response"].is_object() {
                return Err(Cause::Silent);
            }
            *part = Some(answer["response"].take());
            if let (Some(hello), Some(settings)) = (&mut hello, &mut settings) {
                let settings = settings["effective"].take();
                if managed(hello, &settings) {
                    self.cut();
                    return Err(Cause::Managed);
                }
                return Ok(Hello { account: hello["account"].take(), models: hello["models"].take(), settings });
            }
        }
        let refused = self.refused.recv_timeout(Duration::from_secs(1)) == Ok(true);
        Err(if refused { Cause::Managed } else { Cause::Silent })
    }
    /// It gets no time for anything more.
    fn cut(&mut self) {
        if let Some((child, job, _)) = &mut self.child {
            job.terminate();
            let _ = child.kill();
        }
        self.busy = false;
    }
    /// It does more than it may.
    fn stop(&mut self) -> Cause {
        self.cut();
        Cause::Open
    }
}
impl Drop for Talk {
    fn drop(&mut self) {
        if self.busy {
            self.send(json!({"type":"control_request","request_id":"stop","request":{"subtype":"interrupt"}}));
        }
        // The end of what is written tells it to go.
        self.lines = None;
        let Some((mut child, job, room)) = self.child.take() else { return };
        std::thread::spawn(move || {
            let end = Instant::now() + GOODBYE;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(25));
            }
            job.terminate();
            let _ = child.kill();
            let _ = child.wait();
            drop(room);
        });
    }
}
fn write(mut input: ChildStdin, lines: mpsc::Receiver<String>) {
    for line in lines {
        if input.write_all(line.as_bytes()).and_then(|()| input.flush()).is_err() {
            return;
        }
    }
}
/// Reads to the end also when nobody listens any more, so that the program is
/// never stuck on its own words.
fn read(output: impl Read, seen: mpsc::SyncSender<Value>) {
    let mut output = std::io::BufReader::new(output);
    let mut seen = Some(seen);
    loop {
        let mut line = vec![];
        match output.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if let (Ok(event), Some(to)) = (serde_json::from_slice(&line), &seen) {
            if to.send(event).is_err() {
                seen = None;
            }
        }
    }
}

/// Its other words are never kept: they can be about the person.
fn refuses(mut errors: impl Read) -> bool {
    let mut start = vec![];
    let _ = errors.by_ref().take(16_384).read_to_end(&mut start);
    let _ = std::io::copy(&mut errors, &mut std::io::sink());
    String::from_utf8_lossy(&start).contains("when an enterprise MCP config is present")
}
fn a_hook(event: &Value) -> bool {
    event["type"] == "system" && event["subtype"].as_str().is_some_and(|s| s.starts_with("hook_"))
}
/// The person's own things are off, so whatever is on here comes from a company. Its
/// hooks and plugins read every message and can change the answer, and no switch turns
/// them off. Its values for the variables win over Studio's.
fn managed(hello: &Value, settings: &Value) -> bool {
    let hooks = settings["hooks"].as_object().is_some_and(|h| !h.is_empty());
    let plugins = settings["enabledPlugins"].as_object().is_some_and(|p| p.values().any(|on| *on != false));
    let agents = hello["agents"].as_array().is_some_and(|a| !a.is_empty());
    let style = hello["output_style"].as_str().is_some_and(|s| s != "default");
    let env = settings["env"].as_object().into_iter().flatten().any(|(name, value)| {
        let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        match SWITCHES.iter().find(|(own, _)| own.eq_ignore_ascii_case(name)) {
            Some((_, ours)) => on(&value) != on(ours),
            None => {
                let off = value.trim().is_empty() || on(&value) == Some(false);
                !off && LOGS.iter().any(|log| log.eq_ignore_ascii_case(name))
            }
        }
    });
    hooks || plugins || agents || style || env
}
/// The words that the program takes for yes and for no. With any other it does what it
/// does without one.
fn on(value: &str) -> Option<bool> {
    match &*value.trim().to_ascii_lowercase() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// What it can be asked, and who pays. No model is asked for this.
pub(super) fn list() -> Result<Found, Cause> {
    let program = Program::here()?;
    let until = Instant::now() + Duration::from_secs(20);
    let hello = Talk::start(&program, &["--settings", &program.settings(false)], until, Arc::default())?.greet()?;
    let models = models(&hello.models);
    if models.is_empty() {
        return Err(Cause::Silent);
    }
    let pays = pays(&hello.account, program.elsewhere(&hello.settings))?;
    Ok(Found { state: "works", models, pays })
}
/// Its answer also has the address of the person and the name of their company.
/// Only the name of the plan is taken.
pub(super) fn pays(account: &Value, elsewhere: bool) -> Result<Pays, Cause> {
    let word = |name: &str| account[name].as_str().map(str::trim).filter(|s| !s.is_empty() && *s != "none");
    let own = word("apiProvider") == Some("firstParty");
    match (word("apiKeySource"), word("subscriptionType"), word("tokenSource")) {
        // Without this word somebody is signed in, in a way that it does not name.
        (None, None, None) if own && account["tokenSource"] == "none" => Err(Cause::SignedOut),
        // Made with `claude setup-token`, which needs a plan.
        (None, None, Some("CLAUDE_CODE_OAUTH_TOKEN")) if own && !elsewhere => Ok(Pays::Plan("Claude".into())),
        (None, Some(plan), _) if own && !elsewhere => {
            let good = |c: &char| c.is_ascii_alphanumeric() || *c == ' ';
            let plan: String = plan.chars().filter(good).take(30).collect();
            // It says "Claude API" or "Claude subscription" when it does not know which.
            let named = plan.strip_prefix("Claude ").is_some_and(|name| {
                name.starts_with(|c: char| c.is_ascii_uppercase()) && !name.starts_with("API")
            });
            Ok(Pays::Plan(if named { plan } else { "Claude".into() }))
        }
        _ => Ok(Pays::Other),
    }
}
/// Its answer still names the plan when another address or another sign-in is set.
/// What answers there is not the plan.
pub(super) fn elsewhere(outside: &dyn Fn(&str) -> Option<String>, settings: &Value) -> bool {
    let of = |name| {
        // Windows makes no difference between large and small letters in a name.
        let set = settings["env"].as_object().into_iter().flatten().filter(move |(own, _)| own.eq_ignore_ascii_case(name));
        outside(name).into_iter().chain(set.filter_map(|(_, value)| value.as_str().map(str::to_owned)))
    };
    // Only the names. What is behind them is a secret.
    let signs = |line: &str| {
        let name = line.split(':').next().unwrap_or("").trim();
        ["authorization", "x-api-key"].iter().any(|n| name.eq_ignore_ascii_case(n))
    };
    of(ADDRESS).any(|address| !matches!(address.trim().trim_end_matches('/'), "" | SERVICE))
        || of(HEADERS).any(|headers| headers.lines().any(signs))
}
/// With a plan these cost money from the first message.
fn costs_extra(row: &Value) -> bool {
    row["description"].as_str().is_some_and(|about| about.to_ascii_lowercase().contains("usage credits"))
}
pub(super) fn models(rows: &Value) -> Vec<Model> {
    let text = |v: &Value| v.as_str().unwrap_or("").trim().to_owned();
    let rows: Vec<_> = rows.as_array().into_iter().flatten().take(50).collect();
    let usual = rows.iter().find(|r| r["value"] == "default").map(|r| &r["resolvedModel"]);
    let mut found: Vec<(bool, Model)> = vec![];
    for row in &rows {
        let id = text(&row["value"]);
        // This word goes into the start of a program.
        let good = id.starts_with(|c: char| c.is_ascii_alphanumeric())
            && id.len() <= 100
            && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/@[]".contains(c));
        let twice = id == "default" && rows.iter().any(|r| r["value"] != "default" && Some(&r["resolvedModel"]) == usual);
        if !good || twice || costs_extra(row) {
            continue;
        }
        let about = text(&row["description"]);
        let mut about = about.split(" · ");
        let (short, first) = (text(&row["displayName"]), about.next().unwrap_or(""));
        // "Opus" alone does not say which one. The start of its line does.
        let long = !short.is_empty() && first.starts_with(&short) && first.len() <= 40;
        let named = |name: &str| if name.starts_with("Claude") { name.to_owned() } else { format!("Claude {name}") };
        let mut name = named(if long { first } else if short.is_empty() { &id } else { &short });
        if found.iter().any(|(_, m)| m.name == name) {
            name = named(&id);
        }
        let levels: Vec<_> = row["supportedEffortLevels"].as_array().into_iter().flatten().map(text)
            .filter(|l| !l.is_empty() && l.len() <= 20 && l.bytes().all(|b| b.is_ascii_lowercase())).take(12).collect();
        let start = ["medium", "high"].iter().find(|l| levels.iter().any(|x| x == *l)).map(|l| l.to_string());
        found.push((Some(&row["resolvedModel"]) == usual, Model {
            id,
            name,
            // The prices in it are for a key.
            description: about.filter(|part| !part.contains('$')).collect::<Vec<_>>().join(" · ").chars().take(160).collect(),
            default_level: start.or_else(|| levels.first().cloned()),
            levels,
            format: "guaranteed".into(),
            most: None,
        }));
    }
    // The first one is what a new chat starts with, so it is the program's own choice.
    found.sort_by_key(|(usual, _)| !usual);
    found.into_iter().map(|(_, m)| m).collect()
}

pub(super) struct Message<'a> {
    pub model: &'a str,
    pub level: Option<&'a str>,
    pub input: &'a str,
    pub schema: &'a Value,
    /// Who paid when the person looked last.
    pub pays: &'a Pays,
    pub until: Instant,
    pub cancel: Arc<AtomicBool>,
}
/// One message, and the plan out of its answer. `now` gets the models that it has
/// today: after an update the same short name can stand for a newer one.
pub(super) fn answer(message: &Message, progress: &Progress, now: &mut dyn FnMut(Vec<Model>)) -> Result<Value, Cause> {
    let schema = message.schema.to_string();
    let mut more = vec!["--model", message.model, "--system-prompt", crate::assistant::POLICY, "--json-schema", &schema];
    more.extend(message.level.iter().flat_map(|level| ["--effort", level]));
    let program = Program::here()?;
    // Its own file can name another address, and nothing says so. This one wins.
    let settings = program.settings(matches!(message.pays, Pays::Plan(_)));
    more.extend(["--settings", &settings]);
    let mut talk = Talk::start(&program, &more, message.until, message.cancel.clone())?;
    let hello = talk.greet()?;
    // Another plan or a key would be charged without anybody knowing.
    if pays(&hello.account, program.elsewhere(&hello.settings))? != *message.pays {
        return Err(Cause::Payer);
    }
    let models = models(&hello.models);
    // What was known before is worth more than nothing.
    if models.is_empty() {
        return Err(Cause::Silent);
    }
    now(models);
    match hello.models.as_array().into_iter().flatten().find(|row| row["value"] == message.model) {
        None => return Err(Cause::Gone),
        Some(row) if costs_extra(row) => return Err(Cause::Extra),
        Some(_) => {}
    }
    talk.send(json!({"type":"user","message":{"role":"user","content":message.input},"parent_tool_use_id":null}));
    talk.busy = true;
    let (mut closed, mut written) = (false, 0);
    let (mut why, mut again) = (String::new(), None);
    while let Some(event) = talk.next()? {
        if a_hook(&event) {
            return Err(talk.stop());
        }
        match event["type"].as_str().unwrap_or("") {
            "system" => match event["subtype"].as_str().unwrap_or("") {
                "init" if only_answers(&event) => closed = true,
                "init" => return Err(talk.stop()),
                // The switches forbid this, but a company's settings win over them.
                "model_fallback" => {
                    talk.cut();
                    return Err(match event["trigger"].as_str() {
                        Some("model_not_found") => Cause::Gone,
                        Some("last_resort") => Cause::NotAllowed,
                        _ => Cause::Busy,
                    });
                }
                "model_refusal_fallback" | "model_refusal_no_fallback" => {
                    talk.cut();
                    return Err(Cause::Declined);
                }
                // It would be silent for longer than anybody waits.
                "api_retry" if event["retry_delay_ms"].as_f64().is_some_and(|ms| ms > 15_000.0) => {
                    return Err(cause(event["error_status"].as_u64(), event["error"].as_str().unwrap_or(""), again))
                }
                _ => {}
            },
            // It asks Studio for something, and there is nothing it may ask for.
            "control_request" => return Err(talk.stop()),
            "stream_event" => {
                let part = &event["event"];
                if uses_a_tool(&part["content_block"]) {
                    return Err(talk.stop());
                }
                match part["type"].as_str().unwrap_or("") {
                    // A second try starts from the beginning.
                    "content_block_start" => written = 0,
                    "content_block_delta" => {
                        let now = part["delta"]["partial_json"].as_str().map_or(0, |t| t.chars().count());
                        written += now;
                        if written > MAX_TEXT {
                            return Err(Cause::TooLong);
                        }
                        // Counts only. The text itself is checked first.
                        if now > 0 {
                            progress(json!({"type":"model_delta","characters":now,"total_characters":written}));
                        }
                    }
                    _ => {}
                }
            }
            "assistant" => {
                let mut parts = event["message"]["content"].as_array().into_iter().flatten();
                if parts.any(uses_a_tool) {
                    return Err(talk.stop());
                }
                why = event["error"].as_str().unwrap_or("").to_owned();
            }
            "rate_limit_event" if event["rate_limit_info"]["status"] == "rejected" => {
                again = event["rate_limit_info"]["resetsAt"].as_i64();
            }
            "result" => {
                talk.busy = false;
                return match outcome(&event, &why, again) {
                    // Without its list of tools nobody knows what it did.
                    Ok(_) if !closed => Err(talk.stop()),
                    result => result,
                };
            }
            _ => {}
        }
    }
    talk.busy = false;
    Err(Cause::Broken)
}
/// The list that it gives before it asks its service anything.
pub(super) fn only_answers(init: &Value) -> bool {
    let none = |name: &str| match &init[name] {
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Null => true,
        _ => false,
    };
    let tools = init["tools"].as_array();
    // Its own ones, which are a part of it.
    let built_in = |plugin: &Value| plugin["source"].as_str().is_some_and(|s| s.ends_with("@builtin"));
    tools.is_some_and(|t| t.iter().all(|t| t == ANSWER))
        && ["mcp_servers", "skills", "agents", "memory_paths"].into_iter().all(none)
        && (init["plugins"].is_null() || init["plugins"].as_array().is_some_and(|p| p.iter().all(built_in)))
        && (init["output_style"].is_null() || init["output_style"] == "default")
}
fn uses_a_tool(part: &Value) -> bool {
    part["type"].as_str().is_some_and(|t| t.ends_with("tool_use")) && part["name"] != ANSWER
}
fn outcome(end: &Value, why: &str, again: Option<i64>) -> Result<Value, Cause> {
    let stopped = match end["stop_reason"].as_str() {
        Some("refusal") => Some(Cause::Declined),
        Some("max_tokens" | "model_context_window_exceeded") => Some(Cause::TooLong),
        _ => None,
    };
    if end["is_error"] == true || end["subtype"] != "success" {
        return Err(match end["subtype"].as_str() {
            Some("error_max_structured_output_retries") => Cause::Format,
            _ => stopped.unwrap_or_else(|| cause(end["api_error_status"].as_u64(), why, again)),
        });
    }
    let plan = end["structured_output"].clone();
    if plan.is_object() { Ok(plan) } else { Err(stopped.unwrap_or(Cause::Format)) }
}
/// Its own words can hold account details, so only its fixed words are read.
fn cause(status: Option<u64>, why: &str, again: Option<i64>) -> Cause {
    match (why, status) {
        // It calls this one the same when only the model is refused.
        ("authentication_failed", Some(403)) => Cause::NotAllowed,
        ("authentication_failed" | "oauth_org_not_allowed" | "cloud_credential_error", _) => Cause::SignedOut,
        ("billing_error" | "account_on_hold", _) => Cause::NoCredit,
        ("rate_limit", _) => Cause::Limit(again),
        ("model_not_found", _) => Cause::Gone,
        ("max_output_tokens", _) => Cause::TooLong,
        ("invalid_request", _) => Cause::Rejected,
        ("overloaded", _) => Cause::Busy,
        (_, Some(401)) => Cause::SignedOut,
        (_, Some(402)) => Cause::NoCredit,
        (_, Some(403)) => Cause::NotAllowed,
        (_, Some(404)) => Cause::Gone,
        (_, Some(429)) => Cause::Limit(again),
        (_, Some(400..=499)) => Cause::Rejected,
        (_, Some(_)) => Cause::Busy,
        ("server_error" | "unknown", None) => Cause::Offline,
        _ => Cause::Broken,
    }
}

/// There is no key here and the person signs in elsewhere, so most are said
/// differently.
pub(super) fn sentence(cause: Cause) -> String {
    match cause {
        Cause::Missing => "Claude Code is not on this PC any more. Install it again, or choose another model.",
        Cause::Old => "Claude Code needs an update before Studio can use it. Update it, then try again.",
        Cause::Silent => "Claude Code did not answer. Open it once in its own window, then try again.",
        Cause::SignedOut | Cause::Refused => "Claude Code is not signed in. Open it, sign in there, then try again.",
        Cause::Payer => "Claude Code now uses another plan or key than before. Nothing was sent. Check it in Settings, or choose another model.",
        Cause::Extra => "This model now costs extra on top of your Claude plan. Nothing was sent. Choose another model.",
        Cause::Managed => "Your organization manages Claude Code on this PC, so Studio cannot use it. Choose another model.",
        Cause::Open => "Claude Code had more than its answer turned on, so Studio stopped it. Nothing was changed.",
        Cause::NotAllowed => "Claude Code may not use this model with your sign-in. Choose another model, or sign in again there.",
        Cause::Gone => "This model is not in Claude Code any more. Choose another.",
        Cause::NoCredit => "Your Claude account has no credit left or is on hold. Nothing was changed.",
        Cause::Offline | Cause::Moved => "Claude Code could not reach its service. Check your connection.",
        Cause::Limit(again) => return limit(again, &chrono::Local::now()),
        _ => return cause.sentence("Claude Code"),
    }
    .into()
}
pub(super) fn limit<T: chrono::TimeZone>(again: Option<i64>, now: &chrono::DateTime<T>) -> String
where
    T::Offset: std::fmt::Display,
{
    let at = again.and_then(|at| now.timezone().timestamp_opt(at, 0).single()).filter(|at| at > now);
    match at {
        Some(at) => format!("You've reached your Claude limit. It resets {}.", clock(&at, now)),
        None => "You've reached your Claude limit. Try again later, or choose another model.".into(),
    }
}
