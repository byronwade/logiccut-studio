//! The same work without Studio, for tests and for a person who wants to see what it does.
//! One request per line on the input, one answer per line on the output.
use serde_json::{json, Value};
use shared_files::{fetch, mark, send, Fail, Jobs, Kind, Place, Result};
use std::{
    io::{stdin, stdout, BufRead, Write},
    path::PathBuf,
};

fn act(jobs: &Jobs, q: &Value) -> Result<Value> {
    let text = |k: &str| q[k].as_str().unwrap_or("").to_owned();
    let path = PathBuf::from(text("path"));
    Ok(match q["action"].as_str().unwrap_or("") {
        "mark" => json!({"mark": mark(&path).map_err(|e| Fail { code: "file", text: e.to_string() })?}),
        way @ ("send" | "fetch") => {
            let Some(kind) = Kind::named(&text("kind")) else { return shared_files::fail("shape", "Say small or original.") };
            let place = Place::new(&text("server"), &text("project"), &text("key"), &text("mark"), kind)?;
            let about = json!({"way": way, "mark": text("mark"), "kind": kind.name()});
            let sends = way == "send";
            json!({"id": jobs.start(about, move |job| if sends { send(&place, &path, job).map(|()| None) } else { fetch(&place, &path, job).map(Some) })?})
        }
        "jobs" => jobs.states(),
        "stop" => {
            jobs.stop(q["id"].as_u64());
            json!({})
        }
        "hold" => {
            jobs.hold(q["yes"] == true);
            json!({})
        }
        _ => return shared_files::fail("shape", "Unknown request."),
    })
}

fn main() {
    let jobs = Jobs::default();
    for line in stdin().lock().lines().map_while(std::result::Result::ok) {
        let q: Value = serde_json::from_str(&line).unwrap_or_default();
        let answer = act(&jobs, &q).unwrap_or_else(|f| json!({"error": f.text, "code": f.code}));
        println!("{}", json!({"n": q["n"], "answer": answer}));
        let _ = stdout().flush();
    }
}
