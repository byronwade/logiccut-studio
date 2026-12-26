//! Every server here is on 127.0.0.1 and every key is made up.
use super::wire::{Call, Cause, Events};
use super::*;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
pub(super) mod program;

thread_local! {
    /// The account folder and stand-in servers for messages in this test.
    pub(super) static PLACE: RefCell<Option<Place>> = const { RefCell::new(None) };
}
const KEY: &str = "made-up-key-for-tests-7Qz9";
const OTHER: &str = "another-made-up-key-4Wx2";
/// All but the program, which has no server. Its tests are in tests/program.rs.
const SERVERS: [Company; 7] = [
    Company::OpenAi, Company::Anthropic, Company::Google, Company::Xai, Company::OpenRouter, Company::Ollama,
    Company::Custom,
];

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: String,
    body: String,
    /// Wait this long after the body, with the connection still open.
    hold: Duration,
    /// Say that more is coming than is sent.
    cut: bool,
}
fn reply(status: u16, body: impl ToString) -> Reply {
    let (headers, body) = (String::new(), body.to_string());
    Reply { status, headers, body, hold: Duration::ZERO, cut: false }
}
/// A server that remembers everything that it was sent.
struct StandIn {
    origin: String,
    seen: Arc<Mutex<Vec<String>>>,
}
impl StandIn {
    fn start(answer: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let (all, answer) = (seen.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (all, answer) = (all.clone(), answer.clone());
                std::thread::spawn(move || serve(stream, &all, &*answer));
            }
        });
        Self { origin, seen }
    }
    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
    fn count(&self) -> usize {
        self.seen().len()
    }
}
fn serve(mut stream: TcpStream, all: &Mutex<Vec<String>>, answer: &(dyn Fn(&str) -> Reply + Sync)) {
    let mut bytes = vec![];
    let mut buffer = [0; 8192];
    loop {
        let n = stream.read(&mut buffer).unwrap_or(0);
        if n == 0 {
            return;
        }
        bytes.extend_from_slice(&buffer[..n]);
        let text = String::from_utf8_lossy(&bytes);
        let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
        let length = head
            .lines()
            .find_map(|l| l.to_lowercase().strip_prefix("content-length:")?.trim().parse().ok())
            .unwrap_or(0);
        if body.len() >= length {
            break;
        }
    }
    let request = String::from_utf8_lossy(&bytes).into_owned();
    all.lock().unwrap().push(request.clone());
    let r = answer(&request);
    let length = r.body.len() + if r.cut { 1000 } else { 0 };
    let head = format!(
        "HTTP/1.1 {} Test\r\nContent-Length: {length}\r\nConnection: close\r\n{}\r\n",
        r.status, r.headers
    );
    let _ = stream.write_all(head.as_bytes());
    // Small pieces, so that lines and letters break anywhere.
    for piece in r.body.as_bytes().chunks(r.body.len() / 40 + 7) {
        let _ = stream.write_all(piece);
        let _ = stream.flush();
    }
    std::thread::sleep(r.hold);
}

