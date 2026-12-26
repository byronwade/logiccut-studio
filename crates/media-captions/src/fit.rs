//! Make captions readable: line breaks at natural pauses, a comfortable pace, clean
//! gaps, and times that land on the video's own frames.
use crate::{
    model::{Cue, Run, Style, Track},
    flag, number,
    video::Grid,
    Result,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use unicode_linebreak::linebreaks;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Debug)]
pub struct Rules {
    pub max_chars: usize,
    pub max_lines: usize,
    pub max_cps: f64,
    pub min_gap: i64,
    pub min_seconds: f64,
    pub max_seconds: f64,
    pub pause: f64,
    pub split: bool,
    pub rewrap: bool,
    /// Lengthen short captions and open small gaps, not only snap to frames.
    pub retime: bool,
}

impl Rules {
    pub fn parse(config: &Value, chars: f64, lines: f64) -> Result<Self> {
        let rules = Self {
            max_chars: number(config, "max_chars", chars, 4., 200.)? as usize,
            max_lines: number(config, "max_lines", lines, 1., 6.)? as usize,
            max_cps: number(config, "max_cps", 20., 5., 60.)?,
            min_gap: number(config, "min_gap_frames", 2., 0., 60.)? as i64,
            min_seconds: number(config, "min_seconds", 0.8, 0., 10.)?,
            max_seconds: number(config, "max_seconds", 7., 0.5, 60.)?,
            pause: number(config, "pause_seconds", 0.7, 0.1, 10.)?,
            split: flag(config, "split", true)?,
            rewrap: flag(config, "rewrap", false)?,
            retime: flag(config, "retime", true)?,
        };
        if rules.min_seconds > rules.max_seconds {
            return Err("min_seconds cannot be more than max_seconds".into());
        }
        Ok(rules)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Flag {
    /// Counted from 1. Zero means the whole track.
    pub cue: usize,
    pub start: f64,
    pub problem: &'static str,
    pub detail: String,
}

/// Words that should not be left hanging at the end of a line.
fn weak(word: &str, language: &str) -> bool {
    let list: &[&str] = match language.split('-').next().unwrap_or("") {
        "" | "en" => &["a", "an", "the", "of", "to", "in", "on", "at", "by", "for", "from", "with", "and", "or", "but", "nor", "so", "if", "as", "than", "that", "this", "these", "those", "my", "your", "his", "her", "its", "our", "their", "is", "are", "was", "were", "be", "been", "i", "we", "you", "he", "she", "they", "not", "very", "mr", "mrs", "ms", "dr"],
        "es" => &["el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "a", "al", "en", "con", "por", "para", "y", "e", "o", "u", "que", "se", "su", "sus", "mi", "tu", "no", "es", "lo", "como", "sin"],
        "fr" => &["le", "la", "les", "un", "une", "des", "du", "de", "à", "au", "aux", "en", "dans", "avec", "pour", "par", "et", "ou", "que", "qui", "se", "sa", "son", "ses", "mon", "ma", "mes", "ne", "pas", "ce", "cette", "est", "je", "tu", "il", "elle", "on", "nous", "vous"],
        "de" => &["der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "und", "oder", "aber", "zu", "zum", "zur", "in", "im", "an", "am", "auf", "mit", "von", "vom", "für", "bei", "dass", "ist", "nicht", "ich", "du", "er", "sie", "es", "wir", "ihr", "mein", "dein", "sein"],
        "it" => &["il", "lo", "la", "i", "gli", "le", "un", "uno", "una", "di", "del", "della", "a", "al", "alla", "in", "nel", "con", "per", "e", "o", "che", "si", "non", "è", "mi", "ti", "ci"],
        "pt" => &["o", "a", "os", "as", "um", "uma", "de", "do", "da", "dos", "das", "em", "no", "na", "nos", "nas", "com", "por", "para", "e", "ou", "que", "se", "não", "é", "seu", "sua", "meu", "minha"],
        _ => return false,
    };
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    if word.is_empty() || word.len() > 8 {
        return false; // every listed word is shorter
    }
    list.contains(&word) || word.starts_with(char::is_uppercase) && list.contains(&word.to_lowercase().as_str())
}

/// "Dr." and its like belong to the name after them, and do not end a sentence.
fn title(before: &str) -> bool {
    let last = before.trim_end().rsplit(char::is_whitespace).next().unwrap_or("").trim_start_matches(|c: char| !c.is_alphanumeric());
    ["Mr.", "Mrs.", "Ms.", "Dr.", "Prof.", "Sgt.", "Capt.", "Rev.", "Sr.", "Sra.", "Srta.", "Dra.", "Mme.", "Mlle.", "Hr.", "Sig."].contains(&last)
}

/// How good a place the end of this text is to stop, higher is better.
fn stop(before: &str, after: &str, language: &str) -> f64 {
    if title(before) {
        return -1.;
    }
    let before = before.trim_end();
    let end = before.trim_end_matches(['"', '\'', ')', '”', '’', '»', '」', '』']);
    match end.chars().last() {
        Some('.' | '!' | '?' | '…' | '。' | '！' | '？' | '؟' | '۔') => return 1.,
        Some(',' | ';' | ':' | '—' | '–' | '،' | '、' | '，' | '；' | '：') => return 0.6,
        _ => {}
    }
    let last = before.rsplit(char::is_whitespace).next().unwrap_or("");
    let next = after.split_whitespace().next().unwrap_or("");
    let capital = |w: &str| w.chars().next().is_some_and(char::is_uppercase);
    let (left, right) = (before.chars().last().and_then(script), after.chars().next().and_then(script));
    let hiragana = after.starts_with(|c: char| ('ぁ'..='ゖ').contains(&c));
    if weak(last, language) {
        -0.6
    } else if hiragana {
        -0.5 // usually the ending of the word before it
    } else if left == Some("Kana") && right == Some("Han") {
        0.4
    } else if capital(last) && capital(next) || last.ends_with(|c: char| c.is_ascii_digit()) {
        -0.3 // names, and numbers with their units
    } else if weak(next, language) {
        0.2
    } else {
        0.
    }
}

fn hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

fn wide(c: char) -> bool {
    c.width() == Some(2) && !hangul(c)
}

/// Where a line may end. Korean is written with spaces, so its words stay whole.
fn openings(text: &str) -> impl Iterator<Item = usize> + '_ {
    linebreaks(text).map(|b| b.0).filter(|at| *at == text.len() || !(text[..*at].ends_with(hangul) && text[*at..].starts_with(hangul)))
}

/// Byte offsets where new lines should begin, for one paragraph.
fn breaks(text: &str, max: usize, language: &str) -> Vec<usize> {
    if text.width() <= max {
        return vec![];
    }
    let mut points = vec![0];
    points.extend(openings(text));
    let n = points.len() - 1;
    let parts: Vec<(usize, usize)> = points.windows(2).map(|p| (text[p[0]..p[1]].width(), text[p[0]..p[1]].trim_end().width())).collect();
    // Fewest lines first, then even lengths, then natural stops.
    let mut best = vec![(f64::MAX, 0usize); n + 1];
    best[0].0 = 0.;
    for j in 1..=n {
        // Worth a whole extra line, unlike any other weak place to stop.
        let split_name = if j < n && title(&text[points[j - 1]..points[j]]) { 25. } else { 0. };
        let score = if j < n { stop(&text[points[j - 1]..points[j]], &text[points[j]..points[(j + 1).min(n)]], language) } else { 0. };
        let mut before = 0;
        for i in (0..j).rev() {
            if i + 1 < j {
                before += parts[i].0;
            }
            let width = before + parts[j - 1].1;
            if width > max && i + 1 < j {
                break;
            }
            let slack = (max as f64 - width as f64) / max as f64;
            let cost = best[i].0 + if width > max { 100. } else { 10. + slack * slack } + split_name - 0.3 * score;
            if cost < best[j].0 {
                best[j] = (cost, i);
            }
        }
    }
    let (mut out, mut j) = (vec![], n);
    while best[j].1 > 0 {
        j = best[j].1;
        out.push(points[j]);
    }
    out.reverse();
    out
}

/// A cue as one string, with its styles and hidden markup addressed by byte.
struct Flat {
    text: String,
    spans: Vec<(usize, Style)>,
    raw: Vec<(usize, Run)>,
}

impl Flat {
    fn new(runs: &[Run]) -> Self {
        let mut f = Flat { text: String::new(), spans: vec![], raw: vec![] };
        for r in runs {
            if r.raw.is_some() {
                f.raw.push((f.text.len(), r.clone()));
            } else {
                f.spans.push((f.text.len(), r.style.clone()));
                f.text += &r.text;
            }
        }
        f
    }

    /// Rebuild runs for a byte range. `edits` replace ranges of the text, in order.
    fn runs(&self, from: usize, to: usize, edits: &[(usize, usize, &str)]) -> Vec<Run> {
        let mut cue = Cue::default();
        let style = |at: usize| &self.spans[self.spans.partition_point(|s| s.0 <= at).max(1) - 1].1;
        let mut marks: Vec<usize> = self.spans.iter().map(|s| s.0).chain(self.raw.iter().map(|r| r.0)).filter(|m| *m > from && *m < to).collect();
        marks.extend([from, to]);
        marks.sort_unstable();
        marks.dedup();
        let last = to == self.text.len();
        for w in marks.windows(2) {
            self.raw.iter().filter(|r| r.0 == w[0]).for_each(|r| cue.runs.push(r.1.clone()));
            let mut at = w[0];
            for (a, b, new) in edits.iter().filter(|e| e.0 < w[1] && (e.1 > w[0] || e.0 == e.1 && e.0 >= w[0])) {
                cue.push(&self.text[at..(*a).max(at)], style(w[0]));
                if *a >= w[0] {
                    cue.push(new, style(w[0]));
                }
                at = (*b).clamp(at, w[1]);
            }
            cue.push(&self.text[at..w[1]], style(w[0]));
        }
        if last {
            self.raw.iter().filter(|r| r.0 == to).for_each(|r| cue.runs.push(r.1.clone()));
        }
        cue.runs
    }
}

/// Two people talking in one cue: "- Ready?" over "- Ready."
fn dialogue(text: &str) -> bool {
    text.lines().skip(1).any(|l| l.trim_start().starts_with(['-', '–', '—', '‐']))
}

fn lines_fit(text: &str, rules: &Rules) -> bool {
    text.lines().count() <= rules.max_lines && text.lines().all(|l| l.width() <= rules.max_chars)
}

/// Join lines into flowing text, except between speakers.
fn flow(runs: &[Run]) -> Vec<Run> {
    let flat = Flat::new(runs);
    let mut edits = Vec::new();
    for (i, _) in flat.text.match_indices('\n').filter(|m| !flat.text[..m.0].ends_with('\n')) {
        let (before, rest) = flat.text.split_at(i);
        let after = rest.trim_start_matches('\n');
        if dialogue(&flat.text) && after.trim_start().starts_with(['-', '–', '—', '‐']) {
            continue;
        }
        let tight = before.is_empty() || before.ends_with(|c: char| c.is_whitespace() || wide(c)) || after.starts_with(char::is_whitespace);
        edits.push((i, i + rest.len() - after.len(), if tight { "" } else { " " }));
    }
    flat.runs(0, flat.text.len(), &edits)
}

fn wrap(runs: &[Run], max: usize, language: &str) -> Vec<Run> {
    let flat = Flat::new(runs);
    let (mut edits, mut at) = (Vec::new(), 0);
    for line in flat.text.split('\n') {
        for b in breaks(line, max, language) {
            let start = at + line[..b].trim_end().len();
            edits.push((start, at + b, "\n"));
        }
        at += line.len() + 1;
    }
    flat.runs(0, flat.text.len(), &edits)
}

/// One piece of text that is never broken, with when it is spoken.
struct Unit {
    from: usize,
    to: usize,
    start: i64,
    end: i64,
    /// A new speaker or a line that must stay apart.
    fresh: bool,
}

/// Group units into captions. `whole` means the text is one finished cue being divided.
fn group(text: &str, units: &[Unit], rules: &Rules, language: &str, whole: bool) -> Vec<(usize, usize)> {
    let room = (rules.max_chars * rules.max_lines) as f64;
    // Where each unit begins and ends, in columns from the start of the text.
    let (mut column, mut at) = (0, 0);
    let columns: Vec<(usize, usize)> = units.iter().map(|u| {
        column += text[at..u.from].width();
        let start = column;
        column += text[u.from..u.to].width();
        at = u.to;
        (start, start + text[u.from..u.to].trim_end().width())
    }).collect();
    let width = |a: usize, b: usize| columns[b].1 - columns[a].0;
    let mut out = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let (mut lines, mut j, mut full, mut line) = (1, i, false, i);
        while j < units.len() {
            if j > i {
                let long = !whole && (units[j].end - units[i].start) as f64 > rules.max_seconds * 1000.;
                let quiet = !whole && (units[j].start - units[j - 1].end) as f64 >= rules.pause * 1000.;
                if units[j].fresh || quiet {
                    break;
                }
                if width(line, j) > rules.max_chars {
                    lines += 1;
                    line = j;
                }
                if long || lines > rules.max_lines {
                    full = true;
                    break;
                }
                // A finished sentence is a good caption once it has some length.
                let ended = stop(&text[units[j - 1].from..units[j - 1].to], "", language) >= 1.;
                if !whole && ended && width(i, j - 1) as f64 > room * 0.4 {
                    break;
                }
            }
            j += 1;
        }
        if full && j > i + 1 {
            let rest = if whole { width(i, units.len() - 1) as f64 } else { 0. };
            let most = width(i, j - 1) as f64;
            let score = |k: usize| {
                let here = width(i, k - 1) as f64;
                let after = units.get(k).map_or("", |u| &text[u.from..u.to]);
                let pause = ((units[k].start - units[k - 1].end) as f64 / 500.).clamp(0., 1.);
                let fill = if whole && rest < room * 2. { -(here - rest / 2.).abs() / room * 2. } else { here / most };
                stop(&text[units[k - 1].from..units[k - 1].to], after, language) + pause + fill
            };
            let scores = (i + 1..=j).map(|k| (score(k), k));
            j = scores.max_by(|a, b| a.0.total_cmp(&b.0)).map_or(j, |s| s.1);
        }
        out.push((i, j));
        i = j;
    }
    out
}

fn split(cue: &Cue, rules: &Rules, language: &str) -> Vec<Cue> {
    let flat = Flat::new(&cue.runs);
    let text = &flat.text;
    let total = text.width().max(1) as i64;
    let (mut units, mut from, mut spent) = (Vec::new(), 0, 0);
    for to in openings(text) {
        let fresh = from > 0 && text[..from].ends_with('\n') && text[from..].trim_start().starts_with(['-', '–', '—', '‐']) && dialogue(text);
        let time = |w: i64| cue.start + (cue.end - cue.start) * w / total;
        let next = spent + text[from..to].width() as i64;
        units.push(Unit { from, to, start: time(spent), end: time(next), fresh: fresh && rules.max_lines == 1 });
        (from, spent) = (to, next);
    }
    let groups = group(text, &units, rules, language, true);
    groups
        .iter()
        .enumerate()
        .map(|(n, (a, b))| {
            let (from, to) = (units[*a].from, units[b - 1].to);
            let to = if to == text.len() { to } else { from + text[from..to].trim_end().len() };
            Cue {
                id: cue.id.clone().filter(|_| n == 0),
                start: units[*a].start,
                end: if n + 1 == groups.len() { cue.end } else { units[b - 1].end },
                runs: flat.runs(from, to, &[]),
                ..cue.clone()
            }
        })
        .collect()
}

/// Build captions from [{"text","start","end"}] in seconds, with an optional speaker.
pub fn from_words(list: &Value, rules: &Rules, language: Option<&str>, flags: &mut Vec<Flag>) -> Result<Vec<Cue>> {
    let list = list.as_array().filter(|l| !l.is_empty()).ok_or("words must be a list of timed words")?;
    let mut flag = |n: usize, start: i64, detail: &str| {
        flags.push(Flag { cue: 0, start: start as f64 / 1000., problem: "word", detail: format!("Word {}: {detail}", n + 1) });
    };
    let time = |v: &Value| v.as_f64().filter(|t| (0. ..360_000.).contains(t)).map(|t| (t * 1000.).round() as i64);
    // Some transcribers mark word starts with a space, and only then is a missing space meant.
    let spaced = list.iter().skip(1).any(|w| w["text"].as_str().is_some_and(|t| t.starts_with(' ')));
    let (mut text, mut units, mut speakers) = (String::new(), Vec::<Unit>::new(), Vec::new());
    // The first known time after each word.
    let mut later = vec![None; list.len()];
    for n in (1..list.len()).rev() {
        later[n - 1] = time(&list[n]["start"]).or(later[n]);
    }
    let mut clock = 0;
    for (n, w) in list.iter().enumerate() {
        let Some(word) = w["text"].as_str() else {
            flag(n, clock, "it has no text and was left out");
            continue;
        };
        let clean = word.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            continue;
        }
        let (mut start, mut end) = (time(&w["start"]), time(&w["end"]));
        if start.is_none() || end.is_none() {
            start = start.or(Some(clock));
            end = end.or(later[n].map(|t| t.min(start.unwrap_or(0) + 500))).or(start.map(|s| s + 300));
            flag(n, clock, "its time was missing, so it was placed between its neighbours");
        }
        let (mut start, mut end) = (start.unwrap_or(clock), end.unwrap_or(clock));
        if start < clock {
            if clock - start > 20 {
                flag(n, start, "it starts before the word ahead of it ends, so it was moved");
            }
            start = clock;
        }
        end = end.max(start);
        clock = end;
        let speaker = match &w["speaker"] {
            Value::Null => None,
            v => Some(v.as_str().ok_or_else(|| format!("Word {}: speaker must be text", n + 1))?).filter(|s| !s.is_empty()),
        };
        let fresh = !units.is_empty() && speakers.last() != Some(&speaker);
        let joined = word.starts_with(' ') || !(spaced || text.ends_with(wide) && clean.starts_with(wide));
        if !text.is_empty() && joined {
            text.push(' ');
        }
        let from = text.len();
        text += &clean;
        // A piece without its own space belongs to the word before it.
        match units.last_mut().filter(|_| spaced && !joined && !fresh && !clean.starts_with(wide)) {
            Some(u) => (u.to, u.end) = (text.len(), end),
            None => {
                units.push(Unit { from, to: text.len(), start, end, fresh });
                speakers.push(speaker);
            }
        }
    }
    if units.is_empty() {
        return Err("There are no words to caption".into());
    }
    let groups = group(&text, &units, rules, language.unwrap_or(""), false);
    Ok(groups
        .into_iter()
        .map(|(a, b)| {
            let mut cue = Cue { start: units[a].start, end: units[b - 1].end, ..Default::default() };
            let style = Style { speaker: speakers[a].map(str::to_string), ..Default::default() };
            cue.push(&text[units[a].from..units[b - 1].to], &style);
            cue.end = cue.end.max(cue.start + 1);
            cue
        })
        .collect())
}

fn script(c: char) -> Option<&'static str> {
    Some(match c as u32 {
        0x41..=0x5a | 0x61..=0x7a | 0xc0..=0x24f | 0x1e00..=0x1eff => "Latin",
        0x370..=0x3ff => "Greek",
        0x400..=0x52f => "Cyrillic",
        0x590..=0x5ff => "Hebrew",
        0x600..=0x77f | 0x8a0..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff => "Arabic",
        0x900..=0x97f => "Devanagari",
        0xe00..=0xe7f => "Thai",
        0x1100..=0x11ff | 0xac00..=0xd7a3 => "Hangul",
        0x3040..=0x30ff => "Kana",
        0x3400..=0x9fff | 0x20000..=0x323af => "Han",
        _ => return None,
    })
}

