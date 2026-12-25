//! Find words and phrases in transcripts. Build one `Index` and keep it: each search then
//! touches only the distinct words and the places the query's own words occur.
use crate::{clock::Frame, numbers, Transcript};
use media_core::{local_path, number, round, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{borrow::Cow, collections::HashMap, path::Path, time::Instant};
use unicode_normalization::UnicodeNormalization;

/// Room between two transcripts so that no phrase spans both.
const GAP: u32 = 8;
const LONGEST_QUERY: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Exact,
    /// The same word in another form: "cut" and "cutting", "live stream" and "livestream".
    Form,
    /// A likely typo, or a phrase with one word added or missing.
    Near,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    /// Which transcript, in the order given to `Index::new`.
    pub transcript: usize,
    pub kind: Kind,
    /// 1 is exactly what was asked for.
    pub score: f64,
    /// The range [first, after last] in the transcript's word list.
    pub words: [usize; 2],
    /// The words to highlight. Leaves out a word that was merely in between.
    pub highlight: Vec<usize>,
    pub before: String,
    pub text: String,
    pub after: String,
    pub start: f64,
    pub end: f64,
    pub frame: Option<Frame>,
    /// The first or last word may have been spoken at another moment nearby.
    pub time_uncertain: bool,
}

#[derive(Debug, Serialize)]
pub struct Found {
    /// All matches, not only the ones listed.
    pub total: usize,
    pub exact: usize,
    pub hits: Vec<Hit>,
}

pub struct Index {
    transcripts: Vec<Transcript>,
    /// Where each transcript's positions begin.
    starts: Vec<u32>,
    /// The word that holds the token at each position.
    word_at: Vec<u32>,
    ids: HashMap<String, u32>,
    terms: Vec<Term>,
    stems: HashMap<String, Vec<u32>>,
}

struct Term {
    text: Vec<char>,
    places: Vec<u32>,
}

/// One way that `span` query words starting at `query` match `width` tokens at `place`.
#[derive(Clone, Copy)]
struct Match {
    place: u32,
    width: u32,
    span: usize,
    kind: Kind,
    /// Hundredths, so that equal scores are exactly equal.
    score: i32,
}

/// Lowercase letters and digits. Apostrophes vanish, other marks split, and scripts
/// written without spaces become one token per character. 10,000 is one number.
fn tokens(text: &str, mut each: impl FnMut(&str)) {
    // An accented letter can be stored as one character or as two that look the same.
    let text = if text.is_ascii() { Cow::Borrowed(text) } else { Cow::Owned(text.nfc().collect::<String>()) };
    let mut token = String::new();
    for (i, c) in text.char_indices() {
        if c == ',' && token.ends_with(|c: char| c.is_ascii_digit())
            && text[i + 1..].bytes().take_while(u8::is_ascii_digit).count() == 3
        {
            continue;
        }
        let alone = matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3ffff);
        if c.is_alphanumeric() && !alone {
            token.extend(c.to_lowercase());
        } else if !matches!(c, '\'' | '\u{2019}' | '\u{2018}') && !is_mark(c) {
            if !token.is_empty() {
                each(&token);
                token.clear();
            }
            if alone {
                each(c.encode_utf8(&mut [0; 4]));
            }
        } else if is_mark(c) {
            token.push(c);
        }
    }
    if !token.is_empty() {
        each(&token);
    }
}

/// Accents stored as separate characters belong to the letter before them.
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f)
}

