use super::*;
use crate::StudioState;
use std::path::Path;

fn store(folder: &Path, project: Option<&str>) -> Store {
    Store { folder: folder.into(), project: project.map(str::to_owned) }
}
fn ask(s: &Store, args: Value) -> Value {
    s.request(&args).unwrap_or_else(|e| panic!("{args}: {e}"))
}
fn texts(part: &Value) -> Vec<&str> {
    part["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect()
}
const ONE: &str = "11111111-1111-4111-8111-111111111111";
const TWO: &str = "22222222-2222-4222-8222-222222222222";

#[test]
fn nothing_goes_along_until_the_person_writes_something() {
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), Some(ONE));
    assert_eq!(s.before("make it blue", true).unwrap(), "make it blue");
    let view = ask(&s, json!({}));
    assert_eq!(view["tone"], "neutral");
    assert_eq!(view["length"], "short");
    assert_eq!(view["use_memory"], true);
    assert_eq!(view["project"]["lines"], json!([]));
    // Reading makes no files.
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn instructions_and_memory_go_along_and_the_project_has_the_last_word() {
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), Some(ONE));
    ask(&s, json!({"op":"save","where":"everywhere","instructions":"Use simple words.\r\nNo jokes.","tone":"direct","length":"detailed"}));
    ask(&s, json!({"op":"save","where":"project","instructions":"This one is in Spanish."}));
    ask(&s, json!({"op":"add","where":"everywhere","text":"My name is Kim","group":"me"}));
    ask(&s, json!({"op":"add","where":"project","text":"Titles are always white"}));
    let sent = s.before("make a title", true).unwrap();
    let order: Vec<usize> = ["Use simple words.\nNo jokes.", "This one is in Spanish.", "directly and plainly", "in detail",
        "- My name is Kim", "- Titles are always white", "[My message]\nmake a title"]
        .iter().map(|t| sent.find(t).unwrap_or_else(|| panic!("{t} in {sent}"))).collect();
    assert!(order.is_sorted(), "{sent}");
    // The helpers that draw, and a chat with memory off, get no memory.
    let less = s.before("make a title", false).unwrap();
    assert!(less.contains("Use simple words.") && !less.contains("Kim"), "{less}");
    // Another project never sees this one.
    let other = store(d.path(), Some(TWO)).before("make a title", true).unwrap();
    assert!(other.contains("Kim") && !other.contains("Spanish") && !other.contains("white"), "{other}");
    // The page shows the same words that go along.
    let shown = ask(&s, json!({"op":"preview"}));
    assert!(sent.contains(shown["preview"].as_str().unwrap()));
    ask(&s, json!({"op":"save","where":"everywhere","use_memory":false}));
    assert!(!s.before("make a title", true).unwrap().contains("Kim"));
}

#[test]
fn the_files_are_locked_and_a_broken_one_is_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), Some(ONE));
    ask(&s, json!({"op":"add","where":"project","text":"The studio dog is called Biscuit"}));
    let file = d.path().join(format!("{ONE}.lcnotes"));
    let raw = fs::read(&file).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("Biscuit"));
    fs::write(&file, b"broken").unwrap();
    for args in [json!({}), json!({"op":"add","where":"project","text":"Another thing to keep"}), json!({"op":"clear","where":"project"})] {
        assert_eq!(s.request(&args).unwrap_err(), UNREADABLE);
    }
    assert_eq!(s.before("hello", true).unwrap_err(), UNREADABLE);
    assert_eq!(fs::read(&file).unwrap(), b"broken");
    // A project without a saved file has no place for notes, and no name can lead elsewhere.
    for project in [None, Some("..\\other"), Some("everywhere")] {
        let s = store(d.path(), project);
        assert_eq!(s.request(&json!({"op":"add","where":"project","text":"Another thing to keep"})).unwrap_err(), NO_PROJECT);
    }
}

