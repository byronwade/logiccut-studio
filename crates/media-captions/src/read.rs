//! Reading caption files as they really are: odd encodings, missing lines and all.
//! Every block that cannot become a caption is reported with its line and full text.
use crate::{
    ass, markup,
    model::{Block, Cue, Format, Place, Track},
    Result,
};
use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};
use serde::Serialize;
use std::{borrow::Cow, path::Path};

pub const LIMIT: u64 = 64 << 20;

#[derive(Clone, Debug, Serialize)]
pub struct Bad {
    pub line: usize,
    pub id: Option<String>,
    pub problem: &'static str,
    pub text: String,
}
impl Bad {
    pub fn new(line: usize, id: Option<String>, problem: &'static str, text: &str) -> Self {
        Self { line, id, problem, text: text.trim().into() }
    }
}

/// Something that was understood anyway, counted so a messy file stays readable.
#[derive(Clone, Debug, Serialize)]
pub struct Note {
    pub note: &'static str,
    pub count: usize,
    pub first_line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub encoding: String,
    pub bad: Vec<Bad>,
    pub notes: Vec<Note>,
}
impl Report {
    pub fn note(&mut self, line: usize, note: &'static str) {
        match self.notes.iter_mut().find(|n| n.note == note) {
            Some(n) => n.count += 1,
            None => self.notes.push(Note { note, count: 1, first_line: line }),
        }
    }
}

pub fn decode(bytes: &[u8], label: Option<&str>, report: &mut Report) -> Result<String> {
    let chosen = match label {
        Some(l) => Some(Encoding::for_label(l.as_bytes()).ok_or("Studio does not know that text encoding")?),
        None => None,
    };
    if let Some((encoding, mark)) = Encoding::for_bom(bytes) {
        report.encoding = encoding.name().into();
        return Ok(encoding.decode_without_bom_handling(&bytes[mark..]).0.into_owned());
    }
    if let Some(encoding) = chosen {
        report.encoding = encoding.name().into();
        let (text, _, broken) = encoding.decode(bytes);
        if broken {
            report.note(1, "Some letters do not fit the chosen encoding");
        }
        return Ok(text.into_owned());
    }
    // Plain letters in UTF-16 have a zero in every other byte.
    let sample = &bytes[..bytes.len().min(400)];
    let zeros = |odd: usize| sample.iter().skip(odd).step_by(2).filter(|b| **b == 0).count() * 4 > sample.len();
    for (encoding, odd) in [(UTF_16LE, 1), (UTF_16BE, 0)] {
        if zeros(odd) {
            report.encoding = encoding.name().into();
            return Ok(encoding.decode_without_bom_handling(bytes).0.into_owned());
        }
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        report.encoding = UTF_8.name().into();
        return Ok(text.into());
    }
    // Files glued together from two sources can hold both, so decide line by line.
    let (mut text, mut mixed) = (String::with_capacity(bytes.len() + bytes.len() / 8), false);
    for (n, line) in bytes.split_inclusive(|b| *b == b'\n').enumerate() {
        text += &match std::str::from_utf8(line) {
            Ok(t) => {
                mixed |= !t.is_ascii();
                Cow::Borrowed(t)
            }
            Err(_) => {
                report.note(n + 1, "Not UTF-8, so read as Windows-1252. If accents look wrong, choose the encoding.");
                WINDOWS_1252.decode_without_bom_handling(line).0
            }
        };
    }
    report.encoding = if mixed { "UTF-8 and windows-1252 mixed" } else { "windows-1252" }.into();
    Ok(text)
}

/// Milliseconds, and whether the time was written in an unusual way.
pub fn time(text: &str) -> Option<(i64, bool)> {
    let text = text.trim();
    let (clock, fraction) = match text.rfind([',', '.']) {
        Some(i) => (&text[..i], Some(&text[i + 1..])),
        // 00:00:01:500 uses a colon where the comma belongs.
        None if text.matches(':').count() == 3 && text.len() - text.rfind(':')? == 4 => text.rsplit_once(':').map(|(a, b)| (a, Some(b)))?,
        None => (text, None),
    };
    let number = |s: &str| (!s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<i64>().ok()).flatten();
    let mut parts = clock.rsplit(':');
    let (seconds, minutes) = (number(parts.next()?)?, number(parts.next()?)?);
    let hours = parts.next().map_or(Some(0), number)?;
    if parts.next().is_some() || seconds > 59 || minutes > 59 {
        return None;
    }
    let mut ms = 0;
    if let Some(f) = fraction {
        if f.is_empty() || f.len() > 9 || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        ms = f.bytes().chain(*b"00").take(3).fold(0, |n, b| n * 10 + (b - b'0') as i64);
    }
    Some((((hours * 60 + minutes) * 60 + seconds) * 1000 + ms, fraction.is_none_or(|f| f.len() != 3)))
}

