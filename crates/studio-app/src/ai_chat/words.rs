//! The words of an answer while a model is still writing them.
//!
//! The answer arrives as JSON in small pieces. Only the text of "answer" is
//! read out of it. The steps of the plan never leave here: they are checked as
//! a whole when everything has arrived. So is the answer, and then the finished
//! text takes the place of this one.
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A longer answer is shown when it is finished.
const MOST: usize = 12_000;
/// The page paints this often at most, so more would be lost work.
const PAUSE: Duration = Duration::from_millis(40);

#[derive(Default)]
pub(super) struct Words {
    said: String,
    at: Option<Instant>,
}
impl Words {
    /// An event for the page when there is something new to read. `secret` says
    /// whether a text holds the key that the message went out with.
    pub fn more(&mut self, json: &str, secret: impl Fn(&str) -> bool) -> Option<Value> {
        if json.len() > MOST || self.at.is_some_and(|at| at.elapsed() < PAUSE) {
            return None;
        }
        let (text, whole) = so_far(json)?;
        // The last word may not be complete, and could be the beginning of a key.
        let text = if whole {
            text.as_str()
        } else {
            complete(&text)
        }
        .trim();
        if text.is_empty() || text == self.said || secret(text) {
            return None;
        }
        self.said = text.to_owned();
        self.at = Some(Instant::now());
        Some(json!({"type":"answer","text":obs_bridge::redact_text(text)}))
    }
}
/// Without the word at the end. Scripts that have no spaces are cut nowhere.
fn complete(text: &str) -> &str {
    text.trim_end_matches(|c: char| !c.is_whitespace() && c < '\u{2e80}')
}
/// The text of "answer" as far as it has arrived, and whether that is all of it.
fn so_far(json: &str) -> Option<(String, bool)> {
    let bytes = json.as_bytes();
    // Some servers put the answer into a code block.
    let mut at = json.find('{')? + 1;
    loop {
        at = skip(bytes, at, b" \t\r\n,");
        let (key, next) = string(json, at)?;
        let next = next?;
        at = skip(bytes, next, b" \t\r\n");
        if bytes.get(at) != Some(&b':') {
            return None;
        }
        at = skip(bytes, at + 1, b" \t\r\n");
        if key == "answer" {
            return string(json, at).map(|(text, end)| (text, end.is_some()));
        }
        at = past(json, at)?;
    }
}
fn skip(bytes: &[u8], mut at: usize, what: &[u8]) -> usize {
    while bytes.get(at).is_some_and(|b| what.contains(b)) {
        at += 1;
    }
    at
}
/// The place after a complete value.
fn past(json: &str, mut at: usize) -> Option<usize> {
    let bytes = json.as_bytes();
    let mut depth = 0usize;
    loop {
        match *bytes.get(at)? {
            b'"' => at = string(json, at)?.1?,
            b'{' | b'[' => {
                depth += 1;
                at += 1;
            }
            // The end of the object around it.
            b'}' | b']' if depth == 0 => return None,
            b'}' | b']' => {
                depth -= 1;
                at += 1;
            }
            b',' if depth == 0 => return Some(at),
            _ => {
                at += 1;
                continue;
            }
        }
        if depth == 0 {
            return Some(at);
        }
    }
}
/// The text of a JSON string as far as it is there, and the place after its
/// closing mark. A sign that is only half there is left out.
fn string(json: &str, at: usize) -> Option<(String, Option<usize>)> {
    let rest = json.get(at..)?.strip_prefix('"')?;
    let start = at + 1;
    let mut text = String::new();
    let mut signs = rest.char_indices();
    while let Some((n, c)) = signs.next() {
        match c {
            '"' => return Some((text, Some(start + n + 1))),
            '\\' => {
                let Some((_, code)) = signs.next() else { break };
                match code {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    'r' | 'b' | 'f' => {}
                    'u' => {
                        let Some(first) = four(rest, n + 2) else {
                            break;
                        };
                        let (sign, long) = if (0xd800..0xdc00).contains(&first) {
                            // The other half of an emoji comes in a second code.
                            match rest.get(n + 6..n + 8) {
                                Some("\\u") => {}
                                Some(_) => return None,
                                None => break,
                            }
                            let Some(second) = four(rest, n + 8) else {
                                break;
                            };
                            if !(0xdc00..0xe000).contains(&second) {
                                return None;
                            }
                            (0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00), 10)
                        } else {
                            (first, 4)
                        };
                        text.push(char::from_u32(sign)?);
                        for _ in 0..long {
                            signs.next();
                        }
                    }
                    other => text.push(other),
                }
            }
            c => text.push(c),
        }
    }
    Some((text, None))
}
fn four(text: &str, at: usize) -> Option<u32> {
    u32::from_str_radix(text.get(at..at + 4)?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(json: &str) -> Vec<String> {
        let mut words = Words::default();
        let mut seen = vec![];
        for end in (1..=json.len()).filter(|n| json.is_char_boundary(*n)) {
            words.at = None;
            if let Some(event) = words.more(&json[..end], |t| t.contains("sk-secret")) {
                assert_eq!(event["type"], "answer");
                seen.push(event["text"].as_str().unwrap().to_owned());
            }
        }
        seen
    }
    #[test]
    fn a_reply_cut_at_every_sign_shows_only_whole_words_of_the_answer() {
        let answer = "Größe: \"links\"\\oben\nZweite Zeile 😀 und 字幕です fertig";
        for json in [
            json!({"answer":answer,"calls":[{"tool":"layer","arguments_json":"{\"op\":\"hide\",\"answer\":\"private\"}"}]}).to_string(),
            // The steps first, as some models write it.
            format!(
                r#"{{"calls":[{{"tool":"layer","arguments_json":"{{\"answer\":\"private\"}}"}},{{"answer":"private"}}],"other":[1,true,null,{{"a":"}}"}}],"n":-1.5,"answer":{}}}"#,
                json!(answer)
            ),
            format!("```json\n{}\n```", serde_json::to_string_pretty(&json!({"answer":answer,"calls":[]})).unwrap()),
        ] {
            let seen = all(&json);
            assert_eq!(seen.last().unwrap(), answer, "{json}");
            assert!(seen.len() > 6, "{seen:?}");
            for (n, text) in seen.iter().enumerate() {
                assert!(answer.starts_with(text.as_str()), "{text}");
                assert!(!text.contains("private"));
                assert!(n == 0 || text.len() > seen[n - 1].len());
                let next = answer[text.len()..].chars().next();
                assert!(next.is_none_or(|c| c.is_whitespace() || c >= '\u{2e80}' || text.ends_with(|c| c >= '\u{2e80}')), "{text:?}");
            }
        }
    }
    #[test]
    fn written_codes_are_read_like_the_signs_themselves() {
        let seen = all(r#"{"answer":"Gr\u00fc\u00dfe \ud83d\ude00 \/ fertig jetzt","calls":[]}"#);
        assert_eq!(
            seen,
            [
                "Grüße",
                "Grüße 😀",
                "Grüße 😀 /",
                "Grüße 😀 / fertig",
                "Grüße 😀 / fertig jetzt"
            ]
        );
        // Half an emoji and then something else is no text.
        assert!(all(r#"{"answer":"\ud83dabcdefgh x "}"#).is_empty());
    }
    #[test]
    fn nothing_is_shown_without_an_answer_or_with_a_key_in_it() {
        assert!(all(r#"{"answer":"","calls":[]}"#).is_empty());
        assert!(all(r#"{"calls":[]}"#).is_empty());
        assert!(all("Sorry, I can't do that.").is_empty());
        assert!(all(r#"["answer","x y z"]"#).is_empty());
        let seen = all(r#"{"answer":"Your key is sk-secret-123 here"}"#);
        assert_eq!(seen, ["Your", "Your key", "Your key is"]);
        let seen = all(r#"{"answer":"It says password=hunter2hunter2 there"}"#).join(" ");
        assert!(!seen.contains("hunter2"), "{seen}");
    }
    #[test]
    fn a_long_answer_waits_until_it_is_finished_and_events_have_a_pause() {
        let mut words = Words::default();
        assert!(words
            .more(&format!("{{\"answer\":\"{}", "word ".repeat(3000)), |_| {
                false
            })
            .is_none());
        assert!(words.more("{\"answer\":\"One two", |_| false).is_some());
        assert!(words
            .more("{\"answer\":\"One two three", |_| false)
            .is_none());
        std::thread::sleep(PAUSE);
        assert_eq!(
            words
                .more("{\"answer\":\"One two three", |_| false)
                .unwrap()["text"],
            "One two"
        );
    }
}
