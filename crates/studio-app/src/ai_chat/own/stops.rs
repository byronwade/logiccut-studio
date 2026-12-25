//! The slider's stops, made from the ChatGPT account's own list. Both tables
//! are Studio's choice, from OpenAI's advice (Astra for the hardest work, Sol
//! for everyday), December 24, 2026. The account does not say it.
use super::{json, level_name, Value};
const DEEP: &[&str] = &["gpt-6.3-astra", "gpt-6.2-astra", "gpt-6-astra"];
const QUICK: &[&str] = &["gpt-6.2-sol", "gpt-6.1-sol", "gpt-6-luna"];
const SLOTS: &[(&str, &str, &str)] = &[
    ("fast", "Fast", "Quick answers for small changes."),
    ("everyday", "Everyday", "Quick, with a little more care."),
    ("balanced", "Balanced", "A good start for most changes."),
    ("thorough", "Thorough", "For changes with many steps."),
    ("extra", "Extra thorough", "For long, careful work."),
    ("deepest", "Deepest", "For the hardest requests. Expect a wait."),
];
const KNOWN: &[&str] = &["low", "medium", "high", "xhigh", "max"];

fn position(slot: &str) -> Option<usize> {
    SLOTS.iter().position(|s| s.0 == slot)
}
pub(super) fn slot(name: &str) -> Option<&'static str> {
    position(name).map(|i| SLOTS[i].0)
}
fn has(model: &Value, level: &str) -> bool {
    let levels = model["levels"].as_array();
    levels.is_some_and(|l| l.iter().any(|l| l["id"] == level))
}
fn stop(slot: &str, model: &Value, level: Option<&str>) -> Value {
    let (slot, name, line) = SLOTS[position(slot).unwrap_or(2)];
    json!({"slot":slot,"name":name,"line":line,"model":model["id"],"model_name":model["name"],
        "effort":level,"effort_name":level.map(level_name)})
}
pub(super) fn make(account: &Value) -> Vec<Value> {
    let list = account["model_list"].as_array().into_iter().flatten();
    let rows: Vec<&Value> = list
        .filter(|m| m["available"] == true && m["id"].is_string())
        .collect();
    let find = |id: &str| rows.iter().copied().find(|m| m["id"] == id);
    let first = |table: &[&str]| table.iter().find_map(|id| find(id));
    let fallback = || find(account["default_model"].as_str()?);
    let Some(deep) = first(DEEP).or_else(fallback) else {
        return vec![];
    };
    let quick = first(QUICK).unwrap_or(deep);
    let last = if has(deep, "max") { "max" } else { "xhigh" };
    let plan = if quick["id"] != deep["id"] {
        [
            ("fast", quick, "low"),
            ("everyday", quick, "medium"),
            ("balanced", deep, "medium"),
            ("thorough", deep, "high"),
            ("deepest", deep, last),
        ]
    } else {
        [
            ("fast", deep, "low"),
            ("balanced", deep, "medium"),
            ("thorough", deep, "high"),
            ("extra", deep, "xhigh"),
            ("deepest", deep, "max"),
        ]
    };
    let mut stops: Vec<Value> = vec![];
    for (slot, m, level) in plan {
        if has(m, level) {
            stops.push(stop(slot, m, Some(level)));
        } else if !KNOWN.iter().any(|l| has(m, l)) && stops.iter().all(|s| s["model"] != m["id"]) {
            // A model without a known level has one stop, and no level is sent.
            let only = if m["id"] == deep["id"] { "balanced" } else { slot };
            stops.push(stop(only, m, None));
        }
    }
    stops
}
/// The wanted stop, or the nearest one. The lighter of two equally near ones.
pub(super) fn nearest(stops: &[Value], wanted: &str) -> Value {
    let Some(want) = position(wanted) else {
        return Value::Null;
    };
    let far = |s: &&Value| position(s["slot"].as_str().unwrap_or("")).map(|i| i.abs_diff(want));
    stops.iter().min_by_key(far).map_or(
        Value::Null,
        |s| json!({"stop":s["slot"],"model":s["model"],"effort":s["effort"]}),
    )
}
