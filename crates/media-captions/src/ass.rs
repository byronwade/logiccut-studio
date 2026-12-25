//! Advanced SubStation Alpha: reading, writing, and its override tags.
use crate::{
    markup::JOINER,
    model::{color, Block, Cue, Format, Place, Run, Style, Track},
    read::{Bad, Report},
};
use std::{collections::HashMap, fmt::Write};

/// The parts of a named style that the cue model can hold.
#[derive(Clone, Debug, Default)]
pub struct Look {
    style: Style,
    anchor: Option<u8>,
}

struct Head {
    looks: HashMap<String, Look>,
    size: (f64, f64),
    hard_breaks: bool,
}

const FIELDS: &str = "Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text";

pub fn default_header(language: Option<&str>) -> String {
    let language = language.map(|l| format!("Language: {l}\n")).unwrap_or_default();
    format!(
        "[Script Info]\nScriptType: v4.00+\n{language}PlayResX: 1920\nPlayResY: 1080\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\n{STYLE_FORMAT}\n\
         Style: Default,Arial,58,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,3,0,2,96,96,54,-1\n"
    )
}

pub const STYLE_FORMAT: &str = "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding";

/// ASS colors run blue, green, red, with an optional alpha in front.
fn from_ass(text: &str) -> Option<String> {
    let t = text.trim().trim_matches(['&', 'H', 'h']);
    Some(rgb(u32::from_str_radix(t, 16).ok()?))
}

fn rgb(v: u32) -> String {
    format!("#{:02x}{:02x}{:02x}", v & 255, v >> 8 & 255, v >> 16 & 255)
}

/// A color in a named style. Older files write plain numbers, sometimes negative.
fn style_color(text: &str) -> Option<u32> {
    if text.contains(['H', 'h']) {
        u32::from_str_radix(text.trim_matches(['&', 'H', 'h']), 16).ok()
    } else {
        text.parse::<i64>().ok().map(|v| v as u32)
    }
}

pub fn to_ass(hex: &str) -> Option<String> {
    let c = color(hex)?;
    Some(format!("&H{}{}{}&", &c[5..7], &c[3..5], &c[1..3]).to_uppercase())
}