pub struct Timing<'a> {
    /// None when the line is clearly a time line but cannot be read.
    pub times: Option<(i64, i64)>,
    odd: bool,
    rest: &'a str,
}

/// A time line, or None when the line is just words.
pub fn timing(line: &str) -> Option<Timing<'_>> {
    // Two clocks and no words is a time line even when its arrow is broken. Clocks have
    // fractions, which tells them from a list of times such as 10:15, 11:30.
    let fractions = |l: &str| {
        let b = l.as_bytes();
        let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
        (1..b.len()).filter(|i| matches!(b[*i], b',' | b'.') && b[i - 1].is_ascii_digit() && matches!(digits(i + 1), 2 | 3) && b.get(i + 1 + digits(i + 1)) != Some(&b':')).count()
    };
    let broken = || {
        let bare = line.trim_start().starts_with(|c: char| c.is_ascii_digit())
            && line.matches(':').count() >= 3
            && fractions(line) == 2
            && line.chars().filter(|c| c.is_alphabetic()).count() < 2;
        bare.then_some(Timing { times: None, odd: false, rest: "" })
    };
    if !line.contains('>') {
        return broken();
    }
    let found = arrow_line(line);
    if found.is_some() { found } else { broken() }
}

fn arrow_line(line: &str) -> Option<Timing<'_>> {
    let (arrow, width, exact) = [("-->", true), ("- ->", false), ("-- >", false), ("–>", false), ("—>", false), ("->", false)]
        .iter()
        .find_map(|(a, exact)| Some((line.find(a)?, a.len(), *exact)))?;
    let (left, right) = (line[..arrow].trim(), line[arrow + width..].trim_start());
    let digits = |s: &str| s.contains(|c: char| c.is_ascii_digit());
    let clock = |s: &str| digits(s) && s.contains(':');
    if !(clock(left) || clock(right) || exact && digits(left) && right.starts_with(|c: char| c.is_ascii_digit())) {
        return None;
    }
    if !(exact || clock(left) && clock(right)) {
        return None;
    }
    // "00:00:01, 000" has a stray space inside the time.
    let mut end = right.find(char::is_whitespace).unwrap_or(right.len());
    let mut spaced = false;
    if right[..end].ends_with([',', '.', ':']) {
        let more = right[end..].trim_start();
        let skip = right.len() - more.len();
        end = skip + more.find(char::is_whitespace).unwrap_or(more.len());
        spaced = true;
    }
    let clean = |s: &str| s.replace(char::is_whitespace, "");
    let (a, b) = (time(&clean(left)), time(&clean(&right[..end])));
    let times = a.zip(b).map(|(a, b)| (a.0, b.0));
    let odd = !exact || spaced || a.is_some_and(|a| a.1) || b.is_some_and(|b| b.1) || left.contains(char::is_whitespace);
    Some(Timing { times, odd, rest: right[end..].trim() })
}

fn blank(line: &str) -> bool {
    line.trim_matches([' ', '\t', '\u{feff}']).is_empty()
}

/// WebVTT ends a caption only at a truly empty line. YouTube puts lines of one space inside.
fn divides(line: &str, vtt: bool) -> bool {
    if vtt { line.is_empty() } else { blank(line) }
}

struct Open<'a> {
    line: usize,
    id: Option<String>,
    raw: &'a str,
    timing: Timing<'a>,
}

struct Reader {
    track: Track,
    report: Report,
    number: u64,
}

