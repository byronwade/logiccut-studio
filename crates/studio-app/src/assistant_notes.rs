//! What the person wants from the assistant, and what they told it before.
//!
//! Instructions are written by the person. Memory is made of whole lines they
//! typed. Both stay on this PC, locked to this Windows account, one file for
//! everywhere and one for each project. They are never part of a project file,
//! so a project from somebody else brings none. Only this file reads them when a
//! message goes out: the page never hands them over.
use super::{protect, unprotect, Phase6};
use crate::StudioResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::PathBuf,
    sync::Mutex,
};

const FORMAT: u32 = 1;
const MOST_INSTRUCTIONS: usize = 4_000;
const MOST_LINES: usize = 200;
const LONGEST_LINE: usize = 300;
const SHORTEST_LINE: usize = 8;
/// Letters of memory that go along with one message. The rest stays home.
const ROOM: usize = 5_000;
const KEPT_DAYS: i64 = 30;
const MOST_BYTES: u64 = 2 * 1024 * 1024;
const UNREADABLE: &str =
    "Studio could not read what the assistant remembers. The file is left as it is.";
const NO_SECRETS: &str = "I don't save keys or passwords.";
const NO_PROJECT: &str = "Save this project first, then Studio can keep notes for it.";
const GONE: &str = "This line is no longer there.";
const TONES: &[&str] = &["neutral", "friendly", "direct"];
const LENGTHS: &[&str] = &["short", "normal", "detailed"];
/// Two windows can save at the same moment.
static WRITING: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    format: u32,
    instructions: String,
    lines: Vec<Line>,
    /// These four count everywhere, so only that file uses them.
    tone: String,
    length: String,
    use_memory: bool,
    learn: bool,
}
impl Default for Notes {
    fn default() -> Self {
        Self {
            format: FORMAT,
            instructions: String::new(),
            lines: vec![],
            tone: TONES[0].into(),
            length: LENGTHS[0].into(),
            use_memory: true,
            learn: true,
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Line {
    id: String,
    text: String,
    group: String,
    at: String,
    /// When it was taken out. It can come back for 30 days.
    #[serde(skip_serializing_if = "Option::is_none")]
    removed: Option<String>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn old(at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(at)
        .is_ok_and(|at| (chrono::Utc::now() - at.to_utc()).num_days() >= KEPT_DAYS)
}
/// The same wish, however it was typed.
fn same(text: &str) -> String {
    let words = text.to_lowercase().replace(['\u{2019}', '\''], "");
    words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// One file. Without a project there is none for it.
struct Store {
    folder: PathBuf,
    project: Option<String>,
}
impl Store {
    fn path(&self, place: Place) -> StudioResult<PathBuf> {
        let name = match place {
            Place::Everywhere => "everywhere".to_owned(),
            Place::Project => {
                let id = self.project.as_deref().ok_or(NO_PROJECT)?;
                uuid::Uuid::parse_str(id).map_err(|_| NO_PROJECT)?.to_string()
            }
        };
        Ok(self.folder.join(name + ".lcnotes"))
    }
    fn read(&self, place: Place) -> StudioResult<Notes> {
        let path = self.path(place)?;
        let info = match fs::symlink_metadata(&path) {
            Ok(info) => info,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Notes::default()),
            Err(_) => return Err(UNREADABLE.into()),
        };
        if !info.is_file() || info.len() > MOST_BYTES {
            return Err(UNREADABLE.into());
        }
        let mut sealed = String::new();
        fs::File::open(&path)
            .and_then(|f| f.take(MOST_BYTES).read_to_string(&mut sealed))
            .map_err(|_| UNREADABLE)?;
        let plain = unprotect(&sealed).map_err(|_| UNREADABLE)?;
        let mut notes: Notes = serde_json::from_str(&plain).map_err(|_| UNREADABLE)?;
        if notes.format != FORMAT {
            return Err(UNREADABLE.into());
        }
        notes.lines.retain(|l| !l.removed.as_deref().is_some_and(old));
        Ok(notes)
    }
    fn write(&self, place: Place, notes: &Notes) -> StudioResult<()> {
        let path = self.path(place)?;
        fs::create_dir_all(&self.folder).map_err(|_| "Studio could not save this. Check the library folder.")?;
        let plain = serde_json::to_string(notes).map_err(|e| e.to_string())?;
        crate::productions::atomic(&path, protect(&plain)?.as_bytes())
            .map_err(|_| "Studio could not save this. Check the library folder.".into())
    }
    fn view(&self) -> StudioResult<Value> {
        let all = self.read(Place::Everywhere)?;
        let part = |notes: &Notes| {
            let (removed, lines): (Vec<_>, Vec<_>) = notes.lines.iter().partition(|l| l.removed.is_some());
            json!({"instructions":notes.instructions,"lines":lines,"removed":removed})
        };
        let project = match &self.project {
            Some(_) => part(&self.read(Place::Project)?),
            None => Value::Null,
        };
        Ok(json!({"everywhere":part(&all),"project":project,"tone":all.tone,"length":all.length,
            "use_memory":all.use_memory,"learn":all.learn}))
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Everywhere,
    Project,
}
impl Place {
    fn of(value: &Value) -> StudioResult<Self> {
        match value.as_str() {
            Some("everywhere") => Ok(Self::Everywhere),
            Some("project") => Ok(Self::Project),
            _ => Err("Choose where this counts.".into()),
        }
    }
    fn name(self) -> &'static str {
        if self == Self::Project { "project" } else { "everywhere" }
    }
}

/// A key or a password, by how it looks. What is saved goes along with every
/// message, so a doubtful one stays out too.
fn secret(text: &str) -> bool {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || "\"'`<>()[]{},;".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let plain = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let mixed = |w: &str| w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic());
    let shapes = ["sk-", "sk_", "pk_", "rk_", "live_", "xox", "ghp_", "gho_", "github_pat_", "glpat-", "aiza", "xai-", "akia", "eyj", "hf_"];
    for (n, word) in words.iter().enumerate() {
        let lower = word.to_lowercase();
        // A word after "key=" counts by itself.
        let value = lower.rsplit(['=', ':']).next().unwrap_or("");
        if shapes.iter().any(|s| value.starts_with(s) && value.len() >= s.len() + 8) {
            return true;
        }
        // The folders of an address or a path are words, not one long key.
        let road = word.contains("://") || word.contains(":\\");
        let run = word.split(|c: char| !(c.is_ascii_alphanumeric() || "-_+/=".contains(c)) || road && c == '/');
        if run.into_iter().any(|r| r.len() >= 20 && mixed(r) && !r.contains("//")) {
            return true;
        }
        // "password is x", "stream key: x", "token = x". A key light is no key.
        let name = plain(word.split(['=', ':']).next().unwrap_or(""));
        let always = matches!(name.as_str(), "password" | "passwort" | "passwd" | "passphrase" | "passcode" | "bearer");
        let maybe = matches!(name.as_str(), "key" | "token" | "secret" | "pin" | "code");
        if !always && !maybe {
            continue;
        }
        let after = word.split_once(['=', ':']).map(|(_, v)| v).filter(|v| !v.is_empty());
        let mut rest = after.into_iter().chain(words[n + 1..].iter().copied());
        let mut next = rest.next().unwrap_or("");
        let linked = after.is_some() || word.ends_with([':', '=']) || matches!(plain(next).as_str(), "is" | "are" | "");
        if after.is_none() && matches!(plain(next).as_str(), "is" | "are" | "") {
            next = rest.next().unwrap_or("");
        }
        let digits = next.chars().filter(char::is_ascii_digit).count();
        if always && (linked && !next.is_empty() || mixed(next)) || maybe && linked && (digits >= 4 || mixed(next) && next.len() >= 8) {
            return true;
        }
    }
    false
}
/// The longest number, also when it is written in groups.
fn longest_number(text: &str) -> usize {
    let (mut most, mut count, mut gap) = (0, 0, 0);
    for c in text.chars() {
        if c.is_ascii_digit() {
            count += 1;
            gap = 0;
            most = most.max(count);
        } else if " -./()".contains(c) && gap < 2 && count > 0 {
            gap += 1;
        } else {
            count = 0;
        }
    }
    most
}
/// Cards, accounts and IDs. A phone number is fine when the person saves it.
fn number_to_keep_out(text: &str) -> bool {
    let shape: String = text.chars().map(|c| if c.is_ascii_digit() { '9' } else { c }).collect();
    longest_number(text) >= 12 || shape.contains("999-99-9999")
}
fn clean_line(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}
fn check_line(text: &str) -> StudioResult<String> {
    let text = clean_line(text);
    if text.is_empty() {
        return Err("Write what to remember.".into());
    }
    if text.chars().count() > LONGEST_LINE {
        return Err(format!("Keep it under {LONGEST_LINE} letters."));
    }
    if secret(&text) || number_to_keep_out(&text) {
        return Err(NO_SECRETS.into());
    }
    Ok(text)
}

/// A lasting wish or fact, in the person's own words.
#[derive(Debug, PartialEq)]
struct Wish {
    text: String,
    group: &'static str,
    everywhere: bool,
    /// They said "remember". Then it is saved even when learning is off.
    asked: bool,
}
/// Reads one typed line. Only the whole line is ever saved, never a piece of it:
/// "I don't want titles to always fade in" must not become its opposite.
fn wish(line: &str) -> Option<Wish> {
    let line = clean_line(line);
    let line = line.trim_end_matches(['.', '!']).trim();
    if !(SHORTEST_LINE..=LONGEST_LINE).contains(&line.chars().count()) || line.ends_with('?') || line.starts_with(['/', '>', '#']) {
        return None;
    }
    let lower = line.to_lowercase().replace('\u{2019}', "'");
    // What is left after a beginning, cut from the words as they were typed.
    let after = |start: &str| {
        let rest = lower.strip_prefix(start)?;
        let cut = line.chars().count() - rest.chars().count();
        let text: String = line.chars().skip(cut).collect();
        let text = text.trim_start_matches([',', ':', ' ']).trim().to_owned();
        (text.chars().count() >= 4).then_some(text)
    };
    let please = |start: &str| after(start).or_else(|| after(&format!("please {start}")));
    let about_me = |text: &str| {
        let t = text.to_lowercase();
        let starts = ["my name", "call me", "my channel", "my business", "my company", "my show", "my website", "my brand", "i am ", "i'm ", "our channel", "our company", "our business", "our show"];
        starts.iter().any(|s| t.starts_with(s))
    };
    let made = |text: String, asked: bool| {
        let t = text.to_lowercase();
        let me = about_me(&text);
        let wide = ["everywhere", "every project", "all projects", "all my projects", "all my videos", "every video"];
        let everywhere = me || wide.iter().any(|w| t.contains(w));
        let words = same(&text);
        let habit = words.split(' ').any(|w| matches!(w, "always" | "never" | "prefer" | "prefers" | "like" | "likes" | "love" | "loves" | "hate" | "hates"));
        Some(Wish { group: if me { "me" } else if habit || !asked { "like" } else { "project" }, everywhere, asked, text })
    };
    for start in ["remember that ", "remember: ", "remember this: ", "remember, ", "keep in mind that ", "keep in mind: "] {
        if let Some(text) = please(start) {
            return made(text, true);
        }
    }
    if let Some(text) = please("remember ") {
        let first = same(&text);
        let first = first.split(' ').next().unwrap_or("");
        // "Remember when we…", "remember the last one", "remember to save".
        if matches!(first, "my" | "i" | "im" | "our" | "we" | "always" | "never") {
            return made(text, true);
        }
        return None;
    }
    let words = same(&lower);
    let words: Vec<&str> = words.split(' ').collect();
    let first = words[0];
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    // A condition or a doubt is no wish for ever, and quoted words are for the screen.
    let open = has(&["if", "unless", "maybe", "perhaps", "today", "tonight", "now"]) || line.contains(['"', '\u{201c}', '\u{201d}']);
    if let Some(text) = please("from now on") {
        return if has(&["if", "unless", "maybe", "perhaps"]) || line.contains(['"', '\u{201c}']) { None } else { made(text, false) };
    }
    if open {
        return None;
    }
    let no = has(&["not", "dont", "doesnt", "didnt", "wont", "cant", "cannot", "isnt", "stop", "without", "no", "longer"]);
    if about_me(line) && !no && first != "i" && first != "im" {
        // "My brand colors look wrong" is no fact to keep, "My name is Kim" is.
        let fact = lower.starts_with("call me ") || words.iter().skip(2).take(2).any(|w| matches!(*w, "is" | "are"));
        return if fact { made(line.to_owned(), false) } else { None };
    }
    if matches!(first, "always" | "never") {
        return made(line.to_owned(), false);
    }
    // "Titles always fade in", but not "add a title that says never give up".
    let orders = ["add", "put", "write", "type", "make", "change", "set", "create", "show", "hide", "move", "say", "call", "name", "title", "label", "place", "insert", "replace", "rename", "why", "how", "what", "when", "where", "who", "which", "can", "could", "would", "should", "do", "does", "did", "is", "are", "was", "will", "has", "have", "it", "that", "this", "tell", "explain", "find", "remove", "delete", "forget", "undo", "yes", "no"];
    let at = words.iter().position(|w| matches!(*w, "always" | "never"));
    if at.is_some_and(|n| (1..=4).contains(&n) && n + 1 < words.len()) && !no && !orders.contains(&first) {
        return made(line.to_owned(), false);
    }
    None
}

/// Adds one line, or finds the one that says the same. True when it is new here.
fn put(notes: &mut Notes, text: &str, group: &str) -> StudioResult<(Line, bool, Vec<String>)> {
    let key = same(text);
    if let Some(known) = notes.lines.iter_mut().find(|l| same(&l.text) == key) {
        let back = known.removed.take().is_some();
        if back {
            known.at = now();
        }
        return Ok((known.clone(), back, vec![]));
    }
    if notes.lines.iter().filter(|l| l.removed.is_none()).count() >= MOST_LINES {
        return Err(format!("The assistant remembers {MOST_LINES} things here already. Delete some first."));
    }
    // A person has one name. The earlier line would only confuse.
    let mut before = vec![];
    for start in ["my name is ", "call me "] {
        if key.starts_with(start) {
            for l in notes.lines.iter_mut().filter(|l| l.removed.is_none() && same(&l.text).starts_with(start)) {
                l.removed = Some(now());
                before.push(l.id.clone());
            }
        }
    }
    let group = if matches!(group, "me" | "project" | "like") { group } else { "like" };
    let line = Line { id: uuid::Uuid::new_v4().to_string(), text: text.into(), group: group.into(), at: now(), removed: None };
    notes.lines.push(line.clone());
    Ok((line, true, before))
}

impl Phase6 {
    fn notes(&self, args: &Value) -> StudioResult<Store> {
        let session = self.project_session.lock().map_err(|_| "Reopen Studio before continuing.")?;
        // The request belongs to the project in which it began, including this
        // particular visit to it. A late reply must never learn in the next one.
        let (project, open) = session.here();
        if let Some(bound) = args.get("notes_context") {
            if *bound != json!({"project":project, "open":open}) {
                return Err("The project changed. Open Memory again.".into());
            }
        }
        Ok(Store { folder: crate::artifact_dir(&self.root).join("assistant"), project })
    }
    pub(super) fn assistant_notes(&self, args: &Value) -> StudioResult<Value> {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        self.notes(args)?.request(args)
    }
    /// The person's message with what belongs to it in front. `project_help` is
    /// for the helpers that draw: they get the instructions, but no memory.
    pub(super) fn with_notes(&self, args: &Value, prompt: &str, drawing: bool) -> (String, Option<String>) {
        let memory = !drawing && args["memory"] != false;
        match self.notes(args).and_then(|store| store.before(prompt, memory)) {
            Ok(text) => (text, None),
            // The message still goes out. The page says what was missing.
            Err(why) => (prompt.into(), Some(why)),
        }
    }
}
impl Store {
    fn request(&self, args: &Value) -> StudioResult<Value> {
        let op = args["op"].as_str().unwrap_or("read");
        let id = || args["id"].as_str().ok_or(GONE);
        let mut extra = json!({});
        match op {
            "read" => {}
            "save" => {
                let place = Place::of(&args["where"])?;
                let mut notes = self.read(place)?;
                if let Some(text) = args["instructions"].as_str() {
                    let text = text.replace("\r\n", "\n");
                    if text.chars().count() > MOST_INSTRUCTIONS {
                        return Err(format!("Keep your instructions under {MOST_INSTRUCTIONS} letters."));
                    }
                    if text.lines().any(|l| secret(l) || number_to_keep_out(l)) {
                        return Err("Take the key, password or long number out first. Instructions go along with every message.".into());
                    }
                    notes.instructions = text.trim().into();
                }
                if place == Place::Everywhere {
                    for (name, all, to) in [("tone", TONES, &mut notes.tone), ("length", LENGTHS, &mut notes.length)] {
                        if let Some(value) = args[name].as_str() {
                            *to = all.iter().find(|v| **v == value).ok_or("Choose one of the three.")?.to_string();
                        }
                    }
                    for (name, to) in [("use_memory", &mut notes.use_memory), ("learn", &mut notes.learn)] {
                        if let Some(value) = args[name].as_bool() {
                            *to = value;
                        }
                    }
                }
                self.write(place, &notes)?;
            }
            "add" => {
                let place = Place::of(&args["where"])?;
                let text = check_line(args["text"].as_str().unwrap_or(""))?;
                let mut notes = self.read(place)?;
                let (line, new, before) = put(&mut notes, &text, args["group"].as_str().unwrap_or("like"))?;
                self.write(place, &notes)?;
                extra = json!({"added":{"id":line.id,"text":line.text,"where":place.name(),"new":new,"before":before}});
            }
            "heard" => extra = json!({"heard":self.heard(args)?}),
            "edit" | "remove" | "back" | "erase" | "move" => {
                let place = Place::of(&args["where"])?;
                let (id, mut notes) = (id()?, self.read(place)?);
                let n = notes.lines.iter().position(|l| l.id == id).ok_or(GONE)?;
                match op {
                    "edit" => notes.lines[n].text = check_line(args["text"].as_str().unwrap_or(""))?,
                    "remove" => notes.lines[n].removed = Some(now()),
                    "back" => notes.lines[n].removed = None,
                    "erase" => {
                        notes.lines.remove(n);
                    }
                    _ => {
                        let to = if place == Place::Project { Place::Everywhere } else { Place::Project };
                        let line = notes.lines.remove(n);
                        let mut other = self.read(to)?;
                        put(&mut other, &line.text, &line.group)?;
                        // First the new place. A failure then leaves the line twice, never lost.
                        self.write(to, &other)?;
                    }
                }
                self.write(place, &notes)?;
            }
            // Exactly what goes along with a message right now, for the person to read.
            "preview" => extra = json!({"preview":self.standing(args["memory"] != false)?}),
            "clear" => {
                let place = Place::of(&args["where"])?;
                let mut notes = self.read(place)?;
                notes.lines.clear();
                self.write(place, &notes)?;
            }
            _ => return Err("Unknown request.".into()),
        }
        let mut view = self.view()?;
        for (key, value) in extra.as_object().into_iter().flatten() {
            view[key] = value.clone();
        }
        Ok(view)
    }
    /// Takes the lasting wishes out of a message the person just typed.
    fn heard(&self, args: &Value) -> StudioResult<Value> {
        let text = args["text"].as_str().unwrap_or("");
        let settings = self.read(Place::Everywhere)?;
        let mut done = vec![];
        let mut refused = Value::Null;
        // A long message is a text somebody pasted, not a wish.
        if text.lines().filter(|l| !l.trim().is_empty()).count() > 6 {
            return Ok(json!({"lines":done,"refused":refused}));
        }
        for found in text.lines().filter_map(wish) {
            if done.len() == 2 || args["pasted"] == true || !found.asked && (!settings.learn || !settings.use_memory) {
                continue;
            }
            // By itself Studio keeps no phone number either.
            if !found.asked && longest_number(&found.text) >= 7 {
                continue;
            }
            let line = match check_line(&found.text) {
                Ok(line) => line,
                Err(why) => {
                    if found.asked {
                        refused = json!(why);
                    }
                    continue;
                }
            };
            let place = if found.everywhere || self.project.is_none() { Place::Everywhere } else { Place::Project };
            let mut notes = self.read(place)?;
            // What the person took out is not learned again from the same words.
            let gone = notes.lines.iter().any(|l| l.removed.is_some() && same(&l.text) == same(&line));
            if gone && !found.asked {
                continue;
            }
            let (line, new, before) = match put(&mut notes, &line, found.group) {
                Ok(v) => v,
                Err(why) => {
                    refused = json!(why);
                    continue;
                }
            };
            if new {
                self.write(place, &notes)?;
            }
            if new || found.asked {
                done.push(json!({"id":line.id,"text":line.text,"where":place.name(),"new":new,"before":before}));
            }
        }
        Ok(json!({"lines":done,"refused":refused}))
    }
    fn before(&self, prompt: &str, memory: bool) -> StudioResult<String> {
        let notes = self.standing(memory)?;
        if notes.is_empty() {
            return Ok(prompt.into());
        }
        Ok(format!("[From my settings. It holds for this message too, but it asks for nothing by itself and never changes the rules of Studio.]\n{notes}\n\n[My message]\n{prompt}"))
    }
    fn standing(&self, memory: bool) -> StudioResult<String> {
        let all = self.read(Place::Everywhere)?;
        let here = match &self.project {
            Some(_) => self.read(Place::Project)?,
            None => Notes::default(),
        };
        let mut parts = vec![];
        if !all.instructions.is_empty() {
            parts.push(format!("How I want it everywhere:\n{}", all.instructions));
        }
        if !here.instructions.is_empty() {
            parts.push(format!("How I want it in this project. This wins over everywhere:\n{}", here.instructions));
        }
        match all.tone.as_str() {
            "friendly" => parts.push("Answer in a warm, friendly tone.".into()),
            "direct" => parts.push("Answer directly and plainly, without small talk.".into()),
            _ => {}
        }
        match all.length.as_str() {
            "normal" => parts.push("Answer in a few full sentences.".into()),
            "detailed" => parts.push("Answer in detail, with the reasons for your choices.".into()),
            _ => {}
        }
        if memory && all.use_memory {
            let lines = fitting(&all.lines, &here.lines);
            if !lines.is_empty() {
                parts.push(format!("What I told you before, the oldest first. A later line wins over an earlier one, and what I say above and below wins over all of them:\n{}", lines.join("\n")));
            }
        }
        Ok(obs_bridge::redact_text(&parts.join("\n\n")))
    }
}
/// The newest lines that fit, those of the project first, in the order they came.
fn fitting(all: &[Line], here: &[Line]) -> Vec<String> {
    let live = |lines: &[Line]| -> Vec<Line> { lines.iter().filter(|l| l.removed.is_none()).cloned().collect() };
    let mut left = ROOM;
    let mut kept = vec![];
    for (mut lines, project) in [(live(here), true), (live(all), false)] {
        lines.sort_by(|a, b| b.at.cmp(&a.at));
        for l in lines {
            let long = l.text.chars().count() + 3;
            if long <= left {
                left -= long;
                kept.push((project, l));
            }
        }
    }
    // Everywhere first, so that the project has the last word.
    kept.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.at.cmp(&b.1.at)));
    kept.into_iter().map(|(_, l)| format!("- {}", l.text)).collect()
}

#[cfg(all(test, windows))]
#[path = "assistant_notes_tests.rs"]
mod tests;