fn good_list(request: &str) -> Reply {
    let first = request.lines().next().unwrap_or("");
    let can = |on: bool| json!({"supported":on});
    reply(200, if first.contains("/openai/models") {
        json!({"data":[{"id":"text-embedding-9"},{"id":"gpt-6.2-sol"},{"id":"gpt-6-luna"},
            {"id":"gpt-6.3-astra"},{"id":"gpt-99"}]})
    } else if first.contains("/anthropic/models") && !first.contains("after_id") {
        json!({"has_more":true,"last_id":"page one","data":[{"id":"claude-opus-5-6",
            "display_name":"Claude Opus 5.6","max_tokens":128000,"capabilities":{
            "structured_outputs":can(true),"effort":{"max":can(true),"low":can(true),
            "medium":can(true),"high":can(true),"xhigh":can(false)}}}]})
    } else if first.contains("/anthropic/models") {
        json!({"has_more":false,"data":[{"id":"claude-old","display_name":"Claude Old",
            "capabilities":{"structured_outputs":can(false)}}]})
    } else if first.contains("/google/models") && !first.contains("pageToken") {
        json!({"nextPageToken":"two","models":[{"name":"models/gemini-3.8-flash",
            "displayName":"Gemini 3.8 Flash","supportedGenerationMethods":["generateContent"]}]})
    } else if first.contains("/google/models") {
        json!({"models":[{"name":"models/gemini-embedding","supportedGenerationMethods":["embedContent"]},
            {"name":"models/gemini-future","displayName":"Gemini Future","supportedGenerationMethods":["generateContent"]}]})
    } else if first.contains("/xai/language-models") {
        json!({"models":[{"id":"grok-text","input_modalities":["text"],"output_modalities":["text"]},
            {"id":"grok-picture","output_modalities":["image"]}]})
    } else if first.contains("/ollama/api/tags") {
        json!({"models":[{"name":"small:latest","details":{"family":"llama"}},{"name":"other:8b"},
            {"name":"far:cloud"},{"name":"far:120b","remote_host":"https://ollama.com:443"},
            {"name":"finder:latest","details":{"family":"nomic-bert"}},{"name":"some-embed:1b"}]})
    } else if first.contains("/openrouter/key") {
        json!({"data":{"label":format!("made-up...{}", &KEY[KEY.len()-6..]),"limit_remaining":null}})
    } else if first.contains("/openrouter/models/user") {
        json!({"data":[{"id":"maker/model:free","name":"Maker: Model","supported_parameters":["structured_outputs"],
            "reasoning":{"supported_efforts":["high","low","none"],"default_effort":"low"}},
            {"id":"maker/plain","name":"Plain","supported_parameters":["tools"]}]})
    } else {
        json!({"object":"list","data":[{"id":"local-model"}]})
    })
}
fn events(company: Company, rows: &[Value]) -> String {
    rows.iter()
        .map(|v| match company {
            // Other companies also name the event on its own line.
            Company::Ollama => format!("{v}\n"),
            Company::Xai | Company::OpenRouter | Company::Custom => format!(": waiting\n\ndata: {v}\n\n"),
            _ => format!("event: something\r\ndata: {v}\r\n\r\n"),
        })
        .collect()
}
/// The company's own way to send this text, up to its "finished" signal.
fn written(company: Company, text: &str) -> Vec<Value> {
    let middle = text.char_indices().map(|(i, _)| i).nth(text.chars().count() / 2).unwrap_or(0);
    let (a, b) = text.split_at(middle);
    match company {
        Company::OpenAi => vec![
            json!({"type":"response.created"}),
            json!({"type":"response.output_item.added","item":{"type":"reasoning"}}),
            json!({"type":"response.output_item.added","item":{"type":"message"}}),
            json!({"type":"response.output_text.delta","delta":a}),
            json!({"type":"response.output_text.delta","delta":b}),
            json!({"type":"response.completed","response":{"status":"completed"}}),
        ],
        Company::Anthropic => vec![
            json!({"type":"message_start"}),
            json!({"type":"content_block_start","content_block":{"type":"thinking"}}),
            json!({"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hidden"}}),
            json!({"type":"content_block_start","content_block":{"type":"text"}}),
            json!({"type":"ping"}),
            json!({"type":"content_block_delta","delta":{"type":"text_delta","text":a}}),
            json!({"type":"content_block_delta","delta":{"type":"text_delta","text":b}}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
        ],
        Company::Google => vec![
            json!({"event_type":"interaction.created"}),
            json!({"event_type":"step.start","step":{"type":"thought"}}),
            json!({"event_type":"step.start","step":{"type":"model_output"}}),
            json!({"event_type":"step.delta","delta":{"type":"text","text":a}}),
            json!({"event_type":"step.delta","delta":{"type":"text","text":b}}),
            json!({"event_type":"interaction.completed","interaction":{"status":"completed"}}),
        ],
        Company::Ollama => vec![
            json!({"message":{"role":"assistant","content":a},"done":false}),
            json!({"message":{"content":b},"done":false}),
            json!({"message":{"content":""},"done":true,"done_reason":"stop"}),
        ],
        Company::Xai | Company::OpenRouter | Company::Custom => vec![
            json!({"choices":[{"delta":{"role":"assistant","content":a},"finish_reason":null}]}),
            json!({"choices":[{"delta":{"content":b},"finish_reason":null}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
        ],
        Company::ClaudeCode => unreachable!("a program"),
    }
}
fn plan() -> String {
    json!({"answer":"Fertig, schön.","calls":[{"tool":"layer","arguments_json":"{\"op\":\"label\",\"text\":\"Hi\"}"}]}).to_string()
}
fn finished(company: Company, text: &str) -> Reply {
    reply(200, events(company, &written(company, text)))
}
fn asked(request: &str) -> Company {
    let first = request.lines().next().unwrap_or("");
    let named = |c: &Company| first.contains(&format!("/{}/", c.id()));
    SERVERS.into_iter().find(named).unwrap_or(Company::Custom)
}
fn all_good(request: &str) -> Reply {
    if request.starts_with("GET") {
        good_list(request)
    } else {
        finished(asked(request), &plan())
    }
}

struct Bench {
    home: tempfile::TempDir,
    place: Place,
}
impl Bench {
    fn new(server: &StandIn) -> Self {
        let home = tempfile::tempdir().unwrap();
        let place = Place { home: home.path().into(), stand_in: server.origin.clone() };
        PLACE.with(|p| *p.borrow_mut() = Some(place.clone()));
        Self { home, place }
    }
    fn ask(&self, op: &str, args: Value) -> Result<Value, String> {
        request(&self.place, &|| json!({"connected":false}), op, args)
    }
    fn ok(&self, op: &str, args: Value) -> Value {
        let v = self.ask(op, args).unwrap();
        assert_eq!(v["problem"], Value::Null, "{op}");
        v
    }
    /// Saves a key and reads the notice.
    fn add(&self, company: Company) -> Value {
        let address = format!("{}/custom/v1", self.place.stand_in);
        self.ok("key_set", json!({"provider":company.id(),"secret":KEY,"address":address}));
        self.ok("notice_read", json!({"provider":company.id()}))
    }
    fn file(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.home.path().join(name)).unwrap_or_default()
    }
}
fn card(v: &Value, company: Company) -> Value {
    let rows = v["providers"].as_array().unwrap();
    rows.iter().find(|p| p["id"] == company.id()).unwrap().clone()
}
fn row(v: &Value, id: &str) -> Value {
    let rows = v["models"].as_array().unwrap();
    rows.iter().find(|m| m["id"] == id).cloned().unwrap_or(Value::Null)
}
fn model_for(company: Company) -> String {
    model_id(company, match company {
        Company::OpenAi => "gpt-6.3-astra",
        Company::Anthropic => "claude-opus-5-6",
        Company::Google => "gemini-3.8-flash",
        Company::Xai => "grok-text",
        Company::OpenRouter => "maker/model:free",
        Company::Ollama => "small:latest",
        Company::Custom => "local-model",
        Company::ClaudeCode => "opus",
    })
}
/// The main window's own call, through the same door as the page's.
fn say(model: &str, more: Value) -> (Result<Value, String>, Vec<Value>) {
    let library = tempfile::tempdir().unwrap();
    let studio = crate::StudioState::mock().unwrap();
    let api = crate::phase6::Phase6::new(studio.clone(), library.path().into());
    let seen = Arc::new(Mutex::new(vec![]));
    let all = seen.clone();
    api.set_ai_progress(Arc::new(move |v| all.lock().unwrap().push(v)));
    let mut args = json!({"prompt":"Make the title larger","model":model,
        "context":{"protocol":"studio-actions/v1"}});
    for (k, v) in more.as_object().unwrap() {
        args[k] = v.clone();
    }
    let result = api.request_from_window("chat", args, None, false);
    studio.shutdown().unwrap();
    for file in files(library.path()) {
        assert!(!contains(&std::fs::read(&file).unwrap(), KEY), "{}", file.display());
    }
    let seen = seen.lock().unwrap().clone();
    (result, seen)
}
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        if entry.path().is_dir() {
            found.extend(files(&entry.path()));
        } else {
            found.push(entry.path());
        }
    }
    found
}
fn contains(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

#[test]
fn every_company_answers_with_a_plan() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    for company in SERVERS {
        let v = bench.add(company);
        assert_eq!(card(&v, company)["state"], "works", "{company:?}");
        let id = model_for(company);
        let before = server.count();
        let (result, seen) = say(&id, json!({"effort":"low"}));
        let v = result.unwrap_or_else(|e| panic!("{company:?}: {e}"));
        assert_eq!(v["actions"][0]["text"], "Hi", "{company:?}");
        assert_eq!(v["reply"], "Fertig, schön.");
        assert_eq!(v["model_used"]["id"], id);
        assert_eq!(v["model_used"]["provider"], company.id());
        assert_eq!(v["model_used"]["source"], company.source());
        assert_ne!(v["engine"], "ChatGPT subscription");
        let stages: Vec<_> = seen.iter().filter_map(|e| e["stage"].as_str()).collect();
        assert_eq!(stages, ["accepted", "model_chosen", "model_started"]);
        let last = seen.iter().rfind(|e| e["type"] == "model_delta").unwrap();
        assert_eq!(last["total_characters"], plan().chars().count());
        // One request, never a second one that could be paid twice.
        let sent = &server.seen()[before..];
        assert_eq!(sent.len(), 1, "{company:?}");
        let (head, body) = sent[0].split_once("\r\n\r\n").unwrap();
        let (first, head) = head.split_once("\r\n").unwrap();
        assert!(!first.contains(KEY));
        let (name, before) = company.sign();
        // Ollama gets no key, also when one was typed.
        let here = company == Company::Ollama;
        assert_eq!(head.contains(&format!("{name}: {before}{KEY}")), !here, "{company:?}");
        assert!(!server.seen().iter().any(|r| r.contains("/ollama/") && r.contains(KEY)));
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["stream"], true);
        assert!(!body.to_string().contains("maxItems"));
        assert!(body.to_string().contains("Make the title larger"));
        assert!(body.to_string().contains("arguments_json"));
        let (path, level, kept) = match company {
            Company::OpenAi => ("/openai/responses", &body["reasoning"]["effort"], &body["store"]),
            Company::Anthropic => ("/anthropic/messages", &body["output_config"]["effort"], &Value::Null),
            Company::Google => ("/google/interactions", &body["generation_config"]["thinking_level"], &body["store"]),
            Company::Xai => ("/xai/chat/completions", &Value::Null, &Value::Null),
            Company::OpenRouter => ("/openrouter/chat/completions", &body["reasoning"]["effort"], &Value::Null),
            Company::Ollama => ("/ollama/api/chat", &Value::Null, &Value::Null),
            Company::Custom => ("/custom/v1/chat/completions", &Value::Null, &Value::Null),
            Company::ClaudeCode => unreachable!("a program"),
        };
        assert!(first.starts_with(&format!("POST {path} ")), "{first}");
        let plain = matches!(company, Company::Xai | Company::Ollama | Company::Custom);
        assert_eq!(level.as_str(), (!plain).then_some("low"));
        if matches!(company, Company::OpenAi | Company::Google) {
            assert_eq!(*kept, false, "{company:?} must not keep the exchange");
        }
        match company {
            Company::OpenAi => assert_eq!(body["text"]["format"]["strict"], true),
            Company::Anthropic => {
                assert_eq!(body["max_tokens"], 64_000);
                assert!(head.contains("anthropic-version: 2026-10-21"));
            }
            Company::Google => assert!(head.contains("api-revision: 2026-05-20")),
            Company::OpenRouter => assert_eq!(body["provider"]["require_parameters"], true),
            Company::Ollama => {
                assert_eq!((&body["format"]["type"], &body["shift"]), (&json!("object"), &json!(false)));
                // By itself Ollama can stop reading after 4,096 tokens.
                let bytes = body["messages"].to_string().len();
                let room = body["options"]["num_ctx"].as_u64().unwrap() as usize;
                assert!(room >= 16_384 && room > bytes / 3 + 4096, "{room} for {bytes}");
            }
            Company::Xai => assert_eq!(body["response_format"]["json_schema"]["strict"], true),
            Company::Custom | Company::ClaudeCode => {}
        }
    }
}