pub(crate) fn expected(language: &str) -> Option<&'static [&'static str]> {
    Some(match language.split('-').next()?.to_ascii_lowercase().as_str() {
        "he" | "iw" | "yi" => &["Hebrew"],
        "ar" | "fa" | "ur" | "ps" => &["Arabic"],
        "ja" => &["Kana", "Han"],
        "zh" => &["Han"],
        "ko" => &["Hangul", "Han"],
        "ru" | "uk" | "bg" | "be" | "mk" => &["Cyrillic"],
        "el" => &["Greek"],
        "th" => &["Thai"],
        "hi" | "mr" | "ne" => &["Devanagari"],
        "en" | "es" | "fr" | "de" | "it" | "pt" | "nl" | "sv" | "no" | "nb" | "da" | "fi" | "pl" | "cs" | "sk" | "hu" | "ro" | "tr" | "vi" | "id" | "hr" => &["Latin"],
        _ => return None,
    })
}

/// Which writing systems the track uses, and whether they suit its stated language.
pub fn languages(track: &Track, flags: &mut Vec<Flag>) -> Value {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let mut off = Vec::new();
    let expect = track.language.as_deref().and_then(expected);
    for (n, cue) in track.cues.iter().enumerate() {
        let mut own: BTreeMap<&str, usize> = BTreeMap::new();
        cue.text().chars().filter_map(script).for_each(|s| *own.entry(s).or_default() += 1);
        let total: usize = own.values().sum();
        if let Some(e) = expect.filter(|_| total > 3) {
            if !e.iter().any(|s| own.contains_key(s)) {
                off.push(n);
            }
        }
        own.into_iter().for_each(|(s, n)| *count.entry(s).or_default() += n);
    }
    let start = |n: usize| track.cues[n].start as f64 / 1000.;
    if let Some(l) = track.language.as_deref() {
        if !crate::model::valid_language(l) {
            flags.push(Flag { cue: 0, start: 0., problem: "language", detail: format!("\"{l}\" is not a language tag such as en or pt-BR") });
        } else if off.len() * 2 > track.cues.len() {
            flags.push(Flag { cue: off[0] + 1, start: start(off[0]), problem: "language", detail: format!("The track says {l}, but {} of {} captions are written in another script", off.len(), track.cues.len()) });
        }
    } else {
        flags.push(Flag { cue: 0, start: 0., problem: "language", detail: "The track does not say its language".into() });
    }
    json!({ "declared": track.language, "scripts": count })
}