#[test]
fn a_line_can_be_changed_moved_taken_out_and_put_back() {
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), Some(ONE));
    let v = ask(&s, json!({"op":"add","where":"project","text":"  Titles\tare always   white "}));
    let id = v["added"]["id"].clone();
    assert_eq!(texts(&v["project"]), ["Titles are always white"]);
    // The same words again are the same line.
    let again = ask(&s, json!({"op":"add","where":"project","text":"titles are always white."}));
    assert_eq!((&again["added"]["id"], &again["added"]["new"]), (&id, &json!(false)));
    let v = ask(&s, json!({"op":"edit","where":"project","id":id,"text":"Titles are always yellow"}));
    assert_eq!(texts(&v["project"]), ["Titles are always yellow"]);
    let v = ask(&s, json!({"op":"move","where":"project","id":id}));
    assert_eq!((texts(&v["project"]).len(), texts(&v["everywhere"])), (0, vec!["Titles are always yellow"]));
    let id = v["everywhere"]["lines"][0]["id"].clone();
    let v = ask(&s, json!({"op":"remove","where":"everywhere","id":id}));
    assert_eq!((texts(&v["everywhere"]).len(), v["everywhere"]["removed"].as_array().unwrap().len()), (0, 1));
    assert!(!s.before("x", true).unwrap().contains("yellow"));
    let v = ask(&s, json!({"op":"back","where":"everywhere","id":id}));
    assert_eq!(texts(&v["everywhere"]), ["Titles are always yellow"]);
    ask(&s, json!({"op":"remove","where":"everywhere","id":id}));
    let v = ask(&s, json!({"op":"erase","where":"everywhere","id":id}));
    assert_eq!(v["everywhere"]["removed"], json!([]));
    assert_eq!(s.request(&json!({"op":"back","where":"everywhere","id":id})).unwrap_err(), GONE);
    // After 30 days a removed line is gone by itself.
    let long_ago = (chrono::Utc::now() - chrono::Duration::days(31)).to_rfc3339();
    let mut notes = Notes::default();
    notes.lines.push(Line { id: "a".into(), text: "Old wish of mine".into(), removed: Some(long_ago), ..Default::default() });
    s.write(Place::Everywhere, &notes).unwrap();
    assert_eq!(ask(&s, json!({}))["everywhere"]["removed"], json!([]));
}

#[test]
fn limits_hold_and_a_long_memory_never_crowds_out_the_message() {
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), Some(ONE));
    let long = "a ".repeat(200);
    assert!(s.request(&json!({"op":"add","where":"project","text":long})).unwrap_err().contains("300"));
    assert!(s.request(&json!({"op":"save","where":"project","instructions":"b ".repeat(2_500)})).unwrap_err().contains("4000"));
    assert!(s.request(&json!({"op":"save","where":"everywhere","tone":"rude"})).is_err());
    let mut notes = Notes::default();
    for n in 0..MOST_LINES {
        let text = format!("Wish {n} {}", "word ".repeat(50));
        notes.lines.push(Line { id: n.to_string(), text, at: format!("2026-01-01T00:{:02}:{:02}.000Z", n / 60, n % 60), ..Default::default() });
    }
    s.write(Place::Project, &notes).unwrap();
    assert!(s.request(&json!({"op":"add","where":"project","text":"One more wish of mine"})).unwrap_err().contains("200"));
    let sent = s.before("make a title", true).unwrap();
    assert!(sent.len() < ROOM + 1_000, "{}", sent.len());
    assert!(sent.contains("Wish 199 ") && !sent.contains("Wish 3 "));
}