/// The common part of an English word's regular forms.
fn stem(word: &str) -> String {
    if word.len() < 4 || !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return word.into();
    }
    let vowel = |b: u8| b"aeiouy".contains(&b);
    let groups = |w: &str| {
        let b = w.as_bytes();
        (0..b.len()).filter(|&i| vowel(b[i]) && (i == 0 || !vowel(b[i - 1]))).count()
    };
    let mut w = word.to_string();
    if w.ends_with("ies") && w.len() > 4 {
        w.truncate(w.len() - 3);
        w.push('y');
    } else if ["sses", "ches", "shes", "xes", "zes"].iter().any(|e| w.ends_with(e)) {
        w.truncate(w.len() - 2);
    } else if w.ends_with('s') && !["ss", "us", "is"].iter().any(|e| w.ends_with(e)) {
        w.pop();
    }
    if w.ends_with("ied") && w.len() > 4 {
        w.truncate(w.len() - 3);
        w.push('y');
    }
    for ending in ["ing", "ed"] {
        let Some(root) = w.strip_suffix(ending).filter(|r| r.len() > 1 && groups(r) > 0) else { continue };
        let b = root.as_bytes();
        let n = b.len();
        let short = groups(root) == 1 && !vowel(b[n - 1]) && !b"wx".contains(&b[n - 1]) && vowel(b[n - 2])
            && (n == 2 || !vowel(b[n - 3]));
        let mut root = root.to_string();
        if n > 2 && b[n - 1] == b[n - 2] && !b"lsz".contains(&b[n - 1]) {
            root.pop();
        } else if short || root.ends_with('u') {
            root.push('e');
        }
        w = root;
        break;
    }
    if w.ends_with("ly") && w.len() > 5 {
        w.truncate(w.len() - 2);
    }
    if w.strip_suffix('e').is_some_and(|r| groups(r) > 1) {
        w.pop();
    }
    w
}