#[derive(Debug, Default, Serialize)]
pub struct Changes {
    pub captions_in: usize,
    pub captions_out: usize,
    /// Repeats taken out of rolling captions.
    pub unrolled: usize,
    pub rewrapped: usize,
    pub split: usize,
    pub lengthened: usize,
    pub gaps_opened: usize,
    pub trimmed_to_video: usize,
    /// The furthest any time moved only to reach a frame.
    pub snap_max_ms: f64,
}

/// YouTube's automatic captions roll: each line is held alone for an instant, then shown
/// again above the next one. Show every line once instead. A dropped caption becomes None.
fn unroll(cues: Vec<Cue>) -> (Vec<Option<Cue>>, usize) {
    const INSTANT: i64 = 50;
    // Any real gap means the author wanted the line to go away and come back.
    let near = |a: i64, b: i64| (a - b).abs() <= 1;
    let (mut out, mut repeats) = (Vec::<Option<Cue>>::with_capacity(cues.len()), 0);
    let mut last: Option<(usize, String)> = None; // the caption on screen, and all it showed
    let mut echo: Option<(String, i64)> = None; // the line held for an instant, and until when
    for mut cue in cues {
        let whole = cue.text();
        let text = whole.trim();
        if let Some((at, shown)) = &last {
            let before = out[*at].as_mut().unwrap();
            let ends = shown.strip_suffix(text).is_some_and(|s| s.is_empty() || s.ends_with('\n'));
            if cue.end - cue.start <= INSTANT && near(cue.start, before.end) && ends && !text.is_empty() {
                before.end = cue.end;
                echo = Some((text.into(), cue.end));
                out.push(None);
                repeats += 1;
                continue;
            }
            if let Some((line, until)) = echo.take().filter(|e| near(cue.start, e.1)) {
                let rest = text.strip_prefix(line.as_str()).filter(|r| r.is_empty() || r.starts_with('\n'));
                if rest.is_some_and(str::is_empty) {
                    before.end = cue.end.max(until);
                    out.push(None);
                    repeats += 1;
                    continue;
                }
                if let Some(rest) = rest {
                    let mut cut = whole.trim_end().len() - rest.trim_start().len();
                    for run in cue.runs.iter_mut().filter(|r| r.raw.is_none()) {
                        let skip = cut.min(run.text.len());
                        run.text.drain(..skip);
                        cut -= skip;
                    }
                    cue.runs.retain(|r| !r.text.is_empty());
                    repeats += 1;
                }
            }
        }
        last = Some((out.len(), text.to_string()));
        out.push(Some(cue));
    }
    (out, repeats)
}