#[test]
fn keys_passwords_and_long_numbers_stay_out() {
    for text in [
        "My key is sk-proj-abcdEFGH1234567890", "remember live_123456789_abcdefgh", "the password is hunter2", "Password: swordfish",
        "token = abc12345xyz", "stream key: a1b2-c3d4-e5f6-g7h8", "Bearer eyJhbGciOiJIUzI1NiJ9.x", "Use AKIAIOSFODNN7EXAMPLE here",
        "door code is 4921", "aB3dE5fG7hI9jK1lM3nO5pQ7", "card 4111 1111 1111 1111", "my number is 123-45-6789", "xoxb-1234567890-abcdef",
    ] {
        assert!(check_line(text).is_err(), "{text}");
    }
    for text in [
        "Always use a key light from the left", "My channel is Leaks & Logic", "Cut every 4 seconds", "Titles use #F5C518",
        "I never want a password prompt on screen", "Our show starts at 18:30 on Tuesday", "The key color is green", "Call the shop at 555-867-5309",
        "Files go to D:\\Videos\\2026\\Finals", "Say the code word at the end", "Use https://example.com/a/very/long/address/2026",
    ] {
        assert_eq!(check_line(text), Ok(text.into()), "{text}");
    }
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), None);
    assert!(s.request(&json!({"op":"save","where":"everywhere","instructions":"Be kind.\nThe password is hunter2"})).is_err());
    assert_eq!(ask(&s, json!({}))["everywhere"]["instructions"], "");
}

#[test]
fn only_a_whole_lasting_wish_is_learned() {
    let found = |t: &str| wish(t).map(|w| (w.text, w.group, w.everywhere, w.asked));
    let yes = |t: &str, text: &str, group: &'static str, everywhere: bool, asked: bool| {
        assert_eq!(found(t), Some((text.into(), group, everywhere, asked)), "{t}");
    };
    yes("Remember that the client hates red.", "the client hates red", "like", false, true);
    yes("remember that our show is on Tuesday", "our show is on Tuesday", "me", true, true);
    yes("Please remember: the intro is 8 seconds long", "the intro is 8 seconds long", "project", false, true);
    yes("remember my channel is Leaks & Logic", "my channel is Leaks & Logic", "me", true, true);
    yes("From now on, keep answers short", "keep answers short", "like", false, false);
    yes("From now on don\u{2019}t use emojis in any of all my videos", "don\u{2019}t use emojis in any of all my videos", "like", true, false);
    yes("Always fade titles in", "Always fade titles in", "like", false, false);
    yes("Never cover my face!", "Never cover my face", "like", false, false);
    yes("My name is Kim", "My name is Kim", "me", true, false);
    yes("Titles should always be white", "Titles should always be white", "like", false, false);
    for no in [
        "I don't want titles to always fade in", "Stop always zooming in", "If it is dark, always add light", "Do you always answer this way?",
        "Add a title that says Never give up", "Add the text \"Always be kind\"", "Make the title say always open", "why is it always so dark",
        "It always crashes here", "remember when we did the red one", "remember to save", "remember the last one", "always",
        "My brand colors look wrong", "My name is not on the title", "I am tired of this", "never", "/obs_select_scene {\"name\":\"always\"}",
        "> Always fade titles in", "make it blue", "Maybe never do that again", "From now on, if it rains, use the blue one",
    ] {
        assert_eq!(found(no), None, "{no}");
    }
}