/// Typing slips between two words: a letter changed, added, lost, or two swapped.
/// None when there are more than `limit`.
fn slips(a: &[char], b: &[char], limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    let (mut older, mut old) = ([0usize; 34], [0usize; 34]);
    if b.len() + 1 > old.len() {
        return None;
    }
    (0..=b.len()).for_each(|j| old[j] = j);
    for i in 1..=a.len() {
        let mut new = [0usize; 34];
        new[0] = i;
        let mut least = i;
        for j in 1..=b.len() {
            let mut v = (old[j - 1] + usize::from(a[i - 1] != b[j - 1])).min(old[j] + 1).min(new[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(older[j - 2] + 1);
            }
            new[j] = v;
            least = least.min(v);
        }
        if least > limit {
            return None;
        }
        (older, old) = (old, new);
    }
    Some(old[b.len()]).filter(|n| *n <= limit)
}

impl Index {
    pub fn new(transcripts: Vec<Transcript>) -> Self {
        let mut index = Index {
            transcripts, starts: Vec::new(), word_at: Vec::new(),
            ids: HashMap::new(), terms: Vec::new(), stems: HashMap::new(),
        };
        for transcript in &index.transcripts {
            index.starts.push(index.word_at.len() as u32);
            for (i, word) in transcript.words.iter().enumerate() {
                tokens(&word.text, |token| {
                    let id = index.ids.get(token).copied().unwrap_or_else(|| {
                        let id = index.terms.len() as u32;
                        index.ids.insert(token.into(), id);
                        index.terms.push(Term { text: token.chars().collect(), places: Vec::new() });
                        index.stems.entry(stem(token)).or_default().push(id);
                        id
                    });
                    index.terms[id as usize].places.push(index.word_at.len() as u32);
                    index.word_at.push(i as u32);
                });
            }
            index.word_at.extend([u32::MAX; GAP as usize]);
        }
        index
    }

    pub fn transcripts(&self) -> &[Transcript] {
        &self.transcripts
    }

    /// Words are matched in order. Quotes around the query, or `exact`, turn off near matches.
    pub fn search(&self, query: &str, exact: bool, limit: usize) -> Result<Found> {
        let query = query.trim();
        let quoted = query.chars().count() > 2
            && query.starts_with(['"', '\u{201c}']) && query.ends_with(['"', '\u{201d}']);
        let exact = exact || quoted;
        let mut wanted: Vec<String> = Vec::new();
        tokens(query, |t| wanted.push(t.into()));
        if wanted.is_empty() {
            return Err("Type a word or phrase to find".into());
        }
        if wanted.len() > LONGEST_QUERY {
            return Err(format!("Search for up to {LONGEST_QUERY} words at a time"));
        }
        let steps: Vec<Vec<Match>> = (0..wanted.len()).map(|i| self.matches(&wanted, i, exact)).collect();
        let mut chains = Chains::new(&steps, exact);
        // Of matches that overlap, keep the best.
        let mut best: Vec<Chain> = Vec::new();
        for chain in chains.starts() {
            match best.last_mut() {
                Some(last) if chain.from < last.to => {
                    if chain.score > last.score {
                        *last = chain;
                    }
                }
                _ => best.push(chain),
            }
        }
        let count = best.iter().filter(|c| c.kind == Kind::Exact).count();
        let total = best.len();
        best.sort_by(|a, b| b.score.cmp(&a.score).then(a.kind.cmp(&b.kind)).then(a.from.cmp(&b.from)));
        best.truncate(limit);
        let hits = best.iter().map(|c| self.hit(c, &chains.places(c), wanted.len())).collect();
        Ok(Found { total, exact: count, hits })
    }

    /// Every place where the query matches from word `at`, in order of place.
    fn matches(&self, wanted: &[String], at: usize, exact: bool) -> Vec<Match> {
        let word = &wanted[at];
        let mut list: Vec<Match> = Vec::new();
        let places = |id: u32, kind, score| {
            self.terms[id as usize].places.iter().map(move |&place| Match { place, width: 1, span: 1, kind, score })
        };
        let same = self.ids.get(word).copied();
        if let Some(id) = same {
            list.extend(places(id, Kind::Exact, 100));
        }
        self.numbers(wanted, at, &mut list);
        if exact {
            list.sort_by_key(|m| m.place);
            return list;
        }
        let forms = self.stems.get(&stem(word)).map_or(&[][..], |v| v);
        for &id in forms.iter().filter(|id| Some(**id) != same) {
            list.extend(places(id, Kind::Form, 90));
        }
        let letters: Vec<char> = word.chars().collect();
        let limit = match letters.len() {
            _ if letters.iter().any(|c| c.is_numeric()) => 0,
            0..=3 => 0,
            4..=7 => 1,
            _ => 2,
        };
        if limit > 0 {
            for (id, term) in self.terms.iter().enumerate() {
                // Short words have many neighbours, so their first letter must agree.
                if letters.len() < 6 && term.text[0] != letters[0] || term.text.len() < 4 {
                    continue;
                }
                let id = id as u32;
                if let Some(n) = slips(&letters, &term.text, limit).filter(|_| Some(id) != same && !forms.contains(&id)) {
                    list.extend(places(id, Kind::Near, 95 - 15 * n as i32));
                }
            }
        }
        // One word here, two there: "livestream" and "live stream".
        for (cut, _) in word.char_indices().skip(2) {
            let (Some(a), Some(b)) = (self.ids.get(&word[..cut]), self.ids.get(&word[cut..])) else { continue };
            if word[cut..].chars().count() < 2 {
                continue;
            }
            let (a, b) = (&self.terms[*a as usize].places, &self.terms[*b as usize].places);
            list.extend(a.iter().filter(|p| b.binary_search(&(**p + 1)).is_ok())
                .map(|&place| Match { place, width: 2, span: 1, kind: Kind::Form, score: 90 }));
        }
        if let Some(id) = wanted.get(at + 1).and_then(|next| self.ids.get(&format!("{word}{next}"))) {
            list.extend(self.terms[*id as usize].places.iter()
                .map(|&place| Match { place, width: 1, span: 2, kind: Kind::Form, score: 90 }));
        }
        list.sort_by_key(|m| m.place);
        list
    }

    /// The same number in digits and in words is the same speech, written two ways.
    fn numbers(&self, wanted: &[String], at: usize, list: &mut Vec<Match>) {
        for span in 1..=(wanted.len() - at).min(numbers::LONGEST) {
            let words: Vec<&str> = wanted[at..at + span].iter().map(String::as_str).collect();
            if let Some(id) = numbers::digits(&words).and_then(|d| self.ids.get(&d)) {
                list.extend(self.terms[*id as usize].places.iter()
                    .map(|&place| Match { place, width: 1, span, kind: Kind::Exact, score: 100 }));
            }
        }
        let is_at = |word: &str, place: u32| {
            self.ids.get(word).is_some_and(|id| self.terms[*id as usize].places.binary_search(&place).is_ok())
        };
        for way in numbers::spoken(&wanted[at]) {
            let Some(first) = self.ids.get(way[0]) else { continue };
            let width = way.len() as u32;
            // "twenty five" holds neither 20 nor 5.
            let joins = |words: Vec<&str>| numbers::digits(&words).is_some();
            let before: Vec<_> = numbers::names().filter(|n| joins([&[*n], &way[..]].concat())).collect();
            let after: Vec<_> = numbers::names().filter(|n| joins([&way[..], &[*n]].concat())).collect();
            list.extend(self.terms[*first as usize].places.iter().copied()
                .filter(|p| (1..width).all(|i| is_at(way[i as usize], p + i)))
                .filter(|p| *p == 0 || !before.iter().any(|n| is_at(n, p - 1)))
                .filter(|p| !after.iter().any(|n| is_at(n, p + width)))
                .map(|place| Match { place, width, span: 1, kind: Kind::Exact, score: 100 }));
        }
    }

    fn hit(&self, chain: &Chain, places: &[(u32, u32)], asked: usize) -> Hit {
        let which = self.starts.partition_point(|s| *s <= chain.from) - 1;
        let transcript = &self.transcripts[which];
        let words = &transcript.words;
        let mut highlight: Vec<usize> = places.iter()
            .flat_map(|&(place, width)| place..place + width)
            .map(|p| self.word_at[p as usize] as usize).collect();
        highlight.dedup();
        let (first, after) = (highlight[0], highlight[highlight.len() - 1] + 1);
        let text = |range: std::ops::Range<usize>| {
            words[range].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
        };
        Hit {
            transcript: which,
            kind: chain.kind,
            score: round(chain.score as f64 / (100 * asked) as f64),
            words: [first, after],
            before: text(first.saturating_sub(6)..first),
            text: text(first..after),
            after: text(after..(after + 6).min(words.len())),
            start: words[first].start,
            end: words[after - 1].end,
            time_uncertain: [first, after - 1].iter().any(|w| transcript.uncertain_times.binary_search(w).is_ok()),
            frame: transcript.video.as_ref().map(|c| c.at(words[first].start)),
            highlight,
        }
    }
}

/// The best way to match the whole query from one starting place.
#[derive(Clone, Copy)]
struct Chain {
    from: u32,
    to: u32,
    kind: Kind,
    /// Hundredths, summed over the query's words.
    score: i32,
    state: State,
}

/// One match of a step, and which liberties the phrase has taken by then.
#[derive(Clone, Copy)]
struct State {
    step: usize,
    index: usize,
    /// One extra spoken word was passed over.
    extra: bool,
    /// One word of the query was not said.
    missed: bool,
}

/// How a phrase goes on from a state.
#[derive(Clone, Copy)]
struct Tail {
    score: i32,
    to: u32,
    kind: Kind,
    next: Option<State>,
}

/// Follows phrases word by word. A loose search may pass one extra spoken word and, in phrases
/// of four or more, miss one. Only the best way on from each state is kept, so words that
/// repeat, as in a chant, do not multiply the work.
struct Chains<'a> {
    steps: &'a [Vec<Match>],
    exact: bool,
    /// For each step, the number of each state's entry in `tails`, plus one. Zero is not known yet.
    known: Vec<Vec<u32>>,
    tails: Vec<Option<Tail>>,
}