/// Fit the track in place. `total` is the first frame past the end of the video.
pub fn fit(track: &mut Track, rules: &Rules, grid: &Grid, total: Option<i64>, flags: &mut Vec<Flag>) -> Changes {
    let language = track.language.clone().unwrap_or_default();
    let mut changes = Changes { captions_in: track.cues.len(), ..Default::default() };
    let mut cues = Vec::with_capacity(track.cues.len());
    let mut estimated = Vec::new();
    let mut moved = Vec::with_capacity(track.cues.len());
    let (list, repeats) = unroll(std::mem::take(&mut track.cues));
    changes.unrolled = repeats;
    if repeats > 0 {
        flags.push(Flag { cue: 0, start: 0., problem: "rolling", detail: format!("These are rolling captions that repeat each line. {repeats} repeats were taken out, so each line shows once.") });
    }
    for cue in list {
        moved.push(cues.len());
        let Some(cue) = cue else { continue };
        let text = cue.text();
        if lines_fit(&text, rules) && !rules.rewrap {
            cues.push(cue);
            continue;
        }
        let mut whole = Cue { runs: flow(&cue.runs), ..cue };
        let runs = wrap(&whole.runs, rules.max_chars, &language);
        let lines = runs.iter().filter(|r| r.raw.is_none()).map(|r| r.text.matches('\n').count()).sum::<usize>() + 1;
        if lines > rules.max_lines && rules.split {
            let mut parts = split(&whole, rules, &language);
            if parts.len() > 1 {
                changes.split += 1;
                estimated.extend(cues.len()..cues.len() + parts.len() - 1);
            }
            parts.iter_mut().for_each(|p| p.runs = wrap(&p.runs, rules.max_chars, &language));
            changes.rewrapped += (parts.len() == 1) as usize;
            cues.extend(parts);
        } else {
            whole.runs = runs;
            changes.rewrapped += (whole.text() != text) as usize;
            cues.push(whole);
        }
    }
    // The parts of a divided caption may start after a caption that overlapped it.
    let mut order: Vec<usize> = (0..cues.len()).collect();
    order.sort_by_key(|n| cues[*n].start);
    let mut place = vec![0; cues.len()];
    order.iter().enumerate().for_each(|(new, old)| place[*old] = new);
    cues.sort_by_key(|c| c.start);
    estimated.iter_mut().for_each(|n| *n = place[*n]);
    for b in &mut track.blocks {
        b.after = moved.get(b.after).and_then(|old| place.get(*old)).copied().unwrap_or(cues.len());
    }
    changes.captions_out = cues.len();

    // From here on, time is counted in whole frames.
    let mut spans: Vec<(i64, i64)> = Vec::with_capacity(cues.len());
    let mut flag = |cue: usize, frame: i64, problem, detail| {
        flags.push(Flag { cue: cue + 1, start: grid.ms(frame) as f64 / 1000., problem, detail });
    };
    let mut snap = 0;
    for (n, c) in cues.iter().enumerate() {
        let (start, mut end) = (grid.nearest(c.start), grid.nearest(c.end));
        snap = snap.max((grid.ms(start) - c.start).abs());
        if end <= start {
            end = start + 1;
            flag(n, start, "short", "It was shorter than one frame, so it now lasts one frame".into());
        } else {
            snap = snap.max((grid.ms(end) - c.end).abs());
        }
        spans.push((start, end));
    }
    changes.snap_max_ms = snap as f64;
    for n in estimated {
        flag(n, spans[n].1, "estimated", "This caption was divided by length, so check where the next one begins".into());
    }
    let seconds = |a: i64, b: i64| (grid.ms(b) - grid.ms(a)) as f64 / 1000.;
    let frames = |s: f64| (s * grid.fps() - 1e-6).ceil() as i64;
    for n in 0..spans.len() {
        let (start, mut end) = spans[n];
        let next = spans.get(n + 1).map(|s| s.0);
        if let Some(total) = total {
            if start < total && end > total {
                flag(n, start, "past_end", format!("It ran {:.3} seconds past the end of the video and was trimmed", seconds(total, end)));
                end = total;
                changes.trimmed_to_video += 1;
            }
        }
        if rules.retime {
            let width: usize = cues[n].text().lines().map(|l| l.width()).sum();
            let need = frames(rules.min_seconds.max(width as f64 / rules.max_cps).min(rules.max_seconds));
            let mut limit = total.filter(|t| *t > start).unwrap_or(i64::MAX);
            if let Some(next) = next.filter(|x| *x > start) {
                limit = limit.min(next - rules.min_gap);
            }
            let longer = (start + need).min(limit);
            if longer > end && next.is_none_or(|x| x >= end) {
                end = longer;
                changes.lengthened += 1;
            } else if let Some(next) = next.filter(|x| *x >= end && x - end < rules.min_gap) {
                let wanted = next - rules.min_gap;
                if wanted - start >= frames(rules.min_seconds / 2.).max(1) {
                    end = wanted;
                    changes.gaps_opened += 1;
                } else {
                    flag(n, start, "gap", format!("It is too short to leave {} frames before the next caption", rules.min_gap));
                }
            }
        }
        spans[n] = (start, end);
    }
    for (c, (a, b)) in cues.iter_mut().zip(spans) {
        (c.start, c.end) = (grid.ms(a), grid.ms(b));
    }
    track.cues = cues;
    inspect(track, rules, grid, total, flags);
    changes
}