#[test]
fn the_lists_have_only_models_that_can_answer() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    let mut v = Value::Null;
    for company in SERVERS {
        v = bench.add(company);
    }
    let ids: Vec<_> = v["models"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [
        "own:openai:gpt-6.3-astra", "own:openai:gpt-6.2-sol", "own:openai:gpt-6-luna", "own:openai:gpt-99",
        "own:anthropic:claude-opus-5-6", "own:anthropic:claude-old",
        "own:google:gemini-3.8-flash", "own:google:gemini-future",
        "own:xai:grok-text", "own:openrouter:maker/model:free",
        "own:ollama:small:latest", "own:ollama:other:8b", "own:custom:local-model",
    ]);
    let levels = |id: &str| -> Vec<String> {
        let row = row(&v, id);
        let l = row["levels"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().into());
        l.collect()
    };
    assert_eq!(levels("own:anthropic:claude-opus-5-6"), ["low", "medium", "high", "max"]);
    assert_eq!(levels("own:openrouter:maker/model:free"), ["low", "high"]);
    assert!(levels("own:openai:gpt-6.2-sol").is_empty(), "OpenAI does not state its levels");
    assert_eq!(row(&v, "own:openai:gpt-6.2-sol")["default_level"], Value::Null);
    assert_eq!(row(&v, "own:openai:gpt-99")["abilities"], json!({"thinking":false,"format":"unknown"}));
    assert_eq!(row(&v, "own:anthropic:claude-old")["abilities"]["format"], "unknown");
    assert_eq!(row(&v, "own:anthropic:claude-opus-5-6")["abilities"], json!({"thinking":true,"format":"guaranteed"}));
    assert_eq!(row(&v, "own:openrouter:maker/model:free")["abilities"]["format"], "requested");
    // A few are on at first. OpenRouter has hundreds, so none.
    assert_eq!(row(&v, "own:openai:gpt-6-luna")["on"], true);
    assert_eq!(row(&v, "own:openai:gpt-99")["on"], false);
    assert_eq!(row(&v, "own:openrouter:maker/model:free")["on"], false);
    assert_eq!(row(&v, "own:custom:local-model")["on"], true);
    // Everything in Ollama was put there by the person.
    assert_eq!(row(&v, "own:ollama:other:8b")["on"], true);
    assert_eq!(row(&v, "own:ollama:small:latest")["name"], "small");
    let here = card(&v, Company::Ollama);
    assert_eq!((&here["local"], &here["has_key"], &here["message"]), (&json!(true), &json!(false), &json!("Running on this PC")));
    let own = card(&v, Company::Custom);
    assert_eq!(own["host"], json!(format!("{}/custom/v1", without_scheme(&server.origin))));
    assert_eq!((&own["local"], &own["last4"]), (&json!(true), &json!("7Qz9")));
}