#[test]
fn what_was_heard_is_saved_once_and_can_be_switched_off() {
    let d = tempfile::tempdir().unwrap();
    let s = store(d.path(), Some(ONE));
    let hear = |s: &Store, text: &str| ask(s, json!({"op":"heard","text":text}));
    let v = hear(&s, "Make the title bigger.\nAlways fade titles in.");
    assert_eq!((&v["heard"]["lines"][0]["text"], &v["heard"]["lines"][0]["where"]), (&json!("Always fade titles in"), &json!("project")));
    assert_eq!(hear(&s, "always fade titles in")["heard"]["lines"], json!([]));
    // Taken out by the person: the same words alone don't bring it back, "remember" does.
    let id = v["heard"]["lines"][0]["id"].clone();
    ask(&s, json!({"op":"remove","where":"project","id":id}));
    assert_eq!(texts(&hear(&s, "always fade titles in")["project"]).len(), 0);
    assert_eq!(texts(&hear(&s, "remember always fade titles in")["project"]).len(), 1);
    // A new name replaces the old one, and says so.
    hear(&s, "My name is Kim");
    let v = hear(&s, "My name is Robin");
    assert_eq!(texts(&v["everywhere"]), ["My name is Robin"]);
    assert_eq!(v["heard"]["lines"][0]["before"].as_array().unwrap().len(), 1);
    // A key is refused out loud only when the person asked to keep it.
    assert_eq!(hear(&s, "remember that the password is hunter2")["heard"]["refused"], NO_SECRETS);
    assert_eq!(hear(&s, "Always use sk-proj-abcdEFGH1234567890")["heard"], json!({"lines":[],"refused":null}));
    assert_eq!(hear(&s, "My name is Kim, 555-867-5309")["heard"]["lines"], json!([]));
    // Pasted text and long texts teach nothing.
    assert_eq!(ask(&s, json!({"op":"heard","text":"Never say hello","pasted":true}))["heard"]["lines"], json!([]));
    assert_eq!(ask(&s, json!({"op":"heard","text":"Remember that the title is red","pasted":true}))["heard"]["lines"], json!([]));
    assert_eq!(hear(&s, &"Never say hello\n".repeat(7))["heard"]["lines"], json!([]));
    ask(&s, json!({"op":"save","where":"everywhere","learn":false}));
    assert_eq!(hear(&s, "Never say hello")["heard"]["lines"], json!([]));
    assert_eq!(hear(&s, "Remember that we never say hello")["heard"]["lines"][0]["new"], true);
    // Without a saved project it counts everywhere.
    let free = tempfile::tempdir().unwrap();
    assert_eq!(hear(&store(free.path(), None), "Always fade titles in")["heard"]["lines"][0]["where"], "everywhere");
}

#[test]
fn the_program_itself_knows_which_project_is_open() {
    let d = tempfile::tempdir().unwrap();
    let studio = StudioState::mock().unwrap();
    let app = Phase6::new(studio.clone(), d.path().into());
    let add = json!({"op":"add","where":"project","text":"Titles are always white"});
    assert_eq!(app.request("assistant_notes", add.clone()).unwrap_err(), NO_PROJECT);
    let new = app.production_request("new", json!({})).unwrap();
    app.production_request("activate", json!({"open":new["open"],"id":null})).unwrap();
    let saved = app.production_request("save", json!({"open":new["open"],"id":null,"title":"Test","edit":{}})).unwrap();
    let mut own = add.clone();
    own["notes_context"] = json!({"project":saved["id"],"open":new["open"]});
    app.request("assistant_notes", own.clone()).unwrap();
    let mut old_visit = own.clone();
    old_visit["notes_context"]["open"] = json!("earlier");
    assert!(app.request("assistant_notes", old_visit).unwrap_err().contains("project changed"));
    let folder = crate::artifact_dir(d.path()).join("assistant");
    assert!(folder.join(format!("{}.lcnotes", saved["id"].as_str().unwrap())).is_file());
    let (sent, missing) = app.with_notes(&json!({}), "make a title", false);
    assert!(sent.contains("Titles are always white") && missing.is_none(), "{sent}");
    assert_eq!(app.with_notes(&json!({"memory":false}), "make a title", false).0, "make a title");
    assert_eq!(app.with_notes(&json!({}), "make a title", true).0, "make a title");
    // Another project starts clean, and a broken file never stops a message.
    let next = app.production_request("new", json!({})).unwrap();
    app.production_request("activate", json!({"open":next["open"],"id":null})).unwrap();
    assert!(app.request("assistant_notes", own.clone()).unwrap_err().contains("project changed"));
    let (text, problem) = app.with_notes(&own,"new words",false);
    assert_eq!(text,"new words");
    assert!(problem.unwrap().contains("project changed"));
    assert_eq!(app.with_notes(&json!({}), "make a title", false).0, "make a title");
    fs::write(folder.join("everywhere.lcnotes"), "broken").unwrap();
    assert_eq!(app.with_notes(&json!({}), "make a title", false), ("make a title".into(), Some(UNREADABLE.into())));
    studio.shutdown().unwrap();
}