impl Reader {
    /// Close a cue: `body` is every line between its time line and the next cue.
    fn finish(&mut self, open: Option<Open>, body: &[&str], first: usize) {
        let vtt = self.track.format == Format::Vtt;
        // Paragraphs as (line number, lines).
        let mut parts: Vec<(usize, &[&str])> = Vec::new();
        let mut at = 0;
        for whole in body.split(|l| divides(l, vtt)) {
            let lead = whole.iter().take_while(|l| blank(l)).count();
            let tail = whole[lead..].iter().rev().take_while(|l| blank(l)).count();
            let part = &whole[lead..whole.len() - tail];
            if !part.is_empty() {
                parts.push((first + at + lead, part));
            }
            at += whole.len() + 1;
        }
        let Some(open) = open else {
            for (line, part) in parts {
                self.stray(line, part, "Text before the first caption");
            }
            return;
        };
        self.number = open.id.as_ref().and_then(|i| i.parse().ok()).unwrap_or(self.number + 1);
        let led = body.first().is_some_and(|l| divides(l, vtt));
        let mut text = String::new();
        let mut parts = parts.into_iter().peekable();
        if !(vtt && led) {
            if let Some((line, part)) = parts.next() {
                text = part.join("\n");
                if led {
                    self.report.note(line, "Blank line between a time and its text");
                }
            }
        }
        let mut strays = Vec::new();
        for (line, part) in parts {
            let lost = part[0].trim().parse::<u64>().is_ok_and(|n| n == self.number + 1 + strays.len() as u64);
            if vtt || lost && part.len() > 1 {
                strays.push((line, part));
            } else {
                text += "\n\n";
                text += &part.join("\n");
                self.report.note(line, "Blank line inside a caption");
            }
        }
        let problem = match open.timing.times {
            None => Some("The time cannot be read"),
            Some((a, b)) if b <= a => Some("It does not end after it starts"),
            _ if text.trim().is_empty() => Some("It has no text"),
            _ => None,
        };
        if let Some(problem) = problem {
            self.report.bad.push(Bad::new(open.line, open.id, problem, &format!("{}\n{text}", open.raw)));
        } else {
            let (start, end) = open.timing.times.unwrap_or_default();
            if open.timing.odd {
                self.report.note(open.line, "Time written in an unusual way");
            }
            let mut cue = Cue { id: open.id, start, end, ..Default::default() };
            if vtt {
                cue.place = place(open.timing.rest);
            }
            if !open.timing.rest.is_empty() {
                cue.extra.insert(self.track.format.name().into(), open.timing.rest.into());
            }
            let read = if vtt { markup::read_vtt } else { markup::read_srt };
            for note in read(&text, &mut cue) {
                self.report.note(open.line, note);
            }
            if cue.runs.is_empty() {
                self.report.bad.push(Bad::new(open.line, cue.id, "It has no text", &format!("{}\n{text}", open.raw)));
            } else {
                self.track.cues.push(cue);
            }
        }
        for (line, part) in strays {
            if part[0].trim().parse::<u64>().is_ok() {
                self.number += 1;
            }
            self.stray(line, part, "This text has no time line");
        }
    }

    fn stray(&mut self, line: usize, part: &[&str], problem: &'static str) {
        let word = part[0].split(char::is_whitespace).next().unwrap_or("");
        if self.track.format == Format::Vtt && matches!(word, "NOTE" | "STYLE" | "REGION") {
            self.track.blocks.push(Block { format: Format::Vtt, after: self.track.cues.len(), text: part.join("\n") });
        } else {
            self.report.bad.push(Bad::new(line, None, problem, &part.join("\n")));
        }
    }
}

fn read_lines(text: &str, format: Format) -> (Track, Report) {
    let mut r = Reader { track: Track { format, ..Default::default() }, report: Report::default(), number: 0 };
    let lines: Vec<&str> = text.split('\n').collect();
    let mut from = 0;
    if format == Format::Vtt {
        if let Some(rest) = lines[0].strip_prefix("WEBVTT") {
            let end = lines.iter().position(|l| blank(l) || timing(l).is_some()).unwrap_or(lines.len());
            let mut header = vec![rest];
            header.extend(&lines[1..end.max(1)]);
            r.track.language = header.iter().find_map(|l| Some(l.strip_prefix("Language:")?.trim().to_string())).filter(|l| !l.is_empty());
            r.track.header = Some(header.join("\n"));
            from = end;
        } else {
            r.report.note(1, "The WEBVTT line at the top is missing");
        }
    }
    let (mut open, mut body): (Option<Open>, usize) = (None, from);
    for i in from..lines.len() {
        let Some(timing) = timing(lines[i]) else { continue };
        // The line above may name this cue, or be the end of the one before.
        let mut until = i;
        let mut id = None;
        if i > body && !blank(lines[i - 1]) {
            let last = lines[i - 1].trim();
            let gap = i - 1 == body && (open.is_none() || format == Format::Srt) || i - 1 > body && blank(lines[i - 2]);
            let number = last.parse::<u64>().ok();
            let next = number == Some(r.number + 1 + open.is_some() as u64) || number.is_some() && number == open.as_ref().and_then(|o| o.id.as_ref()?.parse::<u64>().ok()).map(|n| n + 1);
            if (gap || next) && (format == Format::Vtt || number.is_some()) {
                until = i - 1;
                id = Some(last.to_string());
            }
            if !gap {
                r.report.note(i + 1, "No blank line between two captions");
            }
        }
        r.finish(open.take(), &lines[body..until], body + 1);
        open = Some(Open { line: i + 1, id, raw: lines[i], timing });
        body = i + 1;
    }
    r.finish(open, &lines[body.min(lines.len())..], body + 1);
    (r.track, r.report)
}

