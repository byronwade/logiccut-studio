//! Suggest filler words with a reason. This only reads words and never cuts: a person
//! approves suggestions, and the edit takes the approved ones.
use crate::{edit::text, words, Word};
use media_core::{round, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

/// A pause at least this long sets a word apart, like a comma.
const APART: f64 = 0.18;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// Sounds that carry no meaning, repeats and false starts.
    Sure(&'static str),
    /// Set apart from the sentence, so probably filler. Listen first.
    Check(&'static str),
    /// Looks like a filler but does work in the sentence.
    Keep(&'static str),
}
use Verdict::*;

struct Token {
    plain: String,
    /// Set apart from the word before or after, by punctuation or a pause.
    before: bool,
    after: bool,
    /// Starts or ends a sentence.
    first: bool,
    last: bool,
    quoted: bool,
}

fn sounds(language: &str) -> Option<&'static [&'static str]> {
    Some(match language {
        "en" => &["um", "uhm", "uh", "er", "erm", "ehm", "hm", "mm"],
        "de" => &["äh", "ähm", "öh", "öhm", "hm"],
        "fr" => &["euh", "heu", "hm"],
        "es" => &["ehm", "em", "mm", "hm"],
        "it" => &["ehm", "mm", "hm"],
        "nl" => &["eh", "ehm", "uh", "uhm", "hm"],
        "pt" => &["hum", "ahn", "hã", "hm"],
        _ => return None,
    })
}

/// "Ummm" and "um" are the same sound.
fn squeeze(word: &str) -> String {
    let mut s: String = word.into();
    s.clear();
    for c in word.chars() {
        if !s.ends_with(c) {
            s.push(c);
        }
    }
    s
}

/// "35 mm" is a length, not a hesitation.
fn is_number(word: &str) -> bool {
    const NAMES: [&str; 30] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety", "hundred", "thousand", "half"];
    word.ends_with(|c: char| c.is_ascii_digit()) || word.rsplit('-').next().is_some_and(|w| NAMES.contains(&w))
}

fn tokens(words: &[Word]) -> Vec<Token> {
    const STOPS: [char; 5] = ['.', '?', '!', '\u{2026}', ':'];
    let ends = |w: &Word, set: &[char]| w.text.trim().trim_end_matches(['"', '\u{201d}', '\'', ')']).ends_with(set);
    let mark = |w: &Word| ends(w, &[',', ';', '\u{2014}', '\u{2013}', '-']) || ends(w, &STOPS);
    (0..words.len()).map(|i| {
        let (w, prev, next) = (&words[i], i.checked_sub(1).map(|p| &words[p]), words.get(i + 1));
        let raw = w.text.trim();
        Token {
            plain: raw.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().replace('\u{2019}', "'"),
            before: prev.is_none_or(|p| mark(p) || w.start - p.end >= APART),
            after: mark(w) || next.is_none_or(|n| n.start - w.end >= APART),
            first: prev.is_none_or(|p| ends(p, &STOPS)),
            last: ends(w, &STOPS) || next.is_none(),
            quoted: raw.starts_with(['"', '\u{201c}', '\u{2018}', '\'']) && raw.trim_end_matches([',', '.', '?', '!']).ends_with(['"', '\u{201d}', '\u{2019}', '\'']),
        }
    }).collect()
}

/// Whether the sentence is about the sound at `i`: "Um, uh, and er are filler words." A comma or
/// a pause after the word means nothing then.
fn talked_about(words: &[Word], list: &[Token], i: usize, sounds: &[&str]) -> bool {
    const ABOUT: [&str; 24] = ["word", "words", "filler", "fillers", "spell", "spells", "spelled", "spelt", "spelling", "pronounce", "pronounced", "pronunciation", "syllable", "syllables", "vowel", "vowels", "noun", "verb", "interjection", "hesitation", "hesitations", "dictionary", "transcript", "transcripts"];
    const CAN_ASK: [&str; 23] = ["is", "isn't", "are", "aren't", "was", "wasn't", "were", "weren't", "can", "can't", "could", "will", "won't", "would", "should", "may", "might", "must", "does", "doesn't", "did", "has", "had"];
    const DOES: [&str; 44] = ["comes", "came", "come", "means", "mean", "meant", "sounds", "sound", "counts", "count", "appears", "appear", "shows", "occurs", "occur", "happens", "refers", "stands", "belongs", "works", "work", "makes", "make", "takes", "goes", "gets", "helps", "seems", "looks", "feels", "fills", "fill", "signals", "gives", "buys", "tells", "starts", "begins", "ends", "rhymes", "differs", "differ", "became", "becomes"];
    const PERSON: [&str; 17] = ["i", "you", "he", "she", "it", "we", "they", "this", "that", "these", "those", "there", "your", "my", "our", "anyone", "everyone"];
    const BETWEEN: [&str; 15] = ["also", "often", "usually", "just", "really", "actually", "sometimes", "always", "never", "only", "probably", "basically", "simply", "generally", "typically"];
    const OFTEN: [&str; 9] = ["too", "a", "every", "all", "constantly", "again", "twice", "when", "whenever"];
    let word = |k: usize| list.get(k).map_or("", |t| t.plain.as_str());
    let sound = |k: usize| sounds.contains(&squeeze(word(k)).as_str());
    // A transcript can come without full stops, so do not look far.
    let from = (i.saturating_sub(8)..=i).rev().find(|k| list[*k].first).unwrap_or(i.saturating_sub(8));
    let to = (i..list.len().min(i + 9)).find(|k| list[*k].last).unwrap_or(list.len().min(i + 9) - 1);
    if (from..=to).any(|k| ABOUT.contains(&word(k))) {
        return true;
    }
    // Go to both ends of a list such as "um, uh, and er". In "um, and, uh" the "and" stands alone.
    let joins = |k: usize| k > from && k < to && ["and", "or"].contains(&word(k)) && sound(k - 1) && sound(k + 1) && !list[k].after;
    let part = |k: usize| sound(k) || joins(k);
    let start = (from..=i).rev().take_while(|k| part(*k)).last().unwrap_or(i);
    let end = (i..=to).take_while(|k| part(*k)).last().unwrap_or(i);
    if (start..=end).any(joins) {
        return true;
    }
    // "I say, um, a lot."
    if start > from && ["say", "says", "said", "saying"].contains(&word(start - 1)) && end < to && OFTEN.contains(&word(end + 1)) {
        return word(end + 1) != "a" || ["lot", "bit"].contains(&word(end + 2));
    }
    // The word does something: "Um, is spelled with a u." But "Um, is this on?" asks something.
    let verb = (end + 1..=to).find(|k| !BETWEEN.contains(&word(*k)));
    verb.is_some_and(|v| {
        let asks = PERSON.contains(&word(v + 1)) || ["the", "a", "an"].contains(&word(v + 1)) && words[to].text.contains('?');
        start == from && (DOES.contains(&word(v)) || CAN_ASK.contains(&word(v)) && !asks)
    })
}

/// Look at the words from `i`. Returns how many words the finding covers.
fn judge(words: &[Word], list: &[Token], i: usize, sounds: &[&str], english: bool) -> Option<(usize, Verdict)> {
    let word = |k: usize| list.get(k).map_or("", |t| t.plain.as_str());
    let prev = if i > 0 { word(i - 1) } else { "" };
    let (t, next) = (&list[i], word(i + 1));
    let one_of = |w: &str, set: &[&str]| set.contains(&w);
    let raw = words[i].text.trim();

    if one_of(&t.plain, &["uh-huh", "mm-hmm", "mhm", "uh-oh", "nuh-uh", "mm-mm", "uh-uh"]) {
        return Some((1, Keep("This is an answer or a reaction.")));
    }
    let short = squeeze(&t.plain);
    // One "m" alone is a letter. Two or more are a sound.
    let hum = short == "m" && t.plain.len() > 1;
    if hum && !list[i].before && is_number(prev) {
        return Some((1, Keep("This is a measurement.")));
    }
    if one_of(&short, sounds) || hum && sounds.contains(&"mm") {
        if t.quoted || one_of(prev, &["word", "words", "every", "say", "saying", "sound"]) && !list[i].before {
            return Some((1, Keep("The speaker is talking about this word.")));
        }
        if t.plain == "er" && raw.starts_with("ER") || t.plain == "err" {
            return Some((1, Keep("This is a real word or a name.")));
        }
        if !t.after && one_of(next, &["huh", "oh", "uh"]) && one_of(&t.plain, &["uh", "nuh"]) || hum && one_of(&squeeze(next), &["hm", "m"]) && next.len() > 1 {
            return Some((2, Keep("This is an answer or a reaction.")));
        }
        if one_of(&short, &["hm", "m"]) && t.first && t.last {
            return Some((1, Keep("This stands alone, so it may be a reaction.")));
        }
        if hum {
            return Some((1, Check("This can be a hesitation or show enjoyment.")));
        }
        if english && talked_about(words, list, i, sounds) {
            return Some((1, Check("The speaker may be talking about this word. Listen first.")));
        }
        // It is only surely a filler when it is set apart on both sides.
        if !t.before || !t.after {
            return Some((1, Check("Probably a hesitation, but it runs into the sentence. Listen first.")));
        }
        return Some((1, Sure("A hesitation sound with no meaning.")));
    }
    if raw.ends_with('-') && !t.plain.is_empty() && next.starts_with(&t.plain) {
        return Some((1, Sure("A word that was started and then said in full.")));
    }
    if !english {
        return None;
    }
    if t.plain == next && !t.last && words[i + 1].start - words[i].end < 1. {
        return if one_of(next, &["i", "the", "a", "an", "and", "we", "my", "he", "she", "they", "but", "it's", "i'm", "our", "because"]) {
            Some((1, Sure("Said twice in a row. The second one stays.")))
        // These can end one part of a sentence and start the next: "I told you you were right."
        } else if one_of(next, &["to", "in", "of", "you", "if", "for", "it", "with", "on", "at", "this", "when", "what", "how"]) {
            Some((1, Check("Said twice in a row, which can be right. Listen first.")))
        } else if one_of(next, &["had", "that", "is", "very", "really", "so", "no", "yes", "bye", "many", "never", "far", "more"]) {
            Some((2, Keep("Saying this twice can be right.")))
        } else {
            None
        };
    }

    let apart = |n: usize| t.before && list[i + n - 1].after;
    match (t.plain.as_str(), next) {
        ("you", "know") => Some((2, if one_of(prev, &["as", "do", "did", "if", "let", "that", "what", "when", "because", "don't"]) {
            Keep("\u{201c}Know\u{201d} is the verb here.")
        } else if apart(2) && !list[i].after {
            Check("Set apart from the sentence, so probably a filler.")
        } else {
            Keep("\u{201c}Know\u{201d} is the verb here.")
        })),
        ("i", "mean") => Some((2, if apart(2) && !t.after && !one_of(prev, &["what", "that", "do", "if"]) {
            Check("Set apart from the sentence, so probably a filler.")
        } else {
            Keep("\u{201c}Mean\u{201d} is the verb here.")
        })),
        ("sort" | "kind", "of") => Some((2, if apart(2) && !t.after {
            Check("Set apart from the sentence, so probably a filler.")
        } else {
            Keep("This softens or names something.")
        })),
        ("like", _) => Some((1, if t.last || one_of(prev, &["would", "i'd", "you'd", "we'd", "they'd", "he'd", "she'd", "don't", "didn't", "doesn't", "looks", "look", "looked", "feels", "feel", "felt", "sounds", "sound", "seems", "tastes", "to", "something", "things", "just", "really", "nothing", "anything", "more"]) && !t.before {
            Keep("\u{201c}Like\u{201d} compares or means enjoy here.")
        } else if apart(1) {
            Check("Set apart from the sentence, so probably a filler.")
        } else {
            Keep("\u{201c}Like\u{201d} compares or means enjoy here.")
        })),
        ("so", _) => Some((1, if t.first && t.after && !t.last {
            Check("Opens a sentence and is followed by a pause.")
        } else {
            Keep("\u{201c}So\u{201d} links or strengthens here.")
        })),
        ("basically" | "actually" | "literally" | "honestly" | "obviously", _) => Some((1, if apart(1) && !(t.first && t.last) {
            Check("Set apart from the sentence. Cut it if nothing is lost.")
        } else {
            Keep("This word is part of the sentence.")
        })),
        ("right" | "okay" | "well", _) if t.before && t.after && !(t.first && t.last) => {
            Some((1, Check("Set apart from the sentence. Cut it if it is only a habit.")))
        }
        _ => None,
    }
}

/// Every finding as (first word, count, verdict).
pub fn find(words: &[Word], language: &str) -> Vec<(usize, usize, Verdict)> {
    let list = tokens(words);
    let language = language.to_lowercase();
    let sounds = sounds(language.get(..2).unwrap_or("")).unwrap_or(&[]);
    let mut found = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let hit = judge(words, &list, i, sounds, language.starts_with("en"));
        if let Some((n, verdict)) = hit {
            let n = n.min(words.len() - i);
            found.push((i, n, verdict));
            i += n;
        } else {
            i += 1;
        }
    }
    found
}

fn names(config: &Value, key: &str) -> Result<Vec<Vec<String>>> {
    if config[key].is_null() {
        return Ok(vec![]);
    }
    let list = Vec::<String>::deserialize(&config[key]).map_err(|_| format!("{key} must be a list of words"))?;
    Ok(list.iter().map(|p| p.split_whitespace().map(|w| w.to_lowercase().replace('\u{2019}', "'")).collect()).filter(|p: &Vec<String>| !p.is_empty()).collect())
}

pub fn job(_: &Path, config: &Value) -> Result<Value> {
    let (words, spoken) = words(config)?.ok_or("Give the words or a transcript to look through")?;
    let language = match &config["language"] {
        Value::Null => spoken.unwrap_or_else(|| "en".into()),
        v => v.as_str().ok_or("language must be a code such as en")?.into(),
    };
    let (extra, ignore) = (names(config, "extra")?, names(config, "ignore")?);
    let list = tokens(&words);
    let same = |i: usize, phrase: &Vec<String>| {
        i + phrase.len() <= list.len() && phrase.iter().zip(&list[i..]).all(|(a, b)| *a == b.plain)
    };
    let mut found = find(&words, &language);
    found.retain(|(i, n, _)| !ignore.iter().any(|p| p.len() == *n && same(*i, p)));
    // A person's own words win over the rules. The longest one that fits is taken first.
    let mut own: Vec<(usize, usize, Verdict)> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let longest = extra.iter().filter(|p| same(i, p)).map(Vec::len).max();
        own.extend(longest.map(|n| (i, n, Check("On your own list."))));
        i += longest.unwrap_or(1);
    }
    let mut taken = vec![false; words.len()];
    own.iter().for_each(|(i, n, _)| taken[*i..i + n].fill(true));
    found.retain(|(i, n, _)| !taken[*i..i + n].contains(&true));
    found.extend(own);
    found.sort_by_key(|f| f.0);

    let (mut suggestions, mut kept, mut seconds) = (Vec::new(), Vec::new(), 0.);
    for (i, n, verdict) in found {
        let end = i + n;
        let around = |from: usize, to: usize| text(&words[from.min(words.len())..to.min(words.len())]);
        let mut item = json!({
            "range": [i, end], "text": text(&words[i..end]), "start": round(words[i].start), "end": round(words[end - 1].end),
            "before": around(i.saturating_sub(5), i), "after": around(end, end + 5),
        });
        let (confidence, reason) = match verdict {
            Sure(r) => ("high", r),
            Check(r) => ("check", r),
            Keep(r) => {
                item["reason"] = r.into();
                kept.push(item);
                continue;
            }
        };
        seconds += words[end - 1].end - words[i].start;
        let gap = |a: Option<&Word>, b: Option<&Word>| a.zip(b).is_none_or(|(a, b)| b.start - a.end >= 0.03);
        item["confidence"] = confidence.into();
        item["reason"] = reason.into();
        item["runs_into_speech"] = (!gap(i.checked_sub(1).map(|p| &words[p]), words.get(i)) || !gap(words.get(end - 1), words.get(end))).into();
        suggestions.push(item);
    }
    let mut result = json!({
        "words": words.len(), "language": language, "suggestions": suggestions, "kept": kept,
        "seconds_if_all_removed": round(seconds),
    });
    if sounds(&result["language"].as_str().unwrap().to_lowercase().chars().take(2).collect::<String>()).is_none() {
        result["note"] = "Studio has no filler list for this language. Add your own words with extra.".into();
    }
    Ok(result)
}