/// Flag what a viewer would notice. Nothing is changed.
pub fn inspect(track: &Track, rules: &Rules, grid: &Grid, total: Option<i64>, flags: &mut Vec<Flag>) {
    let mut open = (0, 0); // the latest end so far, and whose it is
    let end_of_video = total.map(|t| grid.ms(t));
    let frame = 1. / grid.fps();
    let mut off = (0, 0);
    for (n, c) in track.cues.iter().enumerate() {
        let mut flag = |problem, detail| flags.push(Flag { cue: n + 1, start: c.start as f64 / 1000., problem, detail });
        let seconds = |a: i64, b: i64| (b - a) as f64 / 1000.;
        if let Some(end) = end_of_video {
            if c.start >= end {
                flag("past_end", "It starts after the video ends".into());
            } else if c.end > end {
                flag("past_end", format!("It runs {:.3} seconds past the end of the video", seconds(end, c.end)));
            }
        }
        if c.start < open.0 {
            flag("overlap", format!("It starts {:.3} seconds before caption {} ends", seconds(c.start, open.0), open.1));
        }
        let text = c.text();
        let (mut width, mut widest, mut lines) = (0, 0, 0);
        for l in text.lines() {
            let w = l.width();
            (width, widest, lines) = (width + w, widest.max(w), lines + 1);
        }
        let lasts = seconds(c.start, c.end);
        // Half a frame of rounding is not a reading problem.
        if width as f64 / (lasts + frame) > rules.max_cps {
            flag("fast", format!("It needs {:.1} characters a second to read; the limit is {}", width as f64 / lasts.max(0.001), rules.max_cps));
        }
        if lasts > rules.max_seconds + frame {
            flag("long", format!("It stays up for {lasts:.1} seconds; the limit is {}", rules.max_seconds));
        }
        if widest > rules.max_chars {
            flag("wide", format!("A line is {widest} characters wide; the limit is {}", rules.max_chars));
        }
        if lines > rules.max_lines {
            flag("tall", format!("It has {lines} lines; the limit is {}", rules.max_lines));
        }
        if [c.start, c.end].iter().any(|t| (grid.ms(grid.nearest(*t)) - t).abs() > 1) {
            off = (off.0 + 1, if off.1 == 0 { n + 1 } else { off.1 });
        }
        if c.end > open.0 {
            open = (c.end, n + 1);
        }
    }
    if off.0 > 0 {
        let detail = format!("{} captions start or end between frames. Fitting them snaps each to the nearest frame.", off.0);
        flags.push(Flag { cue: off.1, start: track.cues[off.1 - 1].start as f64 / 1000., problem: "off_frame", detail });
    }
}