/// What each company answers, and the one sentence the person must see.
#[test]
fn every_failure_has_its_own_sentence_and_no_second_request() {
    let error = |code: &str, kind: &str| json!({"error":{"code":code,"type":kind,"message":format!("private {KEY}")}});
    for company in SERVERS {
        let whole = written(company, &plan());
        let cut = events(company, &whole[..whole.len() - 1]);
        let swap = |last: Value| {
            let mut rows = whole.clone();
            *rows.last_mut().unwrap() = last;
            reply(200, events(company, &rows))
        };
        let late = |code: &str| match company {
            Company::OpenAi => json!({"type":"response.failed","response":error(code, "")}),
            Company::Anthropic => json!({"type":"error","error":{"type":code}}),
            Company::Google => json!({"event_type":"error","error":{"code":code}}),
            Company::Ollama => json!({"error":"something broke"}),
            _ => json!({"choices":[{"error":{"code":503},"finish_reason":"error"}]}),
        };
        let stopped = |declined: bool| match company {
            Company::OpenAi => json!({"type":"response.incomplete","response":{"incomplete_details":
                {"reason":if declined{"content_filter"}else{"max_output_tokens"}}}}),
            Company::Anthropic => json!({"type":"message_delta","delta":{"stop_reason":if declined{"refusal"}else{"max_tokens"}}}),
            Company::Google if declined => json!({"event_type":"error","error":{"code":"safety"}}),
            Company::Google => json!({"event_type":"interaction.completed","interaction":{"status":"incomplete"}}),
            Company::Ollama if declined => json!({"error":{"code":"content_filter"}}),
            Company::Ollama => json!({"message":{"content":""},"done":true,"done_reason":"length"}),
            _ => json!({"choices":[{"delta":{},"finish_reason":if declined{"content_filter"}else{"length"}}]}),
        };
        let many = json!({"answer":"","calls":vec![json!({"tool":"layer","arguments_json":"{}"});13]}).to_string();
        let mut broken = finished(company, &plan());
        broken.body = cut.clone();
        broken.cut = true;
        let spent = match company {
            Company::OpenAi => reply(429, error("credit_balance_exhausted", "insufficient_quota")),
            Company::Anthropic => reply(400, json!({"error":{"type":"invalid_request_error",
                "message":"Your credit balance is too low"}})),
            _ => reply(402, json!({"error":{"code":"payment_required"}})),
        };
        use Cause::*;
        let mut cases = vec![
            (reply(401, error("invalid_api_key", "authentication_error")), Refused, "refused"),
            (spent, NoCredit, "no_credit"),
            (reply(429, error("rate_limit_exceeded", "rate_limit_error")), Busy, "works"),
            (reply(529, "not json"), Busy, "works"),
            (reply(403, error("permission_denied", "permission_error")), NotAllowed, "works"),
            (reply(404, error("model_not_found", "not_found_error")), Gone, "works"),
            (reply(413, error("request_too_large", "request_too_large")), Rejected, "works"),
            (reply(200, &cut), Broken, "works"),
            (broken, Broken, "works"),
            (swap(late("overloaded_error")), Busy, "works"),
            (swap(stopped(false)), TooLong, "works"),
            (swap(stopped(true)), Declined, "works"),
            (finished(company, "I would rather talk."), Format, "works"),
            (finished(company, r#"{"answer":"no calls"}"#), Format, "works"),
            (finished(company, &format!(r#"{{"answer":"{}","calls":[]}}"#, "a".repeat(70_000))), TooLong, "works"),
            (reply(200, ""), Format, "works"),
            (reply(200, "<html>Sign in</html>"), Format, "works"),
        ];
        // Ollama has no key that could come back.
        if company != Company::Ollama {
            cases.push((finished(company, &format!(r#"{{"answer":"{KEY}","calls":[]}}"#)), Format, "works"));
        }
        for (n, (answer, cause, state)) in cases.into_iter().enumerate() {
            let server = StandIn::start(move |r| if r.starts_with("GET") { good_list(r) } else { answer.clone() });
            let bench = Bench::new(&server);
            bench.add(company);
            let before = server.count();
            let (result, seen) = say(&model_for(company), json!({}));
            let name = match company {
                Company::Custom => without_scheme(&server.origin).to_owned(),
                _ => company.name().into(),
            };
            let said = result.unwrap_err();
            assert_eq!(said, turn::sentence(company, cause, &name), "{company:?} {n}");
            assert!(!json!(seen).to_string().contains(KEY));
            assert_eq!(server.count(), before + 1, "{company:?} {n}");
            let v = bench.ok("list", json!({}));
            assert_eq!(card(&v, company)["state"], state, "{company:?} {n}");
        }
        // Thirteen steps keep the sentence that says what to do.
        let server = StandIn::start(move |r| if r.starts_with("GET") { good_list(r) } else { finished(company, &many) });
        let bench = Bench::new(&server);
        bench.add(company);
        let said = say(&model_for(company), json!({})).0.unwrap_err();
        assert_eq!(said, "Break the change into at most 12 steps.", "{company:?}");
    }
}

#[test]
fn unusual_errors_are_read_the_way_their_company_means_them() {
    use Cause::*;
    let of = |company, status, error: Value| cause_of(company, status, json!({"error":error}));
    for (got, want) in [
        (of(Company::OpenAi, 429, json!({"code":"project_spend_limit_exceeded"})), NoCredit),
        (of(Company::OpenAi, 429, json!({"type":"insufficient_quota"})), NoCredit),
        (of(Company::Anthropic, 429, json!({"type":"rate_limit_error","details":{"error_code":"enforced_spend_limit_reached"}})), NoCredit),
        (of(Company::Anthropic, 400, json!({"type":"invalid_request_error","message":"prompt is too long"})), Rejected),
        (of(Company::Anthropic, 0, json!({"type":"schema_enforcement_failed"})), Format),
        (of(Company::Google, 400, json!({"code":"invalid_request"})), Rejected),
        (of(Company::Google, 401, json!({"code":"authentication"})), Refused),
        (of(Company::Google, 429, json!({"code":"quota_exceeded"})), NoCredit),
        (of(Company::OpenRouter, 402, json!({"code":402,"metadata":{"limit_source":"openrouter_in_flight_budget"}})), Busy),
        (of(Company::OpenRouter, 402, json!({"code":402})), NoCredit),
        (of(Company::OpenRouter, 0, json!({"code":429})), Busy),
        (of(Company::OpenRouter, 403, json!({"code":403,"metadata":{"reasons":["x"]}})), Declined),
    ] {
        assert_eq!(got, want);
    }
    // xAI and Ollama put a plain sentence into "error".
    for (company, status, said, want) in [
        (Company::Xai, 400, "Incorrect API key provided: xa***ey.", Refused),
        (Company::Xai, 400, "This model does not support response_format", Rejected),
        (Company::Xai, 403, "Your team has used all available credits or reached its monthly spending limit", NoCredit),
        (Company::Ollama, 404, "model 'small' not found", Gone),
        (Company::Ollama, 500, "model requires more system memory (9 GiB) than is available (4 GiB)", Memory),
    ] {
        assert_eq!(of(company, status, json!(said)), want, "{said}");
    }
    // Google's older list interface answers 400 to a wrong key.
    assert_eq!(company::cause(Company::Google, 400, &json!({"error":{"status":"INVALID_ARGUMENT"}}), true), Refused);
}
fn cause_of(company: Company, status: u16, body: Value) -> Cause {
    company::cause(company, status, &body, false)
}

#[test]
fn a_key_never_follows_a_redirect() {
    let second = StandIn::start(all_good);
    let to = format!("Location: {}/openai/models\r\n", second.origin);
    let first = StandIn::start(move |_| Reply { headers: to.clone(), ..reply(302, "") });
    let bench = Bench::new(&first);
    // Not reached, so the key is kept but not called working.
    let v = bench.ok("key_set", json!({"provider":"openai","secret":KEY}));
    assert_eq!(card(&v, Company::OpenAi)["state"], "unchecked");
    let address = format!("{}/v1", first.origin);
    let v = bench.ask("key_set", json!({"provider":"custom","secret":KEY,"address":address})).unwrap();
    assert!(v["problem"].as_str().unwrap().contains("Use the final address"));
    assert_eq!(card(&v, Company::Custom)["state"], "empty");
    // The same during a message, for every company.
    let to = format!("Location: {}/openai/responses\r\n", second.origin);
    let first = StandIn::start(move |r| match r.starts_with("GET") {
        true => good_list(r),
        false => Reply { headers: to.clone(), ..reply(307, "") },
    });
    let bench = Bench::new(&first);
    for company in SERVERS {
        bench.add(company);
        let said = say(&model_for(company), json!({})).0.unwrap_err();
        assert!(said.contains(if company == Company::Ollama { "is not running" } else { "could not reach" }), "{said}");
    }
    assert_eq!(second.count(), 0);
}

#[test]
fn a_key_stays_with_its_address() {
    let old = StandIn::start(all_good);
    let bench = Bench::new(&old);
    bench.add(Company::OpenAi);
    let v = bench.add(Company::Custom);
    assert_eq!(card(&v, Company::Custom)["last4"], "7Qz9");
    // Another port and another path, both without a new key.
    let new = StandIn::start(all_good);
    for address in [format!("{}/custom/v1", new.origin), format!("{}/custom/v2", new.origin)] {
        let v = bench.ok("key_set", json!({"provider":"custom","secret":"","address":address}));
        let card = card(&v, Company::Custom);
        assert_eq!((&card["has_key"], &card["notice_due"]), (&json!(false), &json!(true)));
    }
    bench.ok("notice_read", json!({"provider":"custom"}));
    say(&model_for(Company::Custom), json!({})).0.unwrap();
    // A program that would send the saved key somewhere else sends nothing.
    PLACE.with(|p| p.borrow_mut().as_mut().unwrap().stand_in = new.origin.clone());
    let before = new.count();
    let said = say(&model_for(Company::OpenAi), json!({})).0.unwrap_err();
    assert_eq!(said, "Add your OpenAI key in Settings first.");
    assert_eq!(new.count(), before);
    assert!(new.seen().iter().all(|r| !r.contains(KEY)));
}

#[test]
fn only_safe_addresses_are_accepted() {
    for (text, want) in [
        ("https://models.example.com/v1/", Some("https://models.example.com/v1")),
        (" https://Example.com:443 ", Some("https://example.com")),
        ("http://127.0.0.1:11434/v1", Some("http://127.0.0.1:11434/v1")),
        ("http://[::1]:8080/v1", Some("http://[::1]:8080/v1")),
        ("http://localhost:11434/v1", None),
        ("http://127.0.0.2/v1", None),
        ("http://192.168.1.4/v1", None),
        ("http://127.0.0.1.example.com/v1", None),
        ("https://user:word@example.com/v1", None),
        ("https://example.com/v1?a=b", None),
        ("https://example.com/v1#a", None),
        ("https://example.com\\@evil.test", None),
        ("file:///C:/a", None),
        ("example.com/v1", None),
        ("", None),
    ] {
        assert_eq!(address(text).as_deref(), want, "{text}");
    }
}

#[test]
fn a_key_is_seen_only_by_its_company() {
    // A server that repeats the key wherever it can.
    let server = StandIn::start(|r| {
        if !r.starts_with("GET") {
            return reply(400, json!({"error":{"message":KEY,"code":KEY}}));
        }
        let ok = json!({"data":[{"id":KEY},{"id":"good","name":format!("n {KEY}")},{"id":"local-model","name":"Fine"}]});
        reply(200, ok)
    });
    let bench = Bench::new(&server);
    let v = bench.add(Company::Custom);
    assert_eq!(v["models"].as_array().unwrap().len(), 1);
    let (result, seen) = say(&model_for(Company::Custom), json!({}));
    let shown = json!([v, seen, result.unwrap_err(), bench.ok("list", json!({}))]).to_string();
    assert!(shown.contains("7Qz9") && !shown.contains(KEY));
    for file in files(bench.home.path()) {
        assert!(!contains(&std::fs::read(&file).unwrap(), KEY), "{}", file.display());
    }
    assert!(bench.file(store::KEYS).starts_with(b"LC-KEYS-1\0"));
    // Nothing in the answer looks secret to the filter for everything else.
    assert_eq!(obs_bridge::redact(v.clone()), v);
    // A short key has no safe ending to show.
    let v = bench.ok("key_set", json!({"provider":"custom","secret":"short-key",
        "address":format!("{}/custom/v1", server.origin)}));
    assert_eq!(card(&v, Company::Custom)["last4"], Value::Null);
}

#[test]
fn what_is_sent_is_filtered_first() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::Anthropic);
    let context = json!({"protocol":"studio-actions/v1","layers":[{"name":"Camera"}],
        "stream_key":"live-secret-value","password":"private-word"});
    let want = obs_bridge::redact_outgoing(context.clone()).to_string();
    say(&model_for(Company::Anthropic), json!({"context":context})).0.unwrap();
    let sent = server.seen().pop().unwrap();
    assert!(!sent.contains("live-secret-value") && !sent.contains("private-word"));
    let body: Value = serde_json::from_str(sent.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert!(body["messages"][0]["content"].as_str().unwrap().contains(&want));
}

/// The same promise as for ChatGPT: no message has the name of the person or of this PC.
#[test]
#[cfg(windows)]
fn a_message_to_any_company_names_nobody() {
    let home = std::env::var("USERPROFILE").unwrap();
    let person = home.rsplit('\\').next().unwrap().to_lowercase();
    let pc = std::env::var("COMPUTERNAME").unwrap();
    let words = format!("Open {home}\\Videos\\a b.mp4 and \\\\{pc}\\Films\\c.mp4");
    let hidden = "Open ~\\Videos\\a b.mp4 and \\\\PC\\Films\\c.mp4";
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    for company in SERVERS {
        bench.add(company);
        // Typed by the person, on a layer, and in the talk before.
        let context = json!({"protocol":"studio-actions/v1","layers":[{"text":words}],
            "previous_exchanges":[{"user":words,"assistant":words}]});
        say(&model_for(company), json!({"prompt":words,"context":context})).0.unwrap();
        let sent = server.seen().pop().unwrap();
        let body: Value = serde_json::from_str(sent.split_once("\r\n\r\n").unwrap().1).unwrap();
        let input = match company {
            Company::OpenAi | Company::Google => &body["input"],
            Company::Anthropic => &body["messages"][0]["content"],
            _ => &body["messages"][1]["content"],
        };
        let input = input.as_str().unwrap();
        assert!(input.ends_with(&format!("\nUser: {hidden}")), "{company:?}");
        // Three times in the project, where JSON writes each bar twice.
        assert_eq!(input.matches(&hidden.replace('\\', "\\\\")).count(), 3, "{company:?}");
        let all = body.to_string().to_lowercase().replace("\\\\", "/").replace("//", "/");
        assert!(!all.contains(&home.to_lowercase().replace('\\', "/")), "{company:?}");
        for name in [&person, &pc.to_lowercase()] {
            // A name like "user" is also an ordinary word here.
            assert!("user".contains(&**name) || !input.to_lowercase().contains(&**name), "{company:?}");
        }
    }
}

#[test]
fn only_the_main_window_can_spend_a_key() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    let before = server.count();
    let home = tempfile::tempdir().unwrap();
    let studio = crate::StudioState::mock().unwrap();
    let api = crate::phase6::Phase6::new(studio.clone(), home.path().into());
    let args = json!({"prompt":"Hello there","model":model_for(Company::OpenAi),"acknowledged":true,
        "context":{"protocol":"studio-actions/v1"}});
    // Both ways in from the local control server.
    assert_eq!(api.request("chat", args.clone()).unwrap_err(), MAIN_ONLY);
    assert_eq!(api.chat_stream(args.clone(), Arc::new(|_| {})).unwrap_err().text, MAIN_ONLY);
    assert!(api.request_from_window("chat", args.clone(), None, true).unwrap_err().contains("main Studio window"));
    for op in ["studio_models", "key_set", "models", "own"] {
        assert!(api.request(op, json!({"op":"list"})).is_err(), "{op}");
    }
    // The page's own message is still checked for paths.
    let mut bad = args;
    bad["file"] = json!("C:\\a\\..\\auth.json");
    assert!(api.request_from_window("chat", bad, None, false).is_err());
    assert_eq!(server.count(), before);
    studio.shutdown().unwrap();
}

#[test]
fn a_plan_model_and_a_key_model_never_stand_in_for_each_other() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    let before = server.count();
    // No ChatGPT in unit tests, so this message fails. The key stays unused.
    let (result, _) = say("gpt-6.3-astra", json!({}));
    assert!(result.is_err());
    assert_eq!(server.count(), before);
    // A company without a key fails too, although another key works.
    let (result, _) = say(&model_for(Company::Anthropic), json!({}));
    assert_eq!(result.unwrap_err(), "Add your Anthropic key in Settings first.");
    let (result, _) = say("own:openai:not-in-the-list", json!({}));
    assert_eq!(result.unwrap_err(), Cause::Gone.sentence(""));
    for id in ["own:", "own:openai", "own:openai:", "own:nobody:model", " own:nobody:model"] {
        assert!(say(id, json!({})).0.is_err(), "{id}");
    }
    assert_eq!(server.count(), before);
}

#[test]
fn the_notice_comes_first_for_each_company() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    for company in [Company::OpenAi, Company::Anthropic] {
        let v = bench.ok("key_set", json!({"provider":company.id(),"secret":KEY}));
        assert_eq!(card(&v, company)["notice_due"], true);
    }
    bench.ok("notice_read", json!({"provider":"openai"}));
    let before = server.count();
    let said = say(&model_for(Company::Anthropic), json!({})).0.unwrap_err();
    assert_eq!(said, crate::phase6::ASSISTANT_NOTICE);
    assert_eq!(server.count(), before);
    say(&model_for(Company::OpenAi), json!({})).0.unwrap();
    say(&model_for(Company::Anthropic), json!({"acknowledged":true})).0.unwrap();
    // Removing the key also forgets that its notice was read.
    bench.ok("key_remove", json!({"provider":"openai"}));
    let v = bench.ok("key_set", json!({"provider":"openai","secret":KEY}));
    assert_eq!(card(&v, Company::OpenAi)["notice_due"], true);
}

#[test]
fn a_refused_new_key_leaves_the_working_one() {
    let server = StandIn::start(|r| match r.contains(OTHER) {
        true => reply(401, json!({"error":{"code":"invalid_api_key"}})),
        false => all_good(r),
    });
    let bench = Bench::new(&server);
    for company in SERVERS.into_iter().filter(|c| *c != Company::Ollama) {
        bench.add(company);
        let v = bench.ask("key_set", json!({"provider":company.id(),"secret":OTHER,
            "address":format!("{}/custom/v1", server.origin)})).unwrap();
        assert!(v["problem"].as_str().unwrap().ends_with("did not accept this key. It was not saved."));
        let card = card(&v, company);
        assert_eq!((&card["state"], &card["last4"]), (&json!("works"), &json!("7Qz9")), "{company:?}");
    }
    for bad in ["", "   ", "two words", "k\u{e9}y", &"k".repeat(513)] {
        let v = bench.ask("key_set", json!({"provider":"openai","secret":bad})).unwrap();
        assert_eq!(v["problem"], BAD_KEY);
    }
    assert!(bench.ask("key_set", json!({"provider":"nobody","secret":KEY})).unwrap()["problem"].is_string());
    assert!(bench.ask("nothing", json!({})).is_err());
}

#[test]
fn a_key_is_kept_when_the_company_cannot_be_reached() {
    // Bound and closed again, so nobody listens there.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let server = StandIn { origin: format!("http://{closed}"), seen: Arc::default() };
    let bench = Bench::new(&server);
    let v = bench.ok("key_set", json!({"provider":"google","secret":KEY}));
    let now = card(&v, Company::Google);
    assert_eq!((&now["state"], &now["checked_at"]), (&json!("unchecked"), &Value::Null));
    let v = bench.ok("key_check", json!({"provider":"google"}));
    let now = card(&v, Company::Google);
    assert_eq!(now["state"], "offline");
    assert_eq!(now["message"], "Could not reach Google. Your key is still saved.");
    assert!(bench.ask("key_check", json!({"provider":"openai"})).unwrap()["problem"].is_string());
}

#[test]
fn checking_again_changes_only_what_it_learned() {
    let mood = Arc::new(Mutex::new(None));
    let now = mood.clone();
    let server = StandIn::start(move |r| now.lock().unwrap().clone().unwrap_or_else(|| all_good(r)));
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    let state = |answer: Reply| {
        *mood.lock().unwrap() = Some(answer);
        let v = bench.ask("key_check", json!({"provider":"openai"})).unwrap();
        assert_eq!(row(&v, "own:openai:gpt-6.3-astra")["name"], "GPT-6.3 Astra", "The list stays");
        (card(&v, Company::OpenAi)["state"].clone(), v["problem"].clone(), v)
    };
    let (now, problem, _) = state(reply(429, "{}"));
    assert_eq!((now, problem), (json!("works"), json!("OpenAI is busy. Try again in a moment.")));
    let (now, problem, v) = state(reply(401, "{}"));
    assert_eq!((now, problem), (json!("refused"), Value::Null));
    assert_eq!(row(&v, "own:openai:gpt-6.3-astra")["available"], false);
    let (now, ..) = state(reply(429, json!({"error":{"code":"insufficient_quota"}})));
    assert_eq!(now, "no_credit");
    *mood.lock().unwrap() = None;
    let v = bench.ok("key_check", json!({"provider":"openai"}));
    assert_eq!(card(&v, Company::OpenAi)["state"], "works");
}

#[test]
fn a_slow_check_never_brings_back_a_removed_key() {
    // The company answers only after the key is gone, however busy the PC is.
    let gone = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = gone.clone();
    let slow = StandIn::start(move |r| {
        for _ in 0..1000 {
            if seen.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        all_good(r)
    });
    let bench = Bench::new(&slow);
    let place = bench.place.clone();
    let check = std::thread::spawn(move || {
        request(&place, &|| json!({}), "key_set", json!({"provider":"openai","secret":KEY})).unwrap()
    });
    while slow.count() == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    bench.ok("key_remove", json!({"provider":"openai"}));
    gone.store(true, std::sync::atomic::Ordering::SeqCst);
    let v = check.join().unwrap();
    assert_eq!(card(&v, Company::OpenAi)["state"], "empty");
    assert!(bench.file(store::KEYS).is_empty());
}

#[test]
fn removing_a_key_removes_everything_about_it() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    bench.add(Company::Google);
    let id = model_for(Company::OpenAi);
    bench.ok("prefs", json!({"favorite":{&id:true},"default":{"model":id,"effort":"high"}}));
    let v = bench.ok("key_remove", json!({"provider":"openai"}));
    assert_eq!(card(&v, Company::OpenAi)["state"], "empty");
    // New chats go on with the account that is left.
    assert_eq!((&v["default"]["model"], row(&v, &id)), (&json!(model_for(Company::Google)), Value::Null));
    assert_eq!(card(&v, Company::Google)["state"], "works");
    assert!(!contains(&bench.file(store::PREFS), "own:openai"));
    bench.ok("key_remove", json!({"provider":"google"}));
    assert!(!bench.home.path().join(store::KEYS).exists());
}

#[test]
fn signing_out_of_chatgpt_keeps_the_keys() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    std::fs::write(bench.home.path().join(vault::SESSION), "x").unwrap();
    let before = (bench.file(store::KEYS), bench.file(store::PREFS));
    vault::reset(bench.home.path()).unwrap();
    assert!(!bench.home.path().join(vault::SESSION).exists());
    assert_eq!((bench.file(store::KEYS), bench.file(store::PREFS)), before);
    say(&model_for(Company::OpenAi), json!({})).0.unwrap();
}

#[test]
fn damaged_files_are_explained_and_never_replaced_in_silence() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    let file = bench.home.path().join(store::KEYS);
    std::fs::write(&file, b"LC-KEYS-1\0from another computer").unwrap();
    let v = bench.ok("list", json!({}));
    assert_eq!(card(&v, Company::OpenAi)["state"], "locked");
    assert_eq!(card(&v, Company::OpenAi)["message"], store::LOCKED);
    assert_eq!(card(&v, Company::Google)["state"], "empty");
    assert_eq!(row(&v, &model_for(Company::OpenAi))["available"], false);
    assert_eq!(say(&model_for(Company::OpenAi), json!({})).0.unwrap_err(), store::LOCKED);
    // What is used without a key has none to add again.
    let mut prefs: Value = serde_json::from_slice(&bench.file(store::PREFS)).unwrap();
    prefs["companies"]["claude"] = prefs["companies"]["openai"].clone();
    prefs["companies"]["claude"]["address"] = json!("program:claude");
    std::fs::write(bench.home.path().join(store::PREFS), prefs.to_string()).unwrap();
    let v = bench.ok("list", json!({}));
    let about = card(&v, Company::ClaudeCode);
    assert_eq!((&about["state"], &about["message"]), (&json!("locked"), &json!("Windows could not open what Studio saved")));
    let said = "Windows could not open what Studio saved. Turn on Claude Code again in Settings.";
    assert!(v["models"].as_array().unwrap().iter().any(|m| m["provider"] == "claude" && m["notice"] == said));
    assert_eq!(say("own:claude:opus", json!({})).0.unwrap_err(), said);
    // A new key makes a new file. The others are not in it, and that stays said.
    let still = |v: &Value, company: Company| {
        let about = card(v, company);
        assert_eq!(about["state"], "locked", "{about}");
        assert!(v["models"].as_array().unwrap().iter().any(|m| m["provider"] == company.id() && m["available"] == false));
    };
    let v = bench.add(Company::Google);
    assert_eq!(card(&v, Company::Google)["state"], "works");
    still(&v, Company::OpenAi);
    still(&v, Company::ClaudeCode);
    assert_eq!(say(&model_for(Company::OpenAi), json!({})).0.unwrap_err(), store::LOCKED);
    assert_eq!(bench.ok("list", json!({}))["providers"], v["providers"]);
    std::fs::write(&file, b"LC-KEYS-1\0from another computer").unwrap();
    let v = bench.ok("key_remove", json!({"provider":"claude"}));
    assert_eq!(card(&v, Company::ClaudeCode)["state"], "empty");
    still(&v, Company::OpenAi);
    still(&v, Company::Google);
    assert_eq!(card(&bench.add(Company::Google), Company::Google)["state"], "works");
    // Somebody deletes the new file. Only the key that Windows could not open is said to be lost.
    std::fs::remove_file(&file).unwrap();
    let v = bench.ok("list", json!({}));
    assert_eq!(card(&v, Company::Google)["state"], "empty");
    still(&v, Company::OpenAi);
    bench.ok("key_remove", json!({"provider":"google"}));
    std::fs::write(&file, b"LC-KEYS-1\0from another computer").unwrap();
    // Removing it must not leave a key that could work again later.
    let v = bench.ok("key_remove", json!({"provider":"openai"}));
    assert_eq!(card(&v, Company::OpenAi)["state"], "empty");
    assert!(!file.exists());
    // Adding a key again repairs a damaged file.
    std::fs::write(&file, b"LC-KEYS-1\0from another computer").unwrap();
    assert_eq!(card(&bench.add(Company::OpenAi), Company::OpenAi)["state"], "works");
    std::fs::write(bench.home.path().join(store::PREFS), "{").unwrap();
    for (op, args) in [("list", json!({})), ("prefs", json!({"on":{}})), ("key_remove", json!({"provider":"openai"}))] {
        assert!(bench.ask(op, args).unwrap_err().contains(store::PREFS), "{op}");
    }
    assert_eq!(bench.file(store::PREFS), b"{");
    assert!(!bench.file(store::KEYS).is_empty());
}

#[test]
fn choices_are_kept_and_only_real_ones_are_accepted() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::Anthropic);
    let id = model_for(Company::Anthropic);
    let old = "own:anthropic:claude-old";
    let v = bench.ok("prefs", json!({"favorite":{&id:true},"default":{"model":old,"effort":null}}));
    assert_eq!(v["default"], json!({"stop":null,"model":old,"effort":null}));
    assert_eq!((&row(&v, old)["on"], &row(&v, &id)["favorite"]), (&json!(true), &json!(true)));
    // Turning the default off takes it away as the default as well. The next one that is on follows.
    let v = bench.ok("prefs", json!({"on":{old:false}}));
    assert_eq!((&v["default"]["model"], &row(&v, old)["on"]), (&json!(id), &json!(false)));
    let before = bench.file(store::PREFS);
    for bad in [
        json!({"on":{"own:anthropic:gone":true}}),
        json!({"favorite":{"made up":true}}),
        json!({"on":{&id:"yes"}}),
        json!({"on":[1]}),
        json!({"default":{"model":id,"effort":"xhigh"}}),
        json!({"default":{"stop":"turbo"}}),
        json!({"default":{}}),
    ] {
        assert!(bench.ask("prefs", bad.clone()).unwrap()["problem"].is_string(), "{bad}");
    }
    assert_eq!(bench.file(store::PREFS), before);
    // A check later does not turn anything on again.
    bench.ok("prefs", json!({"on":{&id:false}}));
    let v = bench.ok("key_check", json!({"provider":"anthropic"}));
    assert_eq!(row(&v, &id)["on"], false);
}

#[test]
fn a_level_that_a_model_lacks_is_named() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::Anthropic);
    bench.add(Company::OpenAi);
    let v = say(&model_for(Company::Anthropic), json!({"effort":"xhigh"})).0.unwrap();
    assert_eq!(v["model_used"]["effort"], "medium");
    assert_eq!(v["model_used"]["notice"],
        "Claude Opus 5.6 has no Extra high thinking level here, so this reply used Medium.");
    // Nothing is sent to a model whose levels are not known.
    let v = say("own:openai:gpt-6.2-sol", json!({"effort":"high"})).0.unwrap();
    assert_eq!((&v["model_used"]["effort"], &v["model_used"]["notice"]), (&Value::Null, &Value::Null));
    assert!(!server.seen().pop().unwrap().contains("\"reasoning\""));
}

