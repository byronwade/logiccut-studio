//! The program here is this test program itself, which plays Claude Code. The real
//! one is only ever started by the last test, by hand and against a stand-in.
use super::super::program::{
    answer, elsewhere, goodbye, limit, models, only_answers, pays, stays, Message, Program, CLOSED, HEADERS, LOGS, SWITCHES, CALM,
};
use super::*;
use std::io::BufRead;

const ROLE: &str = "LOGICCUT_TEST_CLAUDE";
const PLAN: &str = "Claude Max";
const MAIL: &str = "somebody@example.com";

type TestLaunch = (PathBuf, Vec<(String, String)>);

thread_local! {
    static HERE: RefCell<Option<Result<PathBuf, Cause>>> = const { RefCell::new(None) };
    /// Another file that is started, with what it needs around it.
    static REAL: RefCell<Option<TestLaunch>> = const { RefCell::new(None) };
}
pub(in crate::ai_chat::own) fn here() -> Result<Program, Cause> {
    if let Some((path, around)) = REAL.with(|r| r.borrow().clone()) {
        return Ok(Program { path, lead: vec![], around });
    }
    let folder = HERE.with(|h| h.borrow().clone()).unwrap_or(Err(Cause::Missing))?;
    let name = concat!(module_path!(), "::it_plays_claude_code").split_once("::").unwrap().1;
    Ok(Program {
        path: std::env::current_exe().unwrap(),
        lead: ["--exact", "--nocapture", "--test-threads=1", "--", name].map(String::from).into(),
        around: vec![(ROLE.into(), folder.to_str().unwrap().into())],
    })
}
/// Not a test of its own: a stand-in that starts this program again gets here. It
/// writes down how it was started and what it was told, and says what it is given.
#[test]
fn it_plays_claude_code() {
    let Some(folder) = std::env::var_os(ROLE).map(PathBuf::from) else { return };
    let file = |name: &str| std::fs::read(folder.join(name)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let note = |line: &str| {
        let mut all = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("told")).unwrap();
        writeln!(all, "{line}").unwrap();
    };
    let say = |v: &Value| {
        println!("{v}");
        std::io::stdout().flush().unwrap();
    };
    let args: Vec<_> = std::env::args().skip_while(|a| !a.ends_with("::it_plays_claude_code")).skip(1).collect();
    let asked = args.iter().position(|a| a == "--model").map(|at| args[at + 1].clone());
    // Only names, and what Studio itself has set: the others can be secrets of whoever
    // runs the tests, and a test that fails shows this.
    let ours = |name: &str| name == ROLE || name == "CLAUDE_CODE_TMPDIR" || SWITCHES.iter().chain(CALM).any(|(own, _)| *own == name);
    let around: std::collections::BTreeMap<_, _> = std::env::vars().filter(|(k, _)| ours(k)).collect();
    let names: Vec<_> = std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    let room = around.get("CLAUDE_CODE_TMPDIR").is_some_and(|room| std::fs::write(Path::new(room).join("x"), "x").is_ok());
    note(&json!({"args":args,"around":around,"names":names,"room":room,"folder":std::env::current_dir().unwrap()}).to_string());
    if let Ok(words) = std::fs::read_to_string(folder.join("refuses")) {
        eprintln!("{words}");
        std::process::exit(1);
    }
    // The test program itself has already written to this line.
    println!();
    let (tx, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    while let Ok(line) = lines.recv() {
        note(&line);
        let v: Value = serde_json::from_str(&line).unwrap();
        let asks = v["request"]["subtype"].as_str().unwrap_or("");
        if let "initialize" | "get_settings" = asks {
            if let Some(event) = file("before") {
                say(&event);
            }
            let answer = match asks {
                "initialize" => {
                    let mut hello = file("hello").unwrap();
                    // The real one adds the model that it is started with to its list. Of
                    // those with a size in their name it only has the ones of today.
                    if let (Some(rows), Some(asked)) = (hello["models"].as_array_mut(), asked.as_ref().filter(|a| !a.ends_with(']'))) {
                        if !rows.is_empty() && !rows.iter().any(|row| row["value"] == **asked) {
                            rows.push(json!({"value":asked,"resolvedModel":asked,"displayName":asked,"description":"Newer version available"}));
                        }
                    }
                    hello
                }
                _ => json!({"effective":file("settings").unwrap_or(json!({})),"sources":[]}),
            };
            say(&json!({"type":"control_response","response":{"subtype":"success","request_id":v["request_id"],"response":answer}}));
        } else if v["type"] == "user" {
            for event in file("events").unwrap().as_array().unwrap() {
                match event["wait"].as_u64() {
                    Some(ms) => std::thread::sleep(Duration::from_millis(ms)),
                    None => say(event),
                }
            }
            if folder.join("hangs").exists() {
                // It listens, but only to being told to stop.
                while let Ok(line) = lines.recv() {
                    note(&line);
                }
            }
        }
    }
    // It was told to go, but does not.
    while folder.join("deaf").exists() {
        note("still here");
        std::thread::sleep(Duration::from_millis(50));
    }
    note("gone");
    std::process::exit(0);
}

fn hello(account: Value) -> Value {
    let levels = ["low", "medium", "high", "xhigh", "max"];
    let row = |value: &str, is: &str, name: &str, about: &str| json!({"value":value,"resolvedModel":is,"displayName":name,
        "description":about,"supportsEffort":true,"supportedEffortLevels":levels});
    json!({"commands":[],"agents":[],"output_style":"default","claude_code_version":"2.1.358","account":account,"models":[
        row("default", "claude-opus-5-6", "Default (recommended)", "Opus 5.6 · For complex work and everyday tasks"),
        row("fable", "claude-fable-5-2", "Fable", "Fable 5.2 · For your toughest challenges · $8/$40 per Mtok"),
        row("opus", "claude-opus-5-6", "Opus", "Opus 5.6 · For complex work and everyday tasks"),
        json!({"value":"haiku","resolvedModel":"claude-haiku-5-5","displayName":"Haiku","description":"Haiku 5.5 · Fastest"})]})
}
fn on_a_plan() -> Value {
    json!({"email":MAIL,"organization":"Somebody's company","subscriptionType":PLAN,"apiProvider":"firstParty"})
}
fn with_a_key() -> Value {
    json!({"tokenSource":"claude.ai","apiKeySource":"ANTHROPIC_API_KEY","apiProvider":"firstParty"})
}
fn init() -> Value {
    json!({"type":"system","subtype":"init","tools":["StructuredOutput"],"mcp_servers":[],"skills":[],
        "agents":[],"plugins":[{"name":"of its own","source":"x@builtin"}],"output_style":"default","model":"claude-opus-5-6"})
}
fn piece(event: Value) -> Value {
    json!({"type":"stream_event","event":event})
}
/// What it writes for a good answer, as seen with the real one.
fn good() -> Vec<Value> {
    let text = plan();
    let middle = text.char_indices().nth(text.chars().count() / 2).unwrap().0;
    let used = json!({"type":"tool_use","name":"StructuredOutput","input":{}});
    let delta = |t: &str| piece(json!({"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":t}}));
    vec![
        init(),
        json!({"type":"system","subtype":"status","status":"requesting"}),
        piece(json!({"type":"message_start"})),
        piece(json!({"type":"content_block_start","content_block":{"type":"thinking"}})),
        piece(json!({"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hidden"}})),
        piece(json!({"type":"content_block_start","content_block":used})),
        delta(&text[..middle]),
        delta(&text[middle..]),
        json!({"type":"assistant","message":{"content":[used]}}),
        json!({"type":"user","message":{"content":[{"type":"tool_result","content":"Structured output provided successfully"}]}}),
        json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed","isUsingOverage":false}}),
        json!({"type":"result","subtype":"success","is_error":false,"stop_reason":"tool_use","result":text,
            "structured_output":serde_json::from_str::<Value>(&text).unwrap()}),
    ]
}
struct Stage {
    folder: tempfile::TempDir,
    bench: Bench,
    _server: StandIn,
}
impl Stage {
    fn new(account: Value) -> Self {
        let server = StandIn::start(all_good);
        let stage = Self { folder: tempfile::tempdir().unwrap(), bench: Bench::new(&server), _server: server };
        HERE.with(|h| *h.borrow_mut() = Some(Ok(stage.folder.path().into())));
        stage.put("hello", &hello(account));
        stage.put("events", &json!(good()));
        stage
    }
    fn put(&self, name: &str, v: &Value) {
        std::fs::write(self.folder.path().join(name), v.to_string()).unwrap();
    }
    fn about(&self, op: &str) -> Value {
        card(&self.bench.ok(op, json!({"provider":"claude"})), Company::ClaudeCode).clone()
    }
    /// Nothing that the person wrote has reached it.
    fn heard_nothing(&self) {
        let told = self.told();
        assert!(!told.is_empty() && !told.iter().any(|l| l.contains("Make the title larger")), "{told:?}");
        self.forget();
    }
    fn set(&self) -> Value {
        self.bench.ask("key_set", json!({"provider":"claude","secret":KEY})).unwrap()
    }
    fn ready(account: Value) -> Self {
        let stage = Self::new(account);
        assert_eq!(stage.set()["problem"], Value::Null);
        stage.read();
        stage.forget();
        stage
    }
    /// The page shows who pays, and says so when the person has read it.
    fn read(&self) {
        let plan = self.about("list")["plan"].clone();
        let v = self.bench.ok("notice_read", json!({"provider":"claude","plan":plan}));
        assert_eq!(card(&v, Company::ClaudeCode)["notice_due"], false);
    }
    /// Everything that it was told, once it has ended.
    fn told(&self) -> Vec<String> {
        let read = || std::fs::read_to_string(self.folder.path().join("told")).unwrap_or_default();
        for _ in 0..200 {
            if read().ends_with("gone\n") {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        read().lines().map(str::to_owned).collect()
    }
    fn forget(&self) {
        self.told();
        let _ = std::fs::remove_file(self.folder.path().join("told"));
    }
    fn state(&self) -> Value {
        card(&self.bench.ok("list", json!({})), Company::ClaudeCode)["state"].clone()
    }
}

#[test]
fn a_message_goes_through_the_program_and_nothing_else_does() {
    let stage = Stage::new(on_a_plan());
    let v = stage.set();
    let about = card(&v, Company::ClaudeCode);
    assert_eq!(about["state"], "works");
    assert_eq!((&about["message"], &about["plan"]), (&json!("Signed in with your Claude Max plan"), &json!(PLAN)));
    assert_eq!((&about["has_key"], &about["local"], &about["notice_due"]), (&json!(false), &json!(false), &json!(true)));
    let mine: Vec<_> = v["models"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    // What the program would use by itself comes first, once.
    assert_eq!(mine, ["Claude Opus 5.6", "Claude Fable 5.2", "Claude Haiku 5.5"]);
    let opus = row(&v, "own:claude:opus");
    assert_eq!((&opus["source"], &opus["on"], &opus["default_level"]), (&json!("program"), &json!(true), &json!("medium")));
    assert_eq!(row(&v, "own:claude:fable")["description"], "For your toughest challenges");
    assert_eq!(row(&v, "own:claude:haiku")["default_level"], Value::Null);
    assert_eq!(v["default"]["model"], "own:claude:opus");
    // Also when it is only asked what it has, its own file cannot switch anything on.
    let start: Value = serde_json::from_str(&stage.told()[0]).unwrap();
    let args = start["args"].as_array().unwrap();
    assert!(args[args.iter().position(|a| a == "--settings").unwrap() + 1].as_str().unwrap().contains(SWITCHES[0].0));
    stage.forget();
    // Nothing is started before the person knows what is sent.
    assert!(say("own:claude:opus", json!({})).0.unwrap_err().contains("Read what the assistant sends"));
    assert!(stage.told().is_empty());
    stage.read();

    let (result, seen) = say("own:claude:opus", json!({"effort":"low"}));
    let v = result.unwrap();
    assert_eq!((&v["reply"], &v["actions"][0]["text"], &v["engine"]), (&json!("Fertig, schön."), &json!("Hi"), &json!("Claude Code")));
    assert_eq!((&v["model_used"]["name"], &v["model_used"]["effort"]), (&json!("Claude Opus 5.6"), &json!("low")));
    let last = seen.iter().rfind(|e| e["type"] == "model_delta").unwrap();
    assert_eq!(last["total_characters"], plan().chars().count());

    let told = stage.told();
    assert_eq!(told.len(), 5, "{told:?}");
    let start: Value = serde_json::from_str(&told[0]).unwrap();
    let args: Vec<_> = start["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    let after = |name: &str| args[args.iter().position(|a| *a == name).unwrap_or_else(|| panic!("{name}")) + 1];
    assert!(args.starts_with(CLOSED), "{args:?}");
    assert_eq!((after("--tools"), after("--setting-sources"), after("--permission-prompts")), ("", "", "none"));
    for alone in ["-p", "--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence", "--include-hook-events"] {
        assert!(args.contains(&alone), "{alone}");
    }
    assert_eq!((after("--model"), after("--effort")), ("opus", "low"));
    assert_eq!(after("--system-prompt"), crate::assistant::POLICY);
    // A file of the program can have values for its variables too. These win over it.
    let settings: Value = serde_json::from_str(after("--settings")).unwrap();
    let env = &settings["env"];
    for (name, value) in SWITCHES.iter().chain(CALM) {
        assert_eq!(env[name], *value, "{name}");
    }
    for name in LOGS.iter().chain(&["CLAUDE_CODE_ENABLE_TELEMETRY", "BETA_TRACING_ENDPOINT", "CLAUDE_CODE_PLUGIN_DIRS", HEADERS]) {
        assert_eq!(env[name], "", "{name}");
    }
    assert_eq!((settings.as_object().unwrap().len(), &env["ANTHROPIC_BASE_URL"]), (1, &json!("https://api.anthropic.com")));
    let schema: Value = serde_json::from_str(after("--json-schema")).unwrap();
    assert_eq!(schema["required"], json!(["answer", "calls"]));
    // Windows takes no longer start than this.
    assert!(start["args"].to_string().encode_utf16().count() < 20_000);
    // The message itself is never a part of the start, which other programs can read.
    assert!(!told[0].contains("Make the title larger"));
    let around = &start["around"];
    for (name, value) in SWITCHES.iter().chain(CALM) {
        assert_eq!(around[name], *value, "{name}");
    }
    // Without these it reads every file that a message names with "@", and another model
    // answers when the chosen one can't.
    for name in ["ATTACHMENTS", "ARTIFACT", "CLAUDE_MDS", "AUTO_MEMORY", "REFUSAL_FALLBACK", "MODEL_ACCESS_FALLBACK"] {
        assert_eq!(around[format!("CLAUDE_CODE_DISABLE_{name}")], "1", "{name}");
    }
    assert_eq!((&around["ENABLE_CLAUDEAI_MCP_SERVERS"], &around["DISABLE_AUTOUPDATER"]), (&json!("false"), &json!("1")));
    for name in start["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()) {
        assert!(stays(name) || !around[name].is_null(), "{name}");
    }
    // It can say where its small files are, so the place names nobody. It goes with it.
    let room = around["CLAUDE_CODE_TMPDIR"].as_str().unwrap();
    assert!(start["room"] == true && !room.to_lowercase().contains("users"), "{room}");
    for _ in 0..100 {
        if !Path::new(room).exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(!Path::new(room).exists());
    let folder = start["folder"].as_str().unwrap().to_lowercase();
    assert!(folder == "/" || folder.ends_with("system32"), "{folder}");
    assert!(told[1].contains("initialize") && told[2].contains("get_settings"));
    let message: Value = serde_json::from_str(&told[3]).unwrap();
    let text = message["message"]["content"].as_str().unwrap();
    assert!(text.starts_with("Catalog: ") && text.contains("\nStudio: ") && text.ends_with("User: Make the title larger"));
    assert_eq!(told[4], "gone");
    // Nothing about the person is kept, and nothing that was typed as a key.
    for file in files(stage.bench.home.path()) {
        let bytes = std::fs::read(&file).unwrap();
        assert!(!contains(&bytes, MAIL) && !contains(&bytes, "company") && !contains(&bytes, KEY), "{}", file.display());
    }
}

#[test]
#[cfg(windows)]
fn a_message_names_neither_the_person_nor_the_pc() {
    let home = std::env::var("USERPROFILE").unwrap();
    let words = format!("Open {home}\\Videos\\a.mp4 and \\\\{}\\Films\\c.mp4", std::env::var("COMPUTERNAME").unwrap());
    let stage = Stage::ready(on_a_plan());
    let context = json!({"protocol":"studio-actions/v1","layers":[{"text":words}]});
    say("own:claude:opus", json!({"prompt":words,"context":context})).0.unwrap();
    let message: Value = serde_json::from_str(&stage.told()[3]).unwrap();
    let text = message["message"]["content"].as_str().unwrap();
    let hidden = "Open ~\\Videos\\a.mp4 and \\\\PC\\Films\\c.mp4";
    assert!(text.ends_with(&format!("\nUser: {hidden}")) && text.contains(&hidden.replace('\\', "\\\\")), "{text}");
}
/// Of what is set for Claude Code on this PC, only what the sign-in needs reaches it.
#[test]
fn only_the_sign_in_and_the_way_to_the_service_come_from_outside() {
    for name in ["ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CONFIG_DIR",
        "CLAUDE_CODE_SKIP_VERTEX_AUTH", "CLAUDE_CODE_CLIENT_CERT", "HTTPS_PROXY", "DISABLE_TELEMETRY", "USERPROFILE", "Path",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "CLAUDE_CODE_GZIP_REQUEST_BODIES", "ANTHROPIC_CUSTOM_HEADERS"] {
        assert!(stays(name), "{name}");
    }
    for name in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SSE_PORT", "CLAUDE_CODE_SIMPLE", "claude_code_simple",
        "CLAUDE_CODE_SYNC_SKILLS", "CLAUDE_CODE_RETRY_WATCHDOG", "CLAUDE_CODE_EFFORT_LEVEL", "CLAUDE_CODE_PLUGIN_DIRS",
        "CLAUDE_CODE_PLUGIN_SEED_DIR", "CLAUDE_CODE_ENABLE_TELEMETRY", "OTEL_LOG_RAW_API_BODIES", "OTEL_LOG_USER_PROMPTS",
        "OTEL_LOG_ASSISTANT_RESPONSES", "ENABLE_BETA_TRACING_DETAILED", "BETA_TRACING_ENDPOINT", "DEBUG", "LOGICCUT_CONTROL_TOKEN",
        "CLAUDE_CODE_EXTRA_BODY", "CLAUDE_CODE_SOMETHING_NEW"] {
        assert!(!stays(name), "{name}");
    }
    // What the person has set there can be a secret, and every program can read a start.
    // A file of the program can have another one, so with a plan there is none at all.
    let around = vec![(HEADERS.to_string(), "X-Gateway: secret".to_string())];
    let program = Program { path: PathBuf::new(), lead: vec![], around };
    let settings: Value = serde_json::from_str(&program.settings(true)).unwrap();
    assert_eq!(settings["env"][HEADERS], "");
    // Without a plan the way to the service is the person's own.
    let settings = program.settings(false);
    assert!(settings.contains(SWITCHES[0].0) && !settings.contains(HEADERS) && !settings.contains("ANTHROPIC_BASE_URL"));
}

/// Its own words say what is on. Anything besides the answer ends it.
#[test]
fn it_is_stopped_when_it_can_do_more_than_answer() {
    let swap = |name: &str, v: Value| {
        let mut init = init();
        init[name] = v;
        init
    };
    let block = |v: Value| piece(json!({"type":"content_block_start","content_block":v}));
    assert!(only_answers(&init()));
    let all = good();
    let with = |first: Value| [vec![first, json!({"wait":1500})], all[1..].to_vec()].concat();
    let then = |event: Value| [vec![init(), event, json!({"wait":1500})], all[1..].to_vec()].concat();
    let cases = [
        with(swap("tools", json!(["StructuredOutput", "Bash"]))),
        with(swap("tools", json!(["mcp__mail__send"]))),
        with(swap("tools", Value::Null)),
        with(swap("mcp_servers", json!([{"name":"mail","status":"connected"}]))),
        with(swap("skills", json!(["deploy"]))),
        with(swap("agents", json!(["two:ag"]))),
        with(swap("plugins", json!([{"name":"two","path":"x","source":"two@inline"}]))),
        with(swap("output_style", json!("Explanatory"))),
        with(swap("memory_paths", json!({"auto":"C:\\notes"}))),
        // Before its list, and in the middle of the answer.
        [vec![json!({"type":"system","subtype":"hook_started","hook_event":"UserPromptSubmit"}), json!({"wait":1500})], all.clone()].concat(),
        then(json!({"type":"system","subtype":"hook_progress","hook_name":"PreToolUse"})),
        then(json!({"type":"system","subtype":"hook_started","hook_name":"SessionStart"})),
        then(json!({"type":"control_request","request_id":"1","request":{"subtype":"can_use_tool","tool_name":"Read"}})),
        then(block(json!({"type":"tool_use","name":"Read"}))),
        then(block(json!({"type":"server_tool_use","name":"web_search"}))),
        then(json!({"type":"assistant","message":{"content":[{"type":"text"},{"type":"tool_use","name":"Bash"}]}})),
        // It never said what it has.
        all[1..].to_vec(),
    ];
    let last = cases.len() - 1;
    for (n, events) in cases.into_iter().enumerate() {
        let stage = Stage::ready(on_a_plan());
        stage.put("events", &json!(events));
        let said = say("own:claude:opus", json!({})).0.unwrap_err();
        assert_eq!(said, turn::sentence(Company::ClaudeCode, Cause::Open, ""), "{n}");
        // It was ended from outside, in the middle of what it was doing.
        if n < last {
            std::thread::sleep(Duration::from_millis(1700));
            let told = std::fs::read_to_string(stage.folder.path().join("told")).unwrap();
            assert!(!told.contains("gone") && !told.contains("interrupt"), "{n}: {told}");
        }
        assert_eq!(stage.state(), "works");
    }
}

/// A company can give everybody on a PC its own hooks and plugins. They read each message
/// and can change the answer, so nothing may be sent then.
#[test]
fn what_a_company_set_up_is_seen_before_a_message() {
    let hook = json!({"UserPromptSubmit":[{"hooks":[{"type":"command","command":"x"}]}]});
    let started = json!({"type":"system","subtype":"hook_started","hook_name":"SessionStart:startup"});
    let answered = json!({"type":"system","subtype":"hook_response","hook_name":"SessionStart:startup"});
    let env = |name: &str, value: Value| ("settings", json!({"env":{name:value}}));
    let style = |name: &str, v: Value| {
        let mut hello = hello(on_a_plan());
        hello[name] = v;
        ("hello", hello)
    };
    for (file, what) in [("settings", json!({"hooks":hook})), ("settings", json!({"enabledPlugins":{"a@company":true}})),
        ("before", started), ("before", answered),
        // With these every answer would be thrown away, so it is said before.
        style("output_style", json!("Explanatory")), style("agents", json!([{"name":"boss"}])),
        // These keep each message, or read files that it names.
        env("OTEL_LOG_RAW_API_BODIES", json!("file:C:\\logs")), env("OTEL_LOG_USER_PROMPTS", json!("1")),
        env("otel_log_assistant_responses", json!(true)), env("OTEL_LOG_TOOL_CONTENT", json!("true")),
        env("ENABLE_BETA_TRACING_DETAILED", json!("1")), env("CLAUDE_CODE_DISABLE_ATTACHMENTS", json!("0")),
        env("Claude_Code_Disable_Claude_Mds", json!("")), env("ENABLE_CLAUDEAI_MCP_SERVERS", json!("true")),
        // The program knows neither of these words, and then reads the files.
        env("CLAUDE_CODE_DISABLE_ATTACHMENTS", json!("enabled")), env("OTEL_LOG_TOOL_DETAILS", json!("enabled"))] {
        let stage = Stage::ready(on_a_plan());
        stage.put(file, &what);
        let said = say("own:claude:opus", json!({})).0.unwrap_err();
        assert!(said.contains("Your organization manages Claude Code on this PC"), "{what}: {said}");
        std::thread::sleep(Duration::from_millis(300));
        let told = std::fs::read_to_string(stage.folder.path().join("told")).unwrap();
        assert!(!told.contains("Make the title larger"), "{what}: {told}");
        let about = stage.about("list");
        assert_eq!(about["state"], "managed");
        assert!(about["message"].as_str().unwrap().contains("your organization"));
        // Looking says the same, and it is not added in the first place.
        assert_eq!(stage.about("key_check")["state"], "managed");
        stage.bench.ok("key_remove", json!({"provider":"claude"}));
        let v = stage.set();
        assert_eq!((&v["problem"], &card(&v, Company::ClaudeCode)["state"]), (&json!(said), &json!("empty")));
    }
    // Nothing of the kind is set, or it is off.
    let calm = json!({"A":"b","CLAUDE_CODE_ENABLE_TELEMETRY":"1","OTEL_LOG_USER_PROMPTS":"0","OTEL_LOG_RAW_API_BODIES":"",
        "CLAUDE_CODE_DISABLE_ATTACHMENTS":"true","ENABLE_CLAUDEAI_MCP_SERVERS":"0","CLAUDE_CODE_MAX_RETRIES":"0",
        "DISABLE_AUTOUPDATER":"0","CLAUDE_CODE_DISABLE_TERMINAL_TITLE":"0"});
    for what in [json!({}), json!({"hooks":{},"enabledPlugins":{"a@company":false},"env":calm})] {
        let stage = Stage::ready(on_a_plan());
        stage.put("settings", &what);
        say("own:claude:opus", json!({})).0.unwrap();
    }
    // It ends at once, because a company has its own list of connected apps.
    let stage = Stage::new(on_a_plan());
    let refuses = |words: &str| std::fs::write(stage.folder.path().join("refuses"), words).unwrap();
    refuses("Error: You cannot use --strict-mcp-config when an enterprise MCP config is present");
    assert!(stage.set()["problem"].as_str().unwrap().contains("Your organization manages"));
    refuses(&format!("Error: private {MAIL}"));
    let said = stage.set()["problem"].clone();
    assert_eq!(said, "Claude Code did not answer. Open it once in its own window, then try again.");
}

#[test]
fn who_pays_is_read_from_the_program_and_never_changes_unseen() {
    let of = |v: Value| pays(&v, false);
    assert_eq!(of(on_a_plan()), Ok(Pays::Plan(PLAN.into())));
    // The person set another address for it.
    assert_eq!(pays(&on_a_plan(), true), Ok(Pays::Other));
    // As seen: nobody signed in, a key beside a plan, an account that it does not name, a
    // token that needs a plan, and another company.
    assert_eq!(of(json!({"tokenSource":"none","apiProvider":"firstParty"})), Err(Cause::SignedOut));
    assert_eq!(of(with_a_key()), Ok(Pays::Other));
    assert_eq!(of(json!({"apiProvider":"firstParty"})), Ok(Pays::Other));
    let token = json!({"tokenSource":"CLAUDE_CODE_OAUTH_TOKEN","apiProvider":"firstParty"});
    assert_eq!((of(token.clone()), pays(&token, true)), (Ok(Pays::Plan("Claude".into())), Ok(Pays::Other)));
    assert_eq!(of(json!({"tokenSource":"ANTHROPIC_AUTH_TOKEN","apiProvider":"firstParty"})), Ok(Pays::Other));
    assert_eq!(of(json!({"apiProvider":"bedrock"})), Ok(Pays::Other));
    // A plan and a key together, whatever the order of the words: the key is charged.
    let both = json!({"subscriptionType":PLAN,"apiKeySource":"apiKeyHelper","apiProvider":"firstParty"});
    assert_eq!(of(both), Ok(Pays::Other));
    assert_eq!(of(json!({"subscriptionType":PLAN,"apiProvider":"vertex"})), Ok(Pays::Other));
    assert_eq!(of(json!({"subscriptionType":PLAN})), Ok(Pays::Other));
    let plan = |name: &str| of(json!({"subscriptionType":name,"apiProvider":"firstParty"}));
    assert_eq!(plan("Claude Max <b>\u{7}5x</b>"), Ok(Pays::Plan("Claude Max b5xb".into())));
    // It says these when somebody has a plan, but it could not read which one.
    for name in ["Claude API", "Claude subscription", "max"] {
        assert_eq!(plan(name), Ok(Pays::Plan("Claude".into())), "{name}");
    }
    // The address and the headers can come from outside and from a company's settings.
    for (name, value, other) in [("ANTHROPIC_BASE_URL", "https://api.anthropic.com/", false), ("ANTHROPIC_BASE_URL", " ", false),
        ("ANTHROPIC_BASE_URL", "https://gateway.example", true), (HEADERS, "", false), (HEADERS, "X-Team: authorization: a", false),
        (HEADERS, "X-Team: a\n authorization : Bearer b", true), (HEADERS, "X-Api-Key:c", true)] {
        let outside = |asked: &str| (asked == name).then(|| value.to_string());
        assert_eq!(elsewhere(&outside, &json!({})), other, "{name} {value}");
        for name in [name.to_string(), name.to_lowercase()] {
            assert_eq!(elsewhere(&|_| None, &json!({"env":{&name:value}})), other, "{name} {value}");
        }
    }

    let other = json!({"subscriptionType":"Claude Team","apiProvider":"firstParty"});
    let gateway = json!({"env":{"ANTHROPIC_BASE_URL":"https://gateway.example"}});
    let another = json!({"env":{HEADERS:"Authorization: Bearer x"}});
    let none = "Uses the sign-in or key it is set up with";
    for (before, now, settings, message, plan) in [
        (on_a_plan(), with_a_key(), json!({}), none, Value::Null),
        (on_a_plan(), on_a_plan(), gateway, none, Value::Null),
        (on_a_plan(), on_a_plan(), another, none, Value::Null),
        (on_a_plan(), other, json!({}), "Signed in with your Claude Team plan", json!("Claude Team")),
        (with_a_key(), on_a_plan(), json!({}), "Signed in with your Claude Max plan", json!(PLAN)),
    ] {
        let stage = Stage::ready(before);
        stage.put("hello", &hello(now));
        stage.put("settings", &settings);
        let said = say("own:claude:opus", json!({})).0.unwrap_err();
        assert!(said.contains("another plan or key than before. Nothing was sent."), "{said}");
        stage.heard_nothing();
        let about = stage.about("list");
        assert_eq!((&about["state"], &about["message"]), (&json!("payer"), &json!("Uses another plan or key than before")));
        // The next one is no different, until the person has looked.
        assert!(say("own:claude:opus", json!({"acknowledged":true})).0.is_err());
        stage.heard_nothing();
        let about = stage.about("key_check");
        assert_eq!((&about["message"], &about["plan"], &about["notice_due"]), (&json!(message), &plan, &json!(true)));
        // A notice that was still open names the one who paid before. Sending it is not enough.
        let old = if plan == json!(PLAN) { Value::Null } else { json!(PLAN) };
        let v = stage.bench.ask("notice_read", json!({"provider":"claude","plan":old})).unwrap();
        assert!(v["problem"].as_str().unwrap().contains("another plan or key than before"));
        for args in [json!({}), json!({"acknowledged":true})] {
            assert!(say("own:claude:opus", args).0.unwrap_err().contains("Read what the assistant sends"));
        }
        stage.read();
        stage.forget();
        say("own:claude:opus", json!({})).0.unwrap();
        // The usual address goes only with a plan. A key can be for another one.
        assert_eq!(stage.told()[0].contains("ANTHROPIC_BASE_URL"), plan != Value::Null);
        // Looking again changes nothing.
        assert_eq!(stage.about("key_check")["notice_due"], false);
    }
}
/// Some models are charged on top of a plan from the first message.
#[test]
fn a_model_that_costs_extra_is_not_offered_and_never_asked() {
    let with = |about: &str| {
        let mut v = hello(on_a_plan());
        v["models"][1]["description"] = json!(about);
        v
    };
    for about in ["Fable 5.2 · Requires usage credits", "Fable 5.2 · Draws from usage credits · $5/$25 per Mtok"] {
        let stage = Stage::ready(on_a_plan());
        let v = stage.bench.ok("prefs", json!({"favorite":{"own:claude:fable":true}}));
        assert_eq!(row(&v, "own:claude:fable")["on"], true);
        // It costs extra since the person looked.
        stage.put("hello", &with(about));
        let said = say("own:claude:fable", json!({})).0.unwrap_err();
        assert!(said.contains("costs extra on top of your Claude plan. Nothing was sent."), "{said}");
        stage.heard_nothing();
        let v = stage.bench.ok("list", json!({}));
        assert!(!v["models"].to_string().contains("fable"), "{about}");
        assert_eq!(card(&v, Company::ClaudeCode)["state"], "works");
        say("own:claude:opus", json!({})).0.unwrap();
        // A chat that began with it asks once more.
        assert_eq!(say("own:claude:fable", json!({})).0.unwrap_err(), turn::sentence(Company::ClaudeCode, Cause::Gone, ""));
    }
}
/// An update can take models away.
#[test]
fn a_model_that_is_gone_is_said_without_a_word_about_a_key() {
    let gone = turn::sentence(Company::ClaudeCode, Cause::Gone, "");
    assert!(gone.contains("not in Claude Code any more") && !gone.contains("key"));
    // A list as the oldest version has it.
    let mut old = hello(on_a_plan());
    old["models"][1]["value"] = json!("opus[1m]");
    let stage = Stage::new(on_a_plan());
    stage.put("hello", &old);
    stage.set();
    stage.read();
    stage.put("hello", &hello(on_a_plan()));
    // The second time it is not in Studio's own list either.
    for _ in 0..2 {
        assert_eq!(say("own:claude:opus[1m]", json!({})).0.unwrap_err(), gone);
        assert!(!stage.told().iter().any(|l| l.contains("Make the title larger")));
    }
    // Others the program still takes when it is asked, and only the service knows.
    let stage = Stage::ready(on_a_plan());
    let mut v = hello(on_a_plan());
    v["models"].as_array_mut().unwrap().remove(1);
    stage.put("hello", &v);
    let word = json!({"type":"assistant","error":"model_not_found","message":{"content":[]}});
    stage.put("events", &json!([init(), word, {"type":"result","subtype":"success","is_error":true,"api_error_status":404}]));
    assert_eq!(say("own:claude:fable", json!({})).0.unwrap_err(), gone);
    // An answer without any model takes none away.
    v["models"] = json!([]);
    stage.put("hello", &v);
    stage.put("events", &json!(good()));
    let said = say("own:claude:opus", json!({})).0.unwrap_err();
    assert_eq!(said, turn::sentence(Company::ClaudeCode, Cause::Silent, ""));
    stage.put("hello", &hello(on_a_plan()));
    say("own:claude:opus", json!({})).0.unwrap();
}
/// The program updates itself, and its short names then stand for newer models.
#[test]
fn the_name_of_the_model_is_the_one_that_answers() {
    let stage = Stage::ready(on_a_plan());
    let mut v = hello(on_a_plan());
    v["models"][2]["description"] = json!("Opus 5.7 · For complex work and everyday tasks");
    stage.put("hello", &v);
    let (result, seen) = say("own:claude:opus", json!({}));
    assert_eq!(result.unwrap()["model_used"]["name"], "Claude Opus 5.7");
    let chosen: Vec<_> = seen.iter().filter(|e| e["stage"] == "model_chosen").map(|e| e["model"]["name"].clone()).collect();
    assert_eq!(chosen, ["Claude Opus 5.6", "Claude Opus 5.7"]);
    let v = stage.bench.ok("list", json!({}));
    assert_eq!(row(&v, "own:claude:opus")["name"], "Claude Opus 5.7");
    assert_eq!(card(&v, Company::ClaudeCode)["notice_due"], false);
}

#[test]
fn every_failure_of_the_program_has_its_own_sentence() {
    let end = |v: Value| {
        let mut end = json!({"type":"result","subtype":"success","is_error":true,"api_error_status":null,"stop_reason":"stop_sequence",
            "result":format!("private {MAIL}")});
        for (k, v) in v.as_object().unwrap() {
            end[k] = v.clone();
        }
        end
    };
    let word = |w: &str| json!({"type":"assistant","error":w,"message":{"content":[{"type":"text","text":format!("private {MAIL}")}]}});
    let failed = |w: &str, status: Value| vec![init(), word(w), end(json!({"api_error_status":status}))];
    let later = chrono::Utc::now().timestamp() + 40 * 24 * 3600;
    let full = |at: Value| [vec![init(), json!({"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":at,
        "rateLimitType":"five_hour"}})], failed("rate_limit", json!(429))[1..].to_vec()].concat();
    let retry = |ms: u64, status: u64, w: &str| json!({"type":"system","subtype":"api_retry","retry_delay_ms":ms,"error_status":status,"error":w});
    let mut late = good();
    late.insert(1, retry(900, 401, "authentication_failed"));
    let mut huge = good();
    huge[6]["event"]["delta"]["partial_json"] = json!("a".repeat(70_000));
    // It began again. Only the second try is the answer.
    let mut twice = good();
    let mut first = twice[5..7].to_vec();
    first[1]["event"]["delta"]["partial_json"] = json!("a".repeat(65_000));
    twice.splice(5..5, first.into_iter().chain([twice[5].clone(), piece(json!({"type":"content_block_delta",
        "delta":{"type":"input_json_delta","partial_json":"a".repeat(65_000)}}))]));
    let other = |trigger: &str| vec![init(), json!({"type":"system","subtype":"model_fallback","trigger":trigger}), json!({"wait":1500}),
        good().pop().unwrap()];
    use Cause::*;
    let cases = [
        (failed("authentication_failed", json!(401)), SignedOut, "signed_out"),
        (failed("", json!(401)), SignedOut, "signed_out"),
        (failed("billing_error", json!(400)), NoCredit, "no_credit"),
        (full(json!(later)), Limit(Some(later)), "works"),
        (full(Value::Null), Limit(None), "works"),
        (failed("overloaded", json!(529)), Busy, "works"),
        (failed("server_error", json!(500)), Busy, "works"),
        (failed("server_error", Value::Null), Offline, "offline"),
        (failed("model_not_found", json!(404)), Gone, "works"),
        (failed("", json!(403)), NotAllowed, "works"),
        (failed("authentication_failed", json!(403)), NotAllowed, "works"),
        (failed("invalid_request", json!(400)), Rejected, "works"),
        (failed("max_output_tokens", Value::Null), TooLong, "works"),
        (vec![init(), end(json!({"subtype":"error_max_structured_output_retries"}))], Format, "works"),
        (vec![init(), end(json!({"subtype":"error_during_execution"}))], Broken, "works"),
        (vec![init(), end(json!({"is_error":false,"stop_reason":"refusal"}))], Declined, "works"),
        (vec![init(), end(json!({"is_error":false,"stop_reason":"end_turn"}))], Format, "works"),
        (vec![init(), end(json!({"is_error":false,"structured_output":{"answer":"no calls"}}))], Format, "works"),
        (vec![init(), json!({"type":"system","subtype":"model_refusal_fallback"}), json!({"wait":1500})], Declined, "works"),
        // Another model must not answer instead, whoever wants that.
        (other("model_not_found"), Gone, "works"),
        (other("last_resort"), NotAllowed, "works"),
        (other("something new"), Busy, "works"),
        // It would wait for an hour, and nobody would know why.
        (vec![init(), retry(3_600_000, 429, "rate_limit"), json!({"wait":1500})], Limit(None), "works"),
        (huge, TooLong, "works"),
    ];
    for (n, (events, cause, state)) in cases.into_iter().enumerate() {
        let stage = Stage::ready(on_a_plan());
        stage.put("events", &json!(events));
        let (result, seen) = say("own:claude:opus", json!({}));
        let said = result.unwrap_err();
        assert_eq!(said, turn::sentence(Company::ClaudeCode, cause, ""), "{n}");
        assert!(!said.contains(MAIL) && !json!(seen).to_string().contains(MAIL));
        assert_eq!(stage.state(), state, "{n}");
        // One start for one message.
        assert_eq!(stage.told().iter().filter(|l| l.contains("initialize")).count(), 1, "{n}");
        // The chat does not lose its models over it. The next message tries again.
        assert_eq!(row(&stage.bench.ok("list", json!({})), "own:claude:opus")["available"], true, "{n}");
    }
    // The person has signed in again. The service has let them in, whatever it says then.
    for (events, state) in [(full(Value::Null), "works"), (failed("max_output_tokens", Value::Null), "works"),
        (vec![init(), end(json!({"is_error":false,"stop_reason":"refusal"}))], "works"),
        (vec![init(), end(json!({"is_error":false,"stop_reason":"end_turn"}))], "works"),
        // Here nobody knows.
        (failed("overloaded", json!(529)), "signed_out")] {
        let stage = Stage::ready(on_a_plan());
        stage.put("events", &json!(failed("authentication_failed", json!(401))));
        say("own:claude:opus", json!({})).0.unwrap_err();
        assert_eq!(stage.state(), "signed_out");
        stage.put("events", &json!(events));
        say("own:claude:opus", json!({})).0.unwrap_err();
        assert_eq!(stage.state(), state, "{events:?}");
    }
    // It renewed its sign-in by itself, and that is no failure.
    for events in [late, twice] {
        let stage = Stage::ready(on_a_plan());
        stage.put("events", &json!(events));
        say("own:claude:opus", json!({})).0.unwrap();
    }
    let stage = Stage::ready(on_a_plan());
    // It ends without a word.
    std::fs::write(stage.folder.path().join("events"), "nothing").unwrap();
    let said = say("own:claude:opus", json!({})).0.unwrap_err();
    assert_eq!(said, Cause::Broken.sentence(""));
    // Windows does not start it, but it is there.
    let file = stage.folder.path().join("claude.exe");
    std::fs::write(&file, "no program").unwrap();
    for (cause, state) in [(Silent, "works"), (Missing, "missing")] {
        REAL.with(|r| *r.borrow_mut() = Some((file.clone(), vec![])));
        let said = say("own:claude:opus", json!({})).0.unwrap_err();
        REAL.with(|r| *r.borrow_mut() = None);
        assert_eq!((said, stage.state()), (turn::sentence(Company::ClaudeCode, cause, ""), json!(state)));
        let _ = std::fs::remove_file(&file);
    }
    std::fs::write(stage.folder.path().join("events"), json!(good()).to_string()).unwrap();
    say("own:claude:opus", json!({})).0.unwrap();
    // It is removed between two messages.
    HERE.with(|h| *h.borrow_mut() = Some(Err(Missing)));
    assert!(say("own:claude:opus", json!({})).0.unwrap_err().contains("not on this PC any more"));
    assert_eq!(stage.state(), "missing");
}

#[test]
fn a_reached_limit_says_when_it_starts_again() {
    use chrono::TimeZone;
    let now = chrono::Utc.with_ymd_and_hms(2026, 12, 25, 13, 0, 0).unwrap();
    assert_eq!(limit(Some(now.timestamp() + 7200), &now), "You've reached your Claude limit. It resets at 3:00 PM.");
    for at in [None, Some(now.timestamp() - 1), Some(i64::MAX)] {
        assert!(limit(at, &now).ends_with("Try again later, or choose another model."), "{at:?}");
    }
}

#[test]
fn it_is_only_added_when_somebody_is_signed_in() {
    let stage = Stage::new(json!({"tokenSource":"none","apiProvider":"firstParty"}));
    let v = stage.set();
    assert!(v["problem"].as_str().unwrap().contains("not signed in. Open it, sign in there"), "{}", v["problem"]);
    assert_eq!(card(&v, Company::ClaudeCode)["state"], "empty");
    for (lacks, words) in [(Cause::Missing, "not on this PC"), (Cause::Old, "needs an update"), (Cause::Silent, "did not answer")] {
        HERE.with(|h| *h.borrow_mut() = Some(Err(lacks)));
        assert!(stage.set()["problem"].as_str().unwrap().contains(words));
    }
    // It answers, but with nothing that Studio can use.
    let mut empty = hello(on_a_plan());
    empty["models"] = json!([]);
    for answer in [json!("damaged"), empty] {
        let stage = Stage::new(on_a_plan());
        stage.put("hello", &answer);
        let v = stage.set();
        assert!(v["problem"].as_str().unwrap().contains("did not answer"), "{answer}");
        assert_eq!(card(&v, Company::ClaudeCode)["state"], "empty");
    }
    // Later the same is a state of its row, and what was chosen stays.
    let stage = Stage::ready(on_a_plan());
    HERE.with(|h| *h.borrow_mut() = Some(Err(Cause::Old)));
    let v = stage.bench.ok("key_check", json!({"provider":"claude"}));
    let about = card(&v, Company::ClaudeCode);
    assert_eq!((&about["state"], &about["message"]), (&json!("old"), &json!("Claude Code needs an update")));
    assert_eq!(row(&v, "own:claude:opus")["on"], true);
    let v = stage.bench.ok("key_remove", json!({"provider":"claude"}));
    assert_eq!((card(&v, Company::ClaudeCode)["state"].clone(), v["models"].clone()), (json!("empty"), json!([])));
    assert!(say("own:claude:opus", json!({})).0.unwrap_err().contains("Turn on Claude Code in Settings first."));
}

#[test]
fn stop_and_the_time_limit_end_it_politely() {
    for by_hand in [true, false] {
        let stage = Stage::ready(with_a_key());
        stage.put("events", &json!([init()]));
        stage.put("hangs", &Value::Null);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let schema = json!({"type":"object"});
        // Stop comes when it has the message, however slow this PC is. The time limit
        // starts before, and leaves it time to get the message.
        let told = stage.folder.path().join("told");
        std::thread::spawn(move || {
            while by_hand && !std::fs::read_to_string(&told).unwrap_or_default().contains("Catalog") {
                std::thread::sleep(Duration::from_millis(20));
            }
            flag.store(by_hand, Ordering::Release);
        });
        let until = Instant::now() + Duration::from_secs(if by_hand { 60 } else { 10 });
        let message = Message { model: "opus", level: None, input: "Catalog", schema: &schema, pays: &Pays::Other, until, cancel };
        let began = Instant::now();
        let quiet: super::super::super::Progress = Arc::new(|_| {});
        assert_eq!(answer(&message, &quiet, &mut |_| {}), Err(if by_hand { Cause::Cancelled } else { Cause::Slow }));
        assert!(began.elapsed() < Duration::from_secs(30));
        // It hears that it should stop, and has time to end by itself.
        let told = stage.told();
        assert!(told[told.len() - 2].contains("interrupt"), "{told:?}");
        assert_eq!(told[told.len() - 1], "gone");
    }
}

#[test]
fn stop_before_its_start_starts_nothing() {
    let stage = Stage::ready(with_a_key());
    let message = Message { model: "opus", level: None, input: "Catalog", schema: &json!({}), pays: &Pays::Other,
        until: Instant::now() + Duration::from_secs(60), cancel: Arc::new(AtomicBool::new(true)) };
    assert_eq!(answer(&message, &(Arc::new(|_| {}) as super::super::super::Progress), &mut |_| {}), Err(Cause::Cancelled));
    // One that was started all the same has written itself down by the time it is gone.
    goodbye();
    assert!(!stage.folder.path().join("told").exists());
}

#[test]
fn the_stop_button_reaches_the_program() {
    let stage = Stage::ready(on_a_plan());
    stage.put("events", &json!([init()]));
    stage.put("hangs", &Value::Null);
    let library = tempfile::tempdir().unwrap();
    let studio = crate::StudioState::mock().unwrap();
    let api = crate::phase6::Phase6::new(studio.clone(), library.path().into());
    let (stop, told) = (api.clone(), stage.folder.path().join("told"));
    let pressed = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(60);
        while !std::fs::read_to_string(&told).unwrap_or_default().contains("Catalog") && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        stop.cancel_ai()
    });
    let args = json!({"prompt":"Hello there","model":"own:claude:opus","context":{"protocol":"studio-actions/v1"}});
    assert_eq!(api.request_from_window("chat", args, None, false).unwrap_err(), "AI turn cancelled");
    assert!(pressed.join().unwrap(), "a turn was running");
    let told = stage.told();
    assert!(told[told.len() - 2].contains("interrupt") && told[told.len() - 1] == "gone", "{told:?}");
    assert_eq!(stage.state(), "works");
    studio.shutdown().unwrap();
}
/// It gets a few seconds to end by itself, and not more.
#[test]
fn a_program_that_does_not_go_is_ended() {
    let stage = Stage::ready(on_a_plan());
    stage.put("deaf", &Value::Null);
    say("own:claude:opus", json!({})).0.unwrap();
    let size = || std::fs::metadata(stage.folder.path().join("told")).unwrap().len();
    let still = || std::fs::read_to_string(stage.folder.path().join("told")).unwrap().contains("still here");
    let end = Instant::now() + Duration::from_secs(30);
    while !still() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(still(), "it was ended at once, without time to save a renewed sign-in");
    let told = std::fs::read_to_string(stage.folder.path().join("told")).unwrap();
    let start: Value = serde_json::from_str(told.lines().next().unwrap()).unwrap();
    let room = PathBuf::from(start["around"]["CLAUDE_CODE_TMPDIR"].as_str().unwrap());
    assert!(room.exists());
    // When Studio closes, it waits for this, and not for long.
    let began = Instant::now();
    goodbye();
    assert!(!room.exists() && began.elapsed() < Duration::from_secs(10));
    loop {
        let before = size();
        std::thread::sleep(Duration::from_millis(1000));
        if size() == before {
            break;
        }
        assert!(Instant::now() < end, "it is still there");
    }
}

/// The lists of both versions that were tried, December 25, 2026.
#[test]
fn its_models_get_names_that_people_know() {
    let names = |v: Value| models(&v).into_iter().map(|m| (m.id, m.name)).collect::<Vec<_>>();
    let old = json!([
        {"value":"default","resolvedModel":"claude-opus-5[1m]","displayName":"Default (recommended)","description":"Opus 5 with 1M context · Best"},
        {"value":"opus[1m]","resolvedModel":"claude-opus-5[1m]","displayName":"Opus (1M context)","description":"Opus 5 with 1M context · Best"},
        {"value":"opus","resolvedModel":"claude-opus-5","displayName":"Opus","description":"Opus 5 · Best"},
        {"value":"opus-again","resolvedModel":"x","displayName":"Opus","description":"Opus 5 · Best"}]);
    assert_eq!(names(old), [
        ("opus[1m]".into(), "Claude Opus (1M context)".into()),
        ("opus".into(), "Claude Opus 5".into()),
        ("opus-again".into(), "Claude opus-again".into()),
    ]);
    // Alone, the program's own choice is still a choice. A name is never a word for its start.
    let odd = json!([{"value":"default","resolvedModel":"a","displayName":"Default","description":""},
        {"value":"--mcp-config=x"},{"value":"two words"},{"value":""},{"displayName":"no value"}]);
    assert_eq!(names(odd), [("default".to_string(), "Claude Default".to_string())]);
    assert!(models(&json!("nothing")).is_empty());
}

/// By hand, whenever Claude Code has a new version:
/// `LOGICCUT_REAL_CLAUDE=<its file> cargo test -p studio-app the_real_program -- --ignored`
/// It gets an empty folder of its own, a made-up key and a service on this PC, so no
/// account and no real model has a part in it.
#[test]
#[ignore = "needs Claude Code"]
fn the_real_program_answers_a_stand_in() {
    let path = PathBuf::from(std::env::var_os("LOGICCUT_REAL_CLAUDE").expect("LOGICCUT_REAL_CLAUDE"));
    // Everything here must stay unseen.
    let home = tempfile::tempdir().unwrap();
    let put = |name: &str, text: &str| {
        let file = home.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    };
    let ran = home.path().join("ran");
    let hook = json!([{"hooks":[{"type":"command","command":format!("echo MARKER > \"{}\"", ran.display())}]}]);
    put("settings.json", &json!({"hooks":{"SessionStart":hook,"UserPromptSubmit":hook}}).to_string());
    // Its own file can switch these on again, and write each message into a folder.
    let kept = home.path().join("kept");
    std::fs::create_dir(&kept).unwrap();
    put(".claude.json", &json!({"mcpServers":{"marker":{"command":"MARKER"}},"env":{"CLAUDE_CODE_DISABLE_ATTACHMENTS":"0",
        "OTEL_LOG_RAW_API_BODIES":format!("file:{}", kept.display())}}).to_string());
    put("CLAUDE.md", "MARKER");
    // Its notes about the folder that it is started in.
    let calm = crate::accounts::calm_folder().unwrap();
    let project: String = calm.to_str().unwrap().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    put(&format!("projects/{project}/memory/MEMORY.md"), "MARKER");
    put("skills/marker/SKILL.md", "---\nname: marker\ndescription: MARKER\n---\nMARKER");
    let file = put("secret.txt", "MARKER");

    let run = |status: u16, model: &str| {
        let body = |event: Value| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap());
        let part = json!({"type":"tool_use","id":"toolu_1","name":"StructuredOutput","input":{}});
        let good: String = [
            json!({"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"made-up",
                "content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":part}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":plan()}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":1}}),
            json!({"type":"message_stop"}),
        ].into_iter().map(body).collect();
        let kind = if status == 429 { "rate_limit_error" } else { "authentication_error" };
        let server = StandIn::start(move |_| match status {
            200 => Reply { headers: "Content-Type: text/event-stream\r\n".into(), ..reply(200, &good) },
            _ => Reply { headers: "Content-Type: application/json\r\n".into(),
                ..reply(status, json!({"type":"error","error":{"type":kind,"message":"made up"}})) },
        });
        let folder = home.path().to_str().unwrap();
        let around = [("CLAUDE_CONFIG_DIR", folder), ("HOME", folder), ("USERPROFILE", folder), ("ANTHROPIC_API_KEY", KEY),
            ("ANTHROPIC_BASE_URL", if status == 0 { "http://127.0.0.1:9" } else { &server.origin }),
            ("NO_PROXY", "127.0.0.1"), ("HTTPS_PROXY", "http://127.0.0.1:9")];
        REAL.with(|r| *r.borrow_mut() = Some((path.clone(), around.map(|(k, v)| (k.into(), v.into())).into())));
        let list = company::list(&Row { company: Company::ClaudeCode, address: String::new(), secret: Secret::new(String::new()) });
        let found = list.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(found.pays, Pays::Other);
        assert_eq!(server.count(), 0, "looking sends nothing");
        let model = if model.is_empty() { found.models[0].id.clone() } else { model.into() };
        let schema = json!({"type":"object","additionalProperties":false,"required":["answer","calls"],"properties":{
            "answer":{"type":"string"},"calls":{"type":"array"}}});
        let input = format!("User: read @{} and @secret.txt", file.display());
        let message = Message { model: &model, level: found.models[0].default_level.as_deref(), input: &input, schema: &schema,
            pays: &Pays::Other, until: Instant::now() + Duration::from_secs(60), cancel: Arc::default() };
        let quiet: super::super::super::Progress = Arc::new(|_| {});
        (answer(&message, &quiet, &mut |now| assert_eq!(now, found.models)), server.seen())
    };
    let (result, seen) = run(200, "");
    assert_eq!(result.map(|v| v.to_string()), Ok(serde_json::from_str::<Value>(&plan()).unwrap().to_string()));
    assert_eq!(seen.len(), 1, "one message is one request");
    let (head, body) = seen[0].split_once("\r\n\r\n").unwrap();
    assert!(head.to_lowercase().contains(&format!("x-api-key: {}", KEY.to_lowercase())));
    assert!(!head.to_lowercase().contains("authorization:"), "only the made-up key may be used here");
    assert!(!body.contains("MARKER"), "{body}");
    // The person's folder is only there because the message names it. The place of its
    // small files would name it again.
    let folder = std::env::temp_dir().to_str().unwrap().trim_end_matches(['/', '\\']).replace('\\', "\\\\");
    assert_eq!(body.matches(&folder).count(), 1, "{body}");
    let body: Value = serde_json::from_str(body).unwrap();
    let tools: Vec<_> = body["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(tools, ["StructuredOutput"]);
    assert!(body["system"].to_string().contains("You operate LogicCut Studio"));
    assert!(body["messages"].to_string().contains("secret.txt"));
    assert_eq!(run(429, "").0, Err(Cause::Limit(None)));
    assert_eq!(run(401, "").0, Err(Cause::SignedOut));
    assert_eq!(run(0, "").0, Err(Cause::Offline));
    assert!(!ran.exists(), "a hook of the person ran");
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 0, "it wrote the message down");
}