fn head(text: &str) -> Head {
    let mut h = Head { looks: HashMap::new(), size: (384., 288.), hard_breaks: false };
    let (mut names, mut old) = (Vec::new(), false);
    for line in text.lines() {
        if line.trim().eq_ignore_ascii_case("[v4 styles]") {
            old = true;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match key.trim() {
            "PlayResX" => h.size.0 = value.parse().ok().filter(|v| *v > 0.).unwrap_or(384.),
            "PlayResY" => h.size.1 = value.parse().ok().filter(|v| *v > 0.).unwrap_or(288.),
            "WrapStyle" => h.hard_breaks = value == "2",
            "Format" => names = value.split(',').map(|n| n.trim().to_ascii_lowercase()).collect(),
            "Style" => {
                let get = |name: &str| names.iter().position(|n| n == name).and_then(|i| value.split(',').nth(i)).unwrap_or("").trim();
                let on = |name| !matches!(get(name), "" | "0");
                let fill = style_color(get("primarycolour"));
                let clear = |c: Option<u32>| c.is_some_and(|c| c >> 24 == 255);
                let no_edge = get("outline").parse() == Ok(0.);
                let style = Style {
                    hidden: !old && clear(fill) && (no_edge || clear(style_color(get("outlinecolour")))),
                    bold: on("bold"), italic: on("italic"), underline: on("underline"), strike: on("strikeout"),
                    color: fill.map(rgb).filter(|c| c != "#ffffff"),
                    ..Default::default()
                };
                let anchor = get("alignment").parse().ok().map(|a: u8| if old { old_anchor(a) } else { a });
                h.looks.insert(get("name").trim_start_matches('*').into(), Look { style, anchor });
            }
            _ => {}
        }
    }
    h
}

fn old_anchor(a: u8) -> u8 {
    match a {
        5..=7 => a + 2,
        9..=11 => a - 5,
        _ => a,
    }
}

/// Apply one {...} block. Returns the tags the model cannot hold.
pub fn overrides(block: &str, style: &mut Style, base: &Look, place: &mut Place, size: (f64, f64)) -> String {
    let (mut unknown, mut depth, mut from) = (String::new(), 0, 0);
    let mut cuts: Vec<usize> = Vec::new();
    for (i, c) in block.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '\\' if depth <= 0 => cuts.push(i),
            _ => {}
        }
    }
    cuts.push(block.len());
    for end in cuts {
        let tag = &block[from..end];
        from = end;
        let Some(t) = tag.strip_prefix('\\') else {
            unknown += tag;
            continue;
        };
        let t = t.trim();
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        let flag = |s: &str, base: bool| if s.is_empty() { base } else { s == "1" || s.len() == 3 && s >= "600" };
        let known = match t.as_bytes() {
            [b'b', ..] if digits(&t[1..]) => { style.bold = flag(&t[1..], base.style.bold); true }
            [b'i', ..] if digits(&t[1..]) => { style.italic = flag(&t[1..], base.style.italic); true }
            [b'u', ..] if digits(&t[1..]) => { style.underline = flag(&t[1..], base.style.underline); true }
            [b's', ..] if digits(&t[1..]) => { style.strike = flag(&t[1..], base.style.strike); true }
            [b'c', b'&' | b'H', ..] | [b'1', b'c', ..] | [b'c'] => {
                let value = t.trim_start_matches('1').trim_start_matches('c');
                style.color = if value.is_empty() { base.style.color.clone() } else { from_ass(value).filter(|c| c != "#ffffff") };
                true
            }
            [b'f', b'n', ..] => { style.font = Some(t[2..].to_string()).filter(|f| !f.is_empty() && f != "0"); true }
            [b'f', b's', rest @ ..] if rest.iter().all(|b| b.is_ascii_digit() || *b == b'.') => {
                style.size = Some(t[2..].to_string()).filter(|s| !s.is_empty());
                true
            }
            [b'a', b'l', b'p', b'h', b'a', ..] => {
                let clear = match t[5..].trim_matches(['&', 'H', 'h']) {
                    "" => Some(base.style.hidden),
                    v => u8::from_str_radix(v, 16).ok().map(|a| a == 255),
                };
                let was = std::mem::replace(&mut style.hidden, clear.unwrap_or(false));
                // Half see-through text has no place in the model, so its tag is kept as it is.
                clear == Some(true) || was && matches!(t[5..].trim_matches(['&', 'H', 'h']), "" | "0" | "00")
            }
            [b't', b'(', ..] if style.hidden && ["alpha", "1a", "3a"].iter().any(|a| t.contains(&format!("\\{a}"))) => {
                style.hidden = false; // it fades in
                unknown += "\\alpha&HFF&";
                false
            }
            [b'r'] => { *style = Style { speaker: style.speaker.clone(), ..base.style.clone() }; true }
            [b'a', b'n', d @ b'1'..=b'9'] => { place.anchor = d - b'0'; true }
            [b'a', ..] if t[1..].parse::<u8>().is_ok_and(|a| (1..=11).contains(&a)) => {
                place.anchor = old_anchor(t[1..].parse().unwrap_or(2));
                true
            }
            [b'p', b'o', b's', b'(', ..] => {
                let mut xy = t[4..].trim_end_matches(')').split(',').map(|n| n.trim().parse::<f64>().ok());
                match (xy.next().flatten(), xy.next().flatten()) {
                    (Some(x), Some(y)) => {
                        let percent = |v: f64, whole: f64| Some((v / whole * 10000.).round() / 100.);
                        (place.x, place.y) = (percent(x, size.0), percent(y, size.1));
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if !known {
            unknown += tag;
        }
    }
    unknown
}

fn read_text(text: &str, cue: &mut Cue, look: &Look, head: &Head, speaker: Option<String>) {
    let mut style = Style { speaker, ..look.style.clone() };
    cue.place.anchor = look.anchor.filter(|a| (1..=9).contains(a)).unwrap_or(2);
    let (mut plain, mut rest, mut drawing) = (String::new(), text, false);
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if let ('{', Some(end)) = (c, after.find('}')) {
            cue.push(&std::mem::take(&mut plain), &style);
            let block = &after[..end];
            let unknown = overrides(block, &mut style, look, &mut cue.place, head.size);
            for tag in unknown.split('\\') {
                if let Some(p) = tag.strip_prefix('p').and_then(|n| n.trim().parse::<u32>().ok()) {
                    drawing = p > 0;
                }
            }
            if !unknown.is_empty() {
                cue.push_raw(&format!("{{{unknown}}}"), &style, Format::Ass);
            }
            rest = &after[end + 1..];
            continue;
        }
        if drawing {
            // Vector shapes are numbers, not words.
            let end = rest.find('{').filter(|e| *e > 0).unwrap_or(rest.len());
            cue.push_raw(&rest[..end], &style, Format::Ass);
            rest = &rest[end..];
            continue;
        }
        rest = after;
        if c != '\\' {
            plain.push(c);
            continue;
        }
        let Some(next) = rest.chars().next() else {
            plain.push(c);
            break;
        };
        match next {
            'N' => plain.push('\n'),
            'n' => plain.push(if head.hard_breaks { '\n' } else { ' ' }),
            'h' => plain.push('\u{a0}'),
            '{' | '}' => plain.push(next),
            JOINER => plain.push('\\'),
            _ => {
                plain.push('\\');
                continue;
            }
        }
        rest = &rest[next.len_utf8()..];
    }
    cue.push(&plain, &style);
}

pub fn read(text: &str) -> (Track, Report) {
    let (mut track, mut report) = (Track { format: Format::Ass, ..Default::default() }, Report::default());
    let (mut header, mut events, mut inside) = (String::new(), Vec::new(), false);
    for (n, line) in text.split('\n').enumerate() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            inside = t.eq_ignore_ascii_case("[events]");
        }
        if inside {
            events.push((n + 1, line));
        } else {
            header += line;
            header.push('\n');
        }
    }
    let header = header.trim().to_string() + "\n";
    let info = head(&header);
    track.language = header.lines().find_map(|l| Some(l.strip_prefix("Language:")?.trim().to_string())).filter(|l| !l.is_empty());
    track.header = Some(header);
    let split = |s: &str| s.split(',').map(|n| n.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let mut names = split(FIELDS);
    for (n, line) in events {
        let Some((kind, value)) = line.split_once(':') else {
            if !line.trim().is_empty() && !line.trim().starts_with('[') && !line.trim().starts_with(';') {
                report.bad.push(Bad::new(n, None, "This line is not a caption", line));
            }
            continue;
        };
        match kind.trim() {
            "Format" => names = split(value),
            "Dialogue" => {
                let fields: Vec<&str> = value.trim_start().splitn(names.len(), ',').collect();
                let get = |name: &str| names.iter().position(|f| f == name).and_then(|i| fields.get(i)).map_or("", |v| v.trim());
                if fields.len() < names.len() {
                    report.bad.push(Bad::new(n, None, "This caption line is missing some fields", line));
                    continue;
                }
                let times = (crate::read::time(get("start")), crate::read::time(get("end")));
                let (Some((start, _)), Some((end, _))) = times else {
                    report.bad.push(Bad::new(n, None, "The time cannot be read", line));
                    continue;
                };
                if end <= start {
                    report.bad.push(Bad::new(n, None, "It does not end after it starts", line));
                    continue;
                }
                let mut cue = Cue { start, end, ..Default::default() };
                let look = info.looks.get(get("style").trim_start_matches('*')).cloned().unwrap_or_default();
                let speaker = Some(get("name").to_string()).filter(|s| !s.is_empty());
                read_text(fields.last().unwrap_or(&""), &mut cue, &look, &info, speaker);
                if cue.runs.is_empty() {
                    report.bad.push(Bad::new(n, None, "It has no text", line));
                    continue;
                }
                let zero = |s: &str| if s.trim_matches('0').is_empty() { "0".into() } else { s.to_string() };
                let extra = [zero(get("layer")), get("style").into(), zero(get("marginl")), zero(get("marginr")), zero(get("marginv")), get("effect").into()].join(",");
                if extra != "0,Default,0,0,0," {
                    cue.extra.insert("ass".into(), extra);
                }
                track.cues.push(cue);
            }
            _ => track.blocks.push(Block { format: Format::Ass, after: track.cues.len(), text: line.trim_end().into() }),
        }
    }
    (track, report)
}

pub fn stamp(centi: i64) -> String {
    format!("{}:{:02}:{:02}.{:02}", centi / 360_000, centi / 6000 % 60, centi / 100 % 60, centi % 100)
}

/// Text that can never be mistaken for a tag or a line break.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out += "\\N",
            '\u{a0}' => out += "\\h",
            '{' => out += "\\{",
            '}' => out += "\\}",
            '\\' => {
                out.push('\\');
                out.push(JOINER);
            }
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// The tags that turn one style into another.
pub fn change(from: &Style, to: &Style) -> String {
    let mut out = String::new();
    for (tag, a, b) in [("b", from.bold, to.bold), ("i", from.italic, to.italic), ("u", from.underline, to.underline), ("s", from.strike, to.strike)] {
        if a != b {
            let _ = write!(out, "\\{tag}{}", b as u8);
        }
    }
    if from.hidden != to.hidden {
        out += if to.hidden { "\\alpha&HFF&" } else { "\\alpha&H00&" };
    }
    if from.color != to.color {
        let c = to.color.as_deref().map_or(Some("&HFFFFFF&".into()), to_ass);
        c.iter().for_each(|c| out += &format!("\\c{c}"));
    }
    let clean = |s: &str| s.replace(['\\', '{', '}', '(', ')', '\n'], "");
    if from.font != to.font {
        out += &format!("\\fn{}", to.font.as_deref().map(clean).unwrap_or_default());
    }
    if from.size != to.size {
        let size = to.size.as_deref().unwrap_or("");
        if size.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            out += &format!("\\fs{size}");
        }
    }
    out
}