#[test]
fn another_address_without_a_format_gets_one_more_try_and_is_remembered() {
    let server = StandIn::start(|r| {
        if r.starts_with("GET") {
            good_list(r)
        } else if r.contains("\"response_format\"") {
            reply(400, json!({"error":{"message":"response_format is not supported"}}))
        } else {
            finished(Company::Custom, &format!("```json\n{}\n```", plan()))
        }
    });
    let bench = Bench::new(&server);
    bench.add(Company::Custom);
    let before = server.count();
    let id = model_for(Company::Custom);
    assert_eq!(say(&id, json!({})).0.unwrap()["actions"][0]["text"], "Hi");
    assert_eq!(server.count(), before + 2);
    say(&id, json!({})).0.unwrap();
    let seen = server.seen();
    assert_eq!(seen.len(), before + 3);
    assert!(seen.last().unwrap().contains("It must match this JSON Schema"));
    // Two refusals are the end of it.
    let server = StandIn::start(|r| if r.starts_with("GET") { good_list(r) } else { reply(400, "{}") });
    let bench = Bench::new(&server);
    bench.add(Company::Custom);
    let before = server.count();
    assert!(say(&id, json!({})).0.unwrap_err().contains("could not use this message"));
    assert_eq!(server.count(), before + 2);
    // A wrong xAI key also comes as 400, and is no reason to send the message again.
    let server = StandIn::start(|r| match r.starts_with("GET") {
        true => good_list(r),
        false => reply(400, json!({"code":"invalid","error":"Incorrect API key provided"})),
    });
    let bench = Bench::new(&server);
    bench.add(Company::Xai);
    let before = server.count();
    assert!(say(&model_for(Company::Xai), json!({})).0.unwrap_err().contains("did not accept your key"));
    assert_eq!(server.count(), before + 1);
}

