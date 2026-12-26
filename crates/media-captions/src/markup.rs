//! Styling inside a cue, for SRT and WebVTT.
use crate::{
    ass,
    model::{color, Cue, Format, Style, NAMED},
};

/// Stops text such as a literal "<i>" being read as styling where a format has no
/// escape. Invisible, and removed again on reading.
pub const JOINER: char = '\u{2060}';
/// Holds a blank line open, because an empty line would end the cue.
const HOLD: &str = "\u{a0}";

fn tag_end(rest: &str) -> Option<usize> {
    rest.find('>').filter(|e| !rest[..*e].contains('\n') || *e < 200)
}

fn unhold(text: &str) -> String {
    text.split('\n').map(|l| if l == HOLD { "" } else { l.strip_prefix(JOINER).unwrap_or(l) }).collect::<Vec<_>>().join("\n")
}

fn hold(text: &str) -> String {
    let line = |l: &str| {
        if l.trim_matches([' ', '\t', '\r']).is_empty() {
            HOLD.into()
        } else if crate::read::timing(l).is_some() {
            // No format can hold a bare time line inside a caption.
            format!("{JOINER}{}", l.replace("-->", "→").replace('>', "›"))
        } else {
            l.to_string()
        }
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// Open tags, each with the style that applies again once it closes.
struct Stack(Vec<(String, Style)>);
impl Stack {
    fn close(&mut self, name: &str, style: &mut Style) -> bool {
        let Some(at) = self.0.iter().rposition(|t| t.0 == name) else { return false };
        *style = self.0[at].1.clone();
        self.0.truncate(at);
        true
    }
}

/// Fill the cue from SRT text. Returns plain notes about anything odd.
pub fn read_srt(text: &str, cue: &mut Cue) -> Vec<&'static str> {
    let text = &unhold(text);
    let (mut style, mut stack, mut notes) = (Style::default(), Stack(vec![]), vec![]);
    let (mut from, mut at) = (0, 0);
    let base = ass::Look::default();
    while let Some(next) = text[at..].find(['<', '{']) {
        let i = at + next;
        let rest = &text[i + 1..];
        at = i + 1;
        if rest.starts_with(JOINER) {
            cue.push(&text[from..at], &style);
            from = at + JOINER.len_utf8();
            at = from;
            continue;
        }
        if text.as_bytes()[i] == b'{' {
            let Some(end) = rest.find('}').filter(|_| rest.starts_with('\\')) else { continue };
            cue.push(&text[from..i], &style);
            // Players place SRT overrides on ASS's old default 384 by 288 grid.
            let was = style.hidden;
            let mut unknown = ass::overrides(&rest[..end], &mut style, &base, &mut cue.place, (384., 288.));
            if style.hidden != was {
                unknown = format!("\\alpha&H{}&{unknown}", if was { "00" } else { "FF" }); // SRT has no tag of its own for this
            }
            if !unknown.is_empty() {
                cue.push_raw(&format!("{{{unknown}}}"), &style, Format::Srt);
            }
            from = i + end + 2;
            at = from;
            continue;
        }
        let Some(end) = tag_end(rest) else { continue };
        let tag = rest[..end].trim();
        let (closing, body) = tag.strip_prefix('/').map_or((false, tag), |b| (true, b.trim()));
        let name = body.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_ascii_lowercase();
        // Only these are SRT styling. Anything else, such as "<3", is the caption itself.
        if !matches!(name.as_str(), "b" | "i" | "u" | "s" | "font") || (name != "font" && body.len() != 1) {
            continue;
        }
        cue.push(&text[from..i], &style);
        from = i + end + 2;
        at = from;
        if closing {
            if !stack.close(&name, &mut style) {
                notes.push("A closing tag had no opening tag");
            }
            continue;
        }
        stack.0.push((name.clone(), style.clone()));
        match name.as_str() {
            "b" => style.bold = true,
            "i" => style.italic = true,
            "u" => style.underline = true,
            "s" => style.strike = true,
            _ => {
                for (key, value) in attributes(&body[4..]) {
                    match key.as_str() {
                        "color" => style.color = Some(color(&value).unwrap_or(value)),
                        "face" => style.font = Some(value),
                        "size" => style.size = Some(value),
                        _ => notes.push("An unknown font setting was left out"),
                    }
                }
            }
        }
    }
    cue.push(&text[from..], &style);
    if !stack.0.is_empty() {
        notes.push("A styling tag was never closed");
    }
    notes
}

fn attributes(mut text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some((key, rest)) = text.split_once('=') {
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (value, after) = match quote {
            Some(q) => rest[1..].split_once(q).unwrap_or((&rest[1..], "")),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        out.push((key.trim().to_ascii_lowercase(), value.to_string()));
        text = after;
    }
    out
}

/// Write runs with nested tags, closing and opening only what changes.
fn nest(cue: &Cue, format: Format, tags: fn(&Style) -> Vec<(String, &'static str)>, escape: fn(&str) -> String) -> String {
    let (mut out, mut open) = (String::new(), Vec::<(String, &'static str)>::new());
    for run in &cue.runs {
        if run.raw.is_some_and(|f| f != format) {
            continue;
        }
        let want = tags(&run.style);
        let same = open.iter().zip(&want).take_while(|(a, b)| a == b).count();
        open.drain(same..).rev().for_each(|t| out += t.1);
        want[same..].iter().for_each(|t| out += &t.0);
        open = want;
        out += &if run.raw.is_some() { run.text.clone() } else { escape(&run.text) };
    }
    open.iter().rev().for_each(|t| out += t.1);
    out
}

fn letters(s: &Style) -> impl Iterator<Item = (String, &'static str)> {
    [(s.bold, "<b>", "</b>"), (s.italic, "<i>", "</i>"), (s.underline, "<u>", "</u>")]
        .into_iter().filter(|t| t.0).map(|t| (t.1.to_string(), t.2))
}

/// `grid` also writes exact positions, which only makes sense back into an SRT that had them.
pub fn write_srt(cue: &Cue, grid: bool) -> String {
    let body = nest(
        cue,
        Format::Srt,
        |s| {
            let mut font = String::new();
            for (key, value) in [("color", &s.color), ("face", &s.font), ("size", &s.size)] {
                if let Some(v) = value {
                    font += &format!(" {key}=\"{}\"", v.replace(['"', '>', '\n'], ""));
                }
            }
            let mut tags: Vec<_> = letters(s).collect();
            if !font.is_empty() {
                tags.insert(0, (format!("<font{font}>"), "</font>"));
            }
            if s.strike {
                tags.push(("<s>".into(), "</s>"));
            }
            tags
        },
        |text| {
            let mut out = String::with_capacity(text.len());
            for (i, c) in text.char_indices() {
                out.push(c);
                let rest = &text[i + c.len_utf8()..];
                let styled = || {
                    let word = rest.trim_start_matches(['/', ' ']);
                    let name = word.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
                    ["b", "i", "u", "s", "font"].iter().any(|t| name.eq_ignore_ascii_case(t))
                };
                if c == '<' && styled() || c == '{' && rest.starts_with('\\') {
                    out.push(JOINER);
                }
            }
            out
        },
    );
    let mut place = if cue.place.anchor == 2 { String::new() } else { format!("\\an{}", cue.place.anchor) };
    if let (true, Some(x), Some(y)) = (grid, cue.place.x, cue.place.y) {
        place += &format!("\\pos({:.2},{:.2})", x * 3.84, y * 2.88);
    }
    if !place.is_empty() {
        place = format!("{{{place}}}");
    }
    place + &hold(&body)
}

pub fn read_vtt(text: &str, cue: &mut Cue) -> Vec<&'static str> {
    let text = &unhold(text);
    let (mut style, mut stack, mut notes) = (Style::default(), Stack(vec![]), vec![]);
    let mut at = 0;
    while at < text.len() {
        let next = text[at..].find('<').map_or(text.len(), |n| at + n);
        cue.push(&unescape(&text[at..next]), &style);
        if next == text.len() {
            break;
        }
        let rest = &text[next + 1..];
        let end = tag_end(rest).filter(|_| rest.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '.')));
        let Some(end) = end else {
            cue.push("<", &style);
            notes.push("A bare < was kept as text");
            at = next + 1;
            continue;
        };
        let tag = &rest[..end];
        at = next + end + 2;
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            if matches!(name, "ruby" | "rt") {
                cue.push_raw(&format!("<{tag}>"), &style, Format::Vtt);
            } else if !stack.close(name, &mut style) {
                notes.push("A closing tag had no opening tag");
            }
            continue;
        }
        let (head, annotation) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let mut parts = head.split('.');
        let name = parts.next().unwrap_or("");
        if !matches!(name, "b" | "i" | "u" | "c" | "v" | "lang") {
            cue.push_raw(&format!("<{tag}>"), &style, Format::Vtt); // karaoke times, ruby and unknown tags
            continue;
        }
        stack.0.push((name.into(), style.clone()));
        for class in parts.filter(|c| !c.is_empty()) {
            let hex = class.strip_prefix("color").filter(|h| h.len() == 6).and_then(color);
            match hex.or_else(|| NAMED[..8].iter().find(|n| n.0 == class).map(|n| n.1.to_string())) {
                Some(c) => style.color = Some(c),
                None => style.classes.push(class.into()),
            }
        }
        let annotation = Some(unescape(annotation.trim())).filter(|a| !a.is_empty());
        match name {
            "b" => style.bold = true,
            "i" => style.italic = true,
            "u" => style.underline = true,
            "v" => style.speaker = annotation,
            "lang" => style.language = annotation,
            _ => {}
        }
    }
    // A voice may run to the end of its cue without being closed.
    if stack.0.iter().any(|t| t.0 != "v") {
        notes.push("A styling tag was never closed");
    }
    notes
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.into();
    }
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i..];
        let end = rest[..rest.len().min(12)].find(';').unwrap_or(0);
        let code = |s: &str| match s.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok(),
            None => s.parse().ok(),
        };
        let c = match rest.get(1..end.max(1)).unwrap_or("") {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "lrm" => Some('\u{200e}'),
            "rlm" => Some('\u{200f}'),
            other => other.strip_prefix('#').and_then(code).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn write_vtt(cue: &Cue) -> String {
    let body = nest(
        cue,
        Format::Vtt,
        |s| {
            let mut tags = Vec::new();
            if let Some(v) = &s.speaker {
                tags.push((format!("<v {}>", escape(&v.replace('\n', " "))), "</v>"));
            }
            if let Some(l) = &s.language {
                tags.push((format!("<lang {}>", escape(l)), "</lang>"));
            }
            let mut classes = s.classes.clone();
            if let Some(c) = s.color.as_deref().and_then(color) {
                let named = NAMED[..8].iter().find(|n| n.1 == c);
                classes.insert(0, named.map_or_else(|| format!("color{}", c[1..].to_uppercase()), |n| n.0.into()));
            }
            if !classes.is_empty() {
                tags.push((format!("<c.{}>", classes.join(".")), "</c>"));
            }
            tags.extend(letters(s));
            tags
        },
        escape,
    );
    hold(&body)
}