impl<'a> Chains<'a> {
    fn new(steps: &'a [Vec<Match>], exact: bool) -> Self {
        Self { steps, exact, known: steps.iter().map(|s| vec![0; s.len() * 4]).collect(), tails: Vec::new() }
    }

    fn may_miss(&self) -> bool {
        !self.exact && self.steps.len() > 3
    }

    /// The best chain from every place where one can begin, in order of place.
    fn starts(&mut self) -> Vec<Chain> {
        let mut list: Vec<Chain> = Vec::new();
        for step in 0..=usize::from(self.may_miss()) {
            for index in 0..self.steps[step].len() {
                let state = State { step, index, extra: false, missed: step > 0 };
                if let Some(t) = self.best(state) {
                    let from = self.steps[step][index].place;
                    list.push(Chain { from, to: t.to, kind: t.kind, score: t.score, state });
                }
            }
        }
        list.sort_by(|a, b| a.from.cmp(&b.from).then(b.score.cmp(&a.score)));
        list
    }

    fn best(&mut self, state: State) -> Option<Tail> {
        let slot = state.index * 4 + usize::from(state.extra) * 2 + usize::from(state.missed);
        if let Some(entry) = self.known[state.step][slot].checked_sub(1) {
            return self.tails[entry as usize];
        }
        let steps = self.steps;
        let m = steps[state.step][state.index];
        let next = state.step + m.span;
        let end = m.place + m.width;
        let reach = end + u32::from(!self.exact && !state.extra);
        let own = m.score * m.span as i32;
        let mut best: Option<Tail> = None;
        let mut offer = |tail: Tail| {
            if best.is_none_or(|b| tail.score > b.score) {
                best = Some(tail);
            }
        };
        if next >= steps.len() {
            let kind = if state.extra || state.missed { Kind::Near } else { m.kind };
            offer(Tail { score: own, to: end, kind, next: None });
        } else {
            for skip in 0..=usize::from(self.may_miss() && !state.missed) {
                let Some(step) = steps.get(next + skip) else {
                    offer(Tail { score: own, to: end, kind: Kind::Near, next: None });
                    break;
                };
                let from = step.partition_point(|m| m.place < end);
                for (index, n) in step.iter().enumerate().skip(from).take_while(|(_, n)| n.place <= reach) {
                    let gap = n.place > end;
                    let then = State { step: next + skip, index, extra: state.extra || gap, missed: state.missed || skip > 0 };
                    if let Some(tail) = self.best(then) {
                        // An extra word costs a tenth of the whole phrase.
                        let cost = if gap { 10 * steps.len() as i32 } else { 0 };
                        offer(Tail { score: own + tail.score - cost, to: tail.to, kind: tail.kind.max(m.kind), next: Some(then) });
                    }
                }
            }
        }
        self.tails.push(best);
        self.known[state.step][slot] = self.tails.len() as u32;
        best
    }