#[test]
fn ollama_needs_no_key_and_says_when_it_is_not_running() {
    let list = Arc::new(Mutex::new(json!({"models":[{"name":"small:latest"}]})));
    let now = list.clone();
    let server = StandIn::start(move |_| match now.lock().unwrap().clone() {
        Value::Null => reply(302, ""),
        list => reply(200, list),
    });
    let bench = Bench::new(&server);
    assert_eq!(ollama_models(), Some(1));
    let v = bench.ok("key_set", json!({"provider":"ollama"}));
    assert_eq!(card(&v, Company::Ollama)["state"], "works");
    assert_eq!(row(&v, "own:ollama:small:latest")["on"], true);
    // A model that was deleted in Ollama goes, a new one comes, and a choice stays.
    bench.ok("prefs", json!({"on":{"own:ollama:small:latest":false}}));
    *list.lock().unwrap() = json!({"models":[{"name":"small:latest"},{"name":"new:1b"}]});
    let v = bench.ok("key_check", json!({"provider":"ollama"}));
    assert_eq!((&row(&v, "own:ollama:small:latest")["on"], &row(&v, "own:ollama:new:1b")["on"]), (&json!(false), &json!(true)));
    *list.lock().unwrap() = json!({"models":[]});
    let v = bench.ok("key_check", json!({"provider":"ollama"}));
    assert_eq!(v["models"], json!([]));
    // Closed later: it says so and keeps its list.
    *list.lock().unwrap() = json!({"models":[{"name":"small:latest"}]});
    bench.ok("key_check", json!({"provider":"ollama"}));
    *list.lock().unwrap() = Value::Null;
    let v = bench.ask("key_check", json!({"provider":"ollama"})).unwrap();
    let here = card(&v, Company::Ollama);
    assert_eq!((&here["state"], &here["message"]), (&json!("offline"), &json!("Ollama is not running")));
    assert_eq!(row(&v, "own:ollama:small:latest")["name"], "small");
    // Closed from the start: nothing is saved.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let bench = Bench::new(&StandIn { origin: format!("http://{closed}"), seen: Arc::default() });
    assert_eq!(ollama_models(), None);
    let v = bench.ask("key_set", json!({"provider":"ollama"})).unwrap();
    assert_eq!(v["problem"], NOT_RUNNING);
    assert_eq!(card(&v, Company::Ollama)["state"], "empty");
}