pub fn write(track: &Track) -> String {
    let kept = track.header.as_deref().filter(|_| track.format == Format::Ass);
    let header = kept.map_or_else(|| default_header(track.language.as_deref()), str::to_string);
    let info = head(&header);
    let mut out = header.trim_end().to_string();
    if let Some(l) = track.language.as_deref().filter(|_| !header.contains("\nLanguage:")) {
        out = out.replacen("[Script Info]\n", &format!("[Script Info]\nLanguage: {l}\n"), 1);
    }
    let _ = write!(out, "\n\n[Events]\nFormat: {FIELDS}\n");
    let mut blocks = track.blocks.iter().filter(|b| b.format == Format::Ass).peekable();
    for n in 0..=track.cues.len() {
        while let Some(b) = blocks.next_if(|b| b.after <= n || n == track.cues.len()) {
            out += &b.text;
            out.push('\n');
        }
        let Some(cue) = track.cues.get(n) else { break };
        let extra: Vec<&str> = cue.extra.get("ass").map_or("0,Default,0,0,0,", String::as_str).splitn(6, ',').collect();
        let get = |i: usize| extra.get(i).copied().unwrap_or("");
        let look = info.looks.get(get(1).trim_start_matches('*')).cloned().unwrap_or_default();
        let speaker = cue.runs.iter().find_map(|r| r.style.speaker.as_deref()).unwrap_or("").replace([',', '\n'], " ");
        let _ = write!(
            out, "Dialogue: {},{},{},{},{speaker},{},{},{},{},",
            get(0), stamp(cue.start / 10), stamp(cue.end / 10), get(1), get(2), get(3), get(4), get(5)
        );
        let mut tags = String::new();
        if cue.place.anchor != look.anchor.unwrap_or(2) {
            let _ = write!(tags, "\\an{}", cue.place.anchor);
        }
        if let (Some(x), Some(y)) = (cue.place.x, cue.place.y) {
            let near = |v: f64, whole: f64| (v / 100. * whole * 100.).round() / 100.;
            let _ = write!(tags, "\\pos({},{})", near(x, info.size.0), near(y, info.size.1));
        }
        out += &runs(&cue.runs, look.style, tags);
        out.push('\n');
    }
    out
}

pub fn runs(runs: &[Run], mut now: Style, mut tags: String) -> String {
    let mut out = String::new();
    for run in runs.iter().filter(|r| r.raw.is_none_or(|f| f == Format::Ass)) {
        tags += &change(&now, &run.style);
        if !tags.is_empty() {
            let _ = write!(out, "{{{tags}}}");
            tags.clear();
        }
        now = run.style.clone();
        out += &if run.raw.is_some() { run.text.replace('\n', "") } else { escape(&run.text) };
    }
    out
}