    /// The place and width of each match along a chain.
    fn places(&mut self, chain: &Chain) -> Vec<(u32, u32)> {
        let mut places = Vec::new();
        let mut state = Some(chain.state);
        while let Some(s) = state {
            let m = self.steps[s.step][s.index];
            places.push((m.place, m.width));
            state = self.best(s).and_then(|t| t.next);
        }
        places
    }
}

pub fn job(_: &Path, config: &Value) -> Result<Value> {
    let query = config["query"].as_str().ok_or("Type a word or phrase to find")?;
    let exact = match &config["exact"] {
        Value::Null => false,
        v => v.as_bool().ok_or("exact must be true or false")?,
    };
    let limit = number(config, "limit", 50., 1., 1000.)? as usize;
    let files = config["transcripts"].as_array().filter(|f| !f.is_empty()).ok_or("Select at least one transcript")?;
    let clock = Instant::now();
    let transcripts = files.iter()
        .map(|f| Transcript::load(&local_path(f)?))
        .collect::<Result<Vec<_>>>()?;
    let index = Index::new(transcripts);
    let loaded = clock.elapsed();
    let found = index.search(query, exact, limit)?;
    let searched = clock.elapsed() - loaded;
    Ok(json!({
        "query": query, "total": found.total, "exact": found.exact, "hits": found.hits,
        "load_ms": round(loaded.as_secs_f64() * 1000.), "search_ms": round(searched.as_secs_f64() * 1000.),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_forms_share_a_stem_and_other_words_do_not() {
        for group in [
            "cut cuts cutting", "make makes making", "story stories", "glue glued gluing", "watch watches watching watched",
            "sand sands sanded sanding", "care cares caring cared", "measure measured measuring measures", "slow slowly",
            "open opened opening", "hope hoping hoped", "run running", "try tries tried trying", "use using used uses",
            "finish finishes finished", "press pressed presses", "subscribe subscribed subscribing",
        ] {
            let stems: Vec<_> = group.split(' ').map(stem).collect();
            assert!(stems.iter().all(|s| *s == stems[0]), "{group}: {stems:?}");
        }
        for (a, b) in [("car", "care"), ("hop", "hope"), ("sing", "sin"), ("bus", "bu"), ("glass", "glas"), ("this", "thi"), ("caring", "car"), ("red", "r")] {
            assert_ne!(stem(a), stem(b), "{a} {b}");
        }
    }

    /// Score, places and kind.
    type Plain = (i32, Vec<(u32, u32)>, Kind);

    /// Every chain, found the slow and plain way.
    fn every_chain(steps: &[Vec<Match>], next: usize, path: &mut Vec<Match>, missed: bool, exact: bool, out: &mut Vec<Plain>) {
        let extra = path.windows(2).any(|w| w[1].place > w[0].place + w[0].width);
        let last = path[path.len() - 1];
        let end = last.place + last.width;
        let finish = |path: &[Match], missed: bool, out: &mut Vec<Plain>| {
            let score = path.iter().map(|m| m.score * m.span as i32).sum::<i32>() - if extra { 10 * steps.len() as i32 } else { 0 };
            let kind = if extra || missed { Kind::Near } else { path.iter().map(|m| m.kind).max().unwrap() };
            out.push((score, path.iter().map(|m| (m.place, m.width)).collect(), kind));
        };
        if next >= steps.len() {
            return finish(path, missed, out);
        }
        for skip in 0..=usize::from(!exact && !missed && steps.len() > 3) {
            let Some(step) = steps.get(next + skip) else { return finish(path, true, out) };
            for m in step.iter().filter(|m| m.place >= end && m.place <= end + u32::from(!exact && !extra)) {
                path.push(*m);
                every_chain(steps, next + skip + m.span, path, missed || skip > 0, exact, out);
                path.pop();
            }
        }
    }

    #[test]
    fn the_quick_search_finds_the_same_as_trying_everything() {
        let mut seed = 5u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize % n
        };
        let vocabulary = ["live", "stream", "livestream", "streams", "cut", "cutting", "25", "twenty", "five", "camera", "camrea"];
        let mut found = 0;
        for round in 0..3000 {
            let size = 2 + random(vocabulary.len() - 1);
            let mut say = |n: usize| (0..n).map(|_| vocabulary[random(size)].to_string()).collect::<Vec<_>>();
            let text = say(30);
            let words = text.iter().map(|t| crate::Word { text: t.clone(), start: 0., end: 0., confidence: 1. }).collect();
            let index = Index::new(vec![Transcript { words, ..Default::default() }]);
            let wanted = say(1 + round % 6);
            let exact = round % 4 == 0;
            let steps: Vec<_> = (0..wanted.len()).map(|i| index.matches(&wanted, i, exact)).collect();
            let mut all = Vec::new();
            for first in 0..=usize::from(!exact && wanted.len() > 3) {
                for m in &steps[first] {
                    every_chain(&steps, first + m.span, &mut vec![*m], first > 0, exact, &mut all);
                }
            }
            let mut quick = Chains::new(&steps, exact);
            let starts = quick.starts();
            for chain in &starts {
                let best = all.iter().filter(|c| c.1[0].0 == chain.from).map(|c| c.0).max().unwrap();
                let first = starts.iter().find(|c| c.from == chain.from).unwrap();
                assert_eq!(first.score, best, "{wanted:?} in {text:?}");
                assert!(all.contains(&(chain.score, quick.places(chain), chain.kind)), "{wanted:?} in {text:?}");
            }
            assert!(all.iter().all(|c| starts.iter().any(|s| s.from == c.1[0].0)));
            found += starts.len();
        }
        assert!(found > 10_000, "{found}");
    }

    #[test]
    fn slips_count_swaps_once() {
        let n = |a: &str, b: &str, l| slips(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>(), l);
        assert_eq!(n("camera", "camera", 1), Some(0));
        assert_eq!(n("camrea", "camera", 1), Some(1));
        assert_eq!(n("camra", "camera", 1), Some(1));
        assert_eq!(n("microfone", "microphone", 2), Some(2));
        assert_eq!(n("microfone", "microphone", 1), None);
        assert_eq!(n("lamp", "glass", 2), None);
    }
}