#[test]
fn whoever_has_only_a_key_can_write_at_once() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    let ask = |v: Value, op: &str, args: Value| request(&bench.place, &|| v.clone(), op, args).unwrap();
    let out = json!({"connected":false});
    let v = bench.add(Company::Anthropic);
    assert_eq!(v["default"]["model"], model_for(Company::Anthropic));
    assert_eq!(v["default"]["effort"], row(&v, &model_for(Company::Anthropic))["default_level"]);
    // Not unasked, for somebody who uses ChatGPT.
    let one = account(&[("gpt-6.3-astra", &["medium"])]);
    assert_eq!(ask(one, "list", json!({}))["default"]["model"], "gpt-6.3-astra");
    let reading = json!({"connected":true,"model_list":[]});
    let expired = json!({"connected":false,"needs_refresh":true});
    let closed = json!({"connected":false,"storage":"unavailable"});
    for v in [reading, expired, closed] {
        assert_eq!(ask(v.clone(), "list", json!({}))["default"], Value::Null, "{v}");
    }
    // Only a model that is on.
    let on: serde_json::Map<_, _> = v["models"].as_array().unwrap().iter()
        .map(|m| (m["id"].as_str().unwrap().to_owned(), json!(false))).collect();
    assert_eq!(ask(out, "prefs", json!({"on":on}))["default"], Value::Null);
}

#[test]
fn every_notice_can_be_asked_for_again() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    bench.add(Company::OpenAi);
    let v = bench.add(Company::Ollama);
    for company in [Company::OpenAi, Company::Ollama] {
        assert_eq!(card(&v, company)["notice_due"], false);
        assert_eq!(card(&bench.ok("notice_again", json!({})), company)["notice_due"], true);
        assert_eq!(say(&model_for(company), json!({})).0.unwrap_err(), crate::phase6::ASSISTANT_NOTICE);
        bench.ok("notice_read", json!({"provider":company.id()}));
    }
}