/// Read a WebVTT settings line such as `line:0 position:20% align:start`.
pub fn place(settings: &str) -> Place {
    let (mut row, mut side, mut x, mut y) = (0u8, 1u8, None, None);
    let percent = |v: &str| v.strip_suffix('%')?.parse::<f64>().ok().filter(|v| (0. ..=100.).contains(v));
    let side_of = |v: &str| match v {
        "start" | "left" | "line-left" => Some(0),
        "end" | "right" | "line-right" => Some(2),
        "center" | "middle" => Some(1),
        _ => None,
    };
    let mut own = None;
    for setting in settings.split_whitespace() {
        let Some((key, value)) = setting.split_once(':') else { continue };
        let (value, align) = value.split_once(',').unwrap_or((value, ""));
        match key {
            "line" => match percent(value) {
                Some(p) => {
                    row = match align {
                        "center" => 1,
                        "end" => 0,
                        _ => 2,
                    };
                    y = Some(p);
                }
                None => row = if value.parse::<i32>().is_ok_and(|n| n >= 0) { 2 } else { 0 },
            },
            "position" => {
                x = percent(value);
                own = side_of(align);
            }
            "align" => side = side_of(value).unwrap_or(1),
            _ => {}
        }
    }
    if x.is_some() {
        side = own.unwrap_or(side);
    }
    if row == 1 && y == Some(50.) {
        y = None;
    }
    // Both or neither: a lone value gets the default the format would use.
    if x.is_some() || y.is_some() {
        x = x.or(Some([0., 50., 100.][side as usize]));
        y = y.or(Some([100., 50., 0.][row as usize]));
    }
    Place { anchor: row * 3 + side + 1, x, y }
}

pub fn parse(text: &str, hint: Option<Format>) -> Result<(Track, Report)> {
    // Some tools write CR CR LF, which would otherwise double every line.
    let mut text = Cow::Borrowed(text.trim_start_matches('\u{feff}'));
    for ending in ["\r\r\n", "\r\n", "\r"] {
        if text.contains(ending) {
            text = text.replace(ending, "\n").into();
        }
    }
    let top = text.trim_start();
    let format = if top.starts_with("WEBVTT") {
        text = top.to_string().into();
        Format::Vtt
    } else if ["[script info]", "[v4", "[events]"].iter().any(|s| top.get(..s.len()).is_some_and(|t| t.eq_ignore_ascii_case(s))) {
        Format::Ass
    } else {
        match hint {
            Some(f) if f != Format::Ass => f,
            _ => Format::Srt,
        }
    };
    let (mut track, report) = if format == Format::Ass { ass::read(&text) } else { read_lines(&text, format) };
    if track.cues.is_empty() && report.bad.iter().all(|b| b.problem.starts_with("Text before") || b.problem.starts_with("This")) {
        return Err("No captions were found. Studio reads SRT, WebVTT and ASS files.".into());
    }
    let mut report = report;
    if track.cues.windows(2).any(|w| w[1].start < w[0].start) {
        report.note(0, "Captions were out of order and have been sorted by time");
        track.cues.sort_by_key(|c| c.start);
    }
    Ok((track, report))
}

/// movie.pt-BR.srt says its language in its name, and movie.en.sdh.srt what kind it is too.
fn named_language(path: &Path) -> Option<String> {
    let mut parts: Vec<&str> = path.file_stem()?.to_str()?.split('.').skip(1).collect();
    let tag = |t: &str| crate::model::valid_language(t) && (t.len() == 2 || t.as_bytes().get(2) == Some(&b'-'));
    while parts.last().is_some_and(|p| ["cc", "sdh", "forced", "default"].iter().any(|k| p.eq_ignore_ascii_case(k))) {
        parts.pop();
    }
    // "hi" is Hindi, unless a language stands before it. Then it means hearing impaired.
    if let [.., before, last] = parts[..] {
        if last.eq_ignore_ascii_case("hi") && tag(before) && before.starts_with(|c: char| c.is_ascii_lowercase()) && crate::fit::expected(before).is_some() {
            return Some(before.into());
        }
    }
    parts.last().filter(|t| tag(t)).map(|t| t.to_string())
}

pub fn file(path: &Path, encoding: Option<&str>) -> Result<(Track, Report)> {
    let size = std::fs::metadata(path).map_err(|e| format!("Cannot read the caption file: {e}"))?.len();
    if size > LIMIT {
        return Err("This caption file is over 64 MB. Split it first.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read the caption file: {e}"))?;
    let mut first = Report::default();
    let text = decode(&bytes, encoding, &mut first)?;
    let hint = path.extension().and_then(|e| e.to_str()).and_then(Format::from_name);
    let (mut track, mut report) = parse(&text, hint)?;
    report.encoding = first.encoding;
    report.notes.splice(0..0, first.notes);
    if track.language.is_none() {
        track.language = named_language(path);
    }
    Ok((track, report))
}