#[test]
fn stop_and_the_time_limit_end_a_silent_request() {
    let server = StandIn::start(|_| Reply { hold: Duration::from_secs(20), cut: true, ..reply(200, "data: {}\n\n") });
    let row = Row { company: Company::Custom, address: server.origin.clone(), secret: Secret::new(KEY.into()) };
    let cancel = Arc::new(AtomicBool::new(false));
    let call = |limit: u64| Call {
        row: &row,
        path: "/chat/completions",
        query: &[],
        body: Some(json!({})),
        until: Instant::now() + Duration::from_millis(limit),
        cancel: cancel.clone(),
    };
    let start = Instant::now();
    assert_eq!(wire::send(&call(400), &mut |_| Ok(false)).err(), Some(Cause::Slow));
    let stop = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Release);
    });
    assert_eq!(wire::send(&call(15_000), &mut |_| Ok(false)).err(), Some(Cause::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
}

#[test]
fn stopping_a_message_leaves_studio_ready() {
    let server = StandIn::start(|r| match r.starts_with("GET") {
        true => good_list(r),
        false => Reply { hold: Duration::from_secs(20), cut: true, ..reply(200, "") },
    });
    let bench = Bench::new(&server);
    bench.add(Company::Google);
    let home = tempfile::tempdir().unwrap();
    let studio = crate::StudioState::mock().unwrap();
    let api = crate::phase6::Phase6::new(studio.clone(), home.path().into());
    let stop = api.clone();
    api.set_ai_progress(Arc::new(move |v| {
        if v["stage"] == "model_started" {
            let stop = stop.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                stop.cancel_ai();
            });
        }
    }));
    let args = json!({"prompt":"Hello there","model":model_for(Company::Google),"context":{"protocol":"studio-actions/v1"}});
    let start = Instant::now();
    assert_eq!(api.request_from_window("chat", args, None, false).unwrap_err(), "AI turn cancelled");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!api.cancel_ai(), "No turn is left running");
    let v = bench.ok("list", json!({}));
    assert_eq!(card(&v, Company::Google)["state"], "works");
    studio.shutdown().unwrap();
}

#[test]
fn events_are_put_together_from_any_pieces() {
    let text = ": note\r\n\r\nevent: x\r\ndata: {\"a\":\r\ndata: \"sch\u{f6}n\"}\r\n\r\ndata:two\n\ndata: unfinished\n";
    for size in 1..text.len() {
        let mut got: Vec<String> = vec![];
        let mut events = Events::default();
        for piece in text.as_bytes().chunks(size) {
            let mut each = |d: &[u8]| {
                got.push(String::from_utf8(d.to_vec()).unwrap());
                Ok(false)
            };
            events.feed(piece, &mut each).unwrap();
        }
        assert_eq!(got, ["{\"a\":\n\"sch\u{f6}n\"}", "two"], "{size}");
    }
    let mut events = Events::default();
    assert_eq!(events.feed(&vec![b'a'; 5 * 1024 * 1024], &mut |_| Ok(false)), Err(Cause::TooLong));
}

#[test]
fn every_sentence_reaches_the_page_unchanged() {
    use Cause::*;
    for cause in [Refused, NoCredit, Busy, Offline, NotAllowed, Gone, Declined, TooLong, Format, Slow, Broken, Rejected, Moved, Memory, Cancelled] {
        for name in ["OpenAI", "Anthropic", "Google", "xAI", "OpenRouter", "Ollama", "127.0.0.1:11434", "models.example.com"] {
            let text = cause.sentence(name);
            assert_eq!(obs_bridge::redact_text(&text), text);
        }
    }
    for text in [BAD_KEY, ADDRESS, NOT_RUNNING, MAIN_ONLY, store::LOCKED] {
        assert_eq!(obs_bridge::redact_text(text), text);
    }
}

fn account(rows: &[(&str, &[&str])]) -> Value {
    let list: Vec<_> = rows
        .iter()
        .map(|(id, levels)| {
            let levels: Vec<_> = levels.iter().map(|l| json!({"id":l,"name":level_name(l)})).collect();
            json!({"id":id,"name":id.to_uppercase(),"levels":levels,"available":true})
        })
        .collect();
    json!({"connected":true,"default_model":rows.first().map(|r| r.0),"model_list":list,"models_from":"account"})
}
fn short(stops: &[Value]) -> Vec<String> {
    let part = |v: &Value| v.as_str().unwrap_or("-").to_owned();
    stops.iter().map(|s| format!("{} {} {}", part(&s["slot"]), part(&s["model"]), part(&s["effort"]))).collect()
}
#[test]
fn stops_follow_the_account() {
    const ALL: &[&str] = &["low", "medium", "high", "xhigh", "max"];
    let make = |rows: &[(&str, &[&str])]| short(&stops::make(&account(rows)));
    assert_eq!(make(&[("gpt-6.3-astra", ALL), ("gpt-6.2-sol", ALL)]), [
        "fast gpt-6.2-sol low", "everyday gpt-6.2-sol medium", "balanced gpt-6.3-astra medium",
        "thorough gpt-6.3-astra high", "deepest gpt-6.3-astra max",
    ]);
    // Without 6.3, and without Max.
    let four = &ALL[..4];
    assert_eq!(make(&[("gpt-6.1-sol", four), ("gpt-6.2-astra", four)]).last().unwrap(), "deepest gpt-6.2-astra xhigh");
    assert_eq!(make(&[("gpt-6.3-astra", ALL)]), [
        "fast gpt-6.3-astra low", "balanced gpt-6.3-astra medium", "thorough gpt-6.3-astra high",
        "extra gpt-6.3-astra xhigh", "deepest gpt-6.3-astra max",
    ]);
    // Only unknown names: the account's own first model.
    assert_eq!(make(&[("gpt-9", &["medium"])]), ["balanced gpt-9 medium"]);
    assert_eq!(make(&[("gpt-9", &[])]), ["balanced gpt-9 -"]);
    assert_eq!(make(&[("gpt-9", &["ultra"])]), ["balanced gpt-9 -"]);
    assert_eq!(make(&[("gpt-6.3-astra", &["ultra", "high"]), ("gpt-6-luna", &[])]), ["fast gpt-6-luna -", "thorough gpt-6.3-astra high"]);
    assert!(make(&[]).is_empty());
    // An older answer without a model list has no stops either.
    assert!(stops::make(&json!({"connected":true})).is_empty());
    let mut hidden = account(&[("gpt-6.3-astra", ALL)]);
    hidden["model_list"][0]["available"] = json!(false);
    assert!(stops::make(&hidden).is_empty());
}
#[test]
fn the_default_is_a_real_stop_and_survives_a_new_list() {
    let server = StandIn::start(all_good);
    let bench = Bench::new(&server);
    let ask = |v: &Value, op: &str, args: Value| request(&bench.place, &|| v.clone(), op, args).unwrap();
    let one = account(&[("gpt-6.3-astra", &["low", "medium", "high", "xhigh", "max"])]);
    let v = ask(&one, "list", json!({}));
    assert_eq!(v["default"], json!({"stop":"balanced","model":"gpt-6.3-astra","effort":"medium"}));
    assert_eq!(row(&v, "gpt-6.3-astra")["provider"], "chatgpt");
    assert_eq!(row(&v, "gpt-6.3-astra")["source"], "plan");
    assert_eq!(row(&v, "gpt-6.3-astra")["on"], true);
    ask(&one, "prefs", json!({"default":{"stop":"extra"}}));
    assert_eq!(ask(&one, "list", json!({}))["default"]["stop"], "extra");
    // That place is gone from the new list, so the lighter neighbour is used.
    let two = account(&[("gpt-6.3-astra", &["medium", "high", "max"]), ("gpt-6-luna", &["low"])]);
    let v = ask(&two, "list", json!({}));
    assert_eq!(v["default"], json!({"stop":"thorough","model":"gpt-6.3-astra","effort":"high"}));
    // Without ChatGPT there is nothing to choose from.
    let v = bench.ok("list", json!({}));
    assert_eq!((&v["stops"], &v["default"], &v["models"]), (&json!([]), &Value::Null, &json!([])));
}
