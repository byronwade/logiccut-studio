//! One timed-cue model for every caption format. Times are whole milliseconds.
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Srt,
    Vtt,
    Ass,
}
impl Format {
    pub fn name(self) -> &'static str {
        ["srt", "vtt", "ass"][self as usize]
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "srt" => Self::Srt,
            "vtt" | "webvtt" => Self::Vtt,
            "ass" | "ssa" => Self::Ass,
            _ => return None,
        })
    }
}

fn unset<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    #[serde(skip_serializing_if = "unset")]
    pub bold: bool,
    #[serde(skip_serializing_if = "unset")]
    pub italic: bool,
    #[serde(skip_serializing_if = "unset")]
    pub underline: bool,
    #[serde(skip_serializing_if = "unset")]
    pub strike: bool,
    /// #rrggbb, or the source's own word when it is not a color we know.
    #[serde(skip_serializing_if = "unset")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "unset")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "unset")]
    pub size: Option<String>,
    #[serde(skip_serializing_if = "unset")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "unset")]
    pub speaker: Option<String>,
    /// Fully see-through in the source, so a viewer never reads it.
    #[serde(skip_serializing_if = "unset")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "unset")]
    pub classes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub text: String,
    #[serde(flatten)]
    pub style: Style,
    /// Set when `text` is markup only this format understands. It is kept, never shown.
    #[serde(default, skip_serializing_if = "unset")]
    pub raw: Option<Format>,
}

/// Where a cue sits. `anchor` follows the number pad (2 is bottom centre, 8 is top
/// centre). `x` and `y` are percentages of the picture, when the source gave them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub anchor: u8,
    #[serde(skip_serializing_if = "unset")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "unset")]
    pub y: Option<f64>,
}
impl Default for Place {
    fn default() -> Self {
        Self { anchor: 2, x: None, y: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    pub id: Option<String>,
    pub start: i64,
    pub end: i64,
    pub runs: Vec<Run>,
    pub place: Place,
    /// Settings that belong to one format, kept word for word.
    pub extra: BTreeMap<String, String>,
}

impl Cue {
    pub fn push(&mut self, text: &str, style: &Style) {
        if text.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(r) if r.raw.is_none() && r.style == *style => r.text.push_str(text),
            _ => self.runs.push(Run { text: text.into(), style: style.clone(), raw: None }),
        }
    }

    pub fn push_raw(&mut self, text: &str, style: &Style, format: Format) {
        self.runs.push(Run { text: text.into(), style: style.clone(), raw: Some(format) });
    }

    /// What a viewer reads.
    pub fn text(&self) -> String {
        self.runs.iter().filter(|r| r.raw.is_none()).map(|r| r.text.as_str()).collect()
    }

    /// Whether any of it is meant to be read on screen.
    pub fn visible(&self) -> bool {
        self.runs.iter().any(|r| r.raw.is_none() && !r.style.hidden && !r.text.trim().is_empty())
    }

    pub fn json(&self) -> Value {
        let mut v = json!({ "start": self.start as f64 / 1000., "end": self.end as f64 / 1000. });
        // Plain cues carry `text`; cues with styling carry `runs` instead, so the two never disagree.
        if self.runs.iter().all(|r| r.raw.is_none() && unset(&r.style)) {
            v["text"] = self.text().into();
        } else {
            v["runs"] = json!(self.runs);
        }
        if let Some(id) = &self.id {
            v["id"] = json!(id);
        }
        if self.place != Place::default() {
            v["place"] = json!(self.place);
        }
        if !self.extra.is_empty() {
            v["extra"] = json!(self.extra);
        }
        v
    }

    fn from_json(v: &Value, n: usize) -> Result<Self> {
        let bad = |what: &str| format!("Caption {n}: {what}");
        let time = |key: &str| {
            v[key]
                .as_f64()
                .filter(|t| (0. ..360_000.).contains(t))
                .map(|t| (t * 1000.).round() as i64)
                .ok_or_else(|| bad(&format!("{key} must be a time in seconds")))
        };
        let mut cue = Cue { start: time("start")?, end: time("end")?, ..Default::default() };
        if cue.end <= cue.start {
            return Err(bad("it must end after it starts"));
        }
        if let Some(runs) = v.get("runs") {
            cue.runs = serde_json::from_value(runs.clone()).map_err(|e| bad(&format!("runs are not valid: {e}")))?;
        } else {
            let text = v["text"].as_str().ok_or_else(|| bad("text is missing"))?;
            cue.push(&text.replace("\r\n", "\n"), &Style::default());
        }
        if cue.text().trim().is_empty() && cue.runs.iter().all(|r| r.raw.is_none()) {
            return Err(bad("it has no text"));
        }
        if let Some(p) = v.get("place") {
            cue.place = serde_json::from_value(p.clone()).map_err(|e| bad(&format!("place is not valid: {e}")))?;
            if !(1..=9).contains(&cue.place.anchor) {
                return Err(bad("anchor must be 1 to 9, as on a number pad"));
            }
        }
        if let Some(e) = v.get("extra") {
            cue.extra = serde_json::from_value(e.clone()).map_err(|e| bad(&format!("extra is not valid: {e}")))?;
        }
        cue.id = string(v, "id").map_err(|e| bad(&e))?;
        Ok(cue)
    }
}

/// Optional text. A wrong type is an error, never a silent default.
pub fn string(v: &Value, key: &str) -> Result<Option<String>> {
    match &v[key] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        _ => Err(format!("{key} must be text")),
    }
}

/// A note, style sheet, region or comment that sits between cues.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub format: Format,
    /// How many cues come before it.
    pub after: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub format: Format,
    pub language: Option<String>,
    /// The file's own header, kept for writing the same format again.
    pub header: Option<String>,
    pub blocks: Vec<Block>,
    pub cues: Vec<Cue>,
}

impl Track {
    pub fn json(&self) -> Value {
        json!({
            "format": self.format, "language": self.language, "header": self.header, "blocks": self.blocks,
            "cues": self.cues.iter().map(Cue::json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Result<Self> {
        let list = v["cues"].as_array().ok_or("The caption track has no cues list")?;
        let mut cues = list.iter().enumerate().map(|(i, c)| Cue::from_json(c, i + 1)).collect::<Result<Vec<_>>>()?;
        cues.sort_by_key(|c| c.start);
        Ok(Self {
            format: match string(v, "format")? {
                None => Format::Vtt,
                Some(f) => Format::from_name(&f).ok_or("format must be srt, vtt or ass")?,
            },
            language: string(v, "language")?,
            header: string(v, "header")?,
            blocks: match v.get("blocks") {
                None | Some(Value::Null) => Vec::new(),
                Some(b) => serde_json::from_value(b.clone()).map_err(|e| format!("blocks are not valid: {e}"))?,
            },
            cues,
        })
    }
}

/// #rrggbb for the ways colors are written in caption files.
pub fn color(text: &str) -> Option<String> {
    let t = text.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
    if let Some(c) = NAMED.iter().find(|c| c.0 == t) {
        return Some(c.1.into());
    }
    let hex = t.trim_start_matches('#');
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => Some(hex.chars().fold("#".into(), |s, c| format!("{s}{c}{c}"))),
        6 | 8 => Some(format!("#{}", &hex[..6])),
        _ => None,
    }
}

/// The first eight are WebVTT's own color classes.
pub const NAMED: &[(&str, &str)] = &[
    ("white", "#ffffff"), ("lime", "#00ff00"), ("cyan", "#00ffff"), ("red", "#ff0000"),
    ("yellow", "#ffff00"), ("magenta", "#ff00ff"), ("blue", "#0000ff"), ("black", "#000000"),
    ("green", "#008000"), ("orange", "#ffa500"), ("gray", "#808080"), ("grey", "#808080"),
    ("silver", "#c0c0c0"), ("purple", "#800080"), ("pink", "#ffc0cb"), ("aqua", "#00ffff"),
    ("fuchsia", "#ff00ff"), ("maroon", "#800000"), ("navy", "#000080"), ("teal", "#008080"),
    ("olive", "#808000"), ("brown", "#a52a2a"), ("gold", "#ffd700"),
];

/// A language tag such as en, pt-BR or zh-Hant.
pub fn valid_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    parts.next().is_some_and(|p| (2..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphabetic()))
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

#[derive(Debug, Serialize)]
pub struct Loss {
    pub what: &'static str,
    pub cues: usize,
    /// The first caption affected, counted from 1.
    #[serde(skip_serializing_if = "unset")]
    pub first: usize,
}

/// Everything `kept` no longer holds, found by comparing it with the original.
pub fn losses(original: &Track, kept: &Track) -> (Vec<Loss>, i64) {
    let mut found: Vec<Loss> = Vec::new();
    let mut note = |what, first| match found.iter_mut().find(|l| l.what == what) {
        Some(l) => l.cues += 1,
        None => found.push(Loss { what, cues: 1, first }),
    };
    let mut shift = 0;
    if original.cues.len() != kept.cues.len() {
        note("Some captions could not be stored", 0);
    }
    for (n, (a, b)) in original.cues.iter().zip(&kept.cues).enumerate() {
        shift = shift.max((a.start - b.start).abs()).max((a.end - b.end).abs());
        let n = n + 1;
        if a.runs != b.runs {
            if a.text() != b.text() {
                note("Text had to be changed", n);
            }
            let view = |c: &Cue, f: &dyn Fn(&Style) -> Style| {
                let mut out = Cue::default();
                c.runs.iter().filter(|r| r.raw.is_none()).for_each(|r| out.push(&r.text, &f(&r.style)));
                out.runs
            };
            let mut check = |what, f: &dyn Fn(&Style) -> Style| {
                if view(a, f) != view(b, f) {
                    note(what, n)
                }
            };
            check("Bold, italic, underline or strikethrough", &|s| Style {
                bold: s.bold, italic: s.italic, underline: s.underline, strike: s.strike, ..Default::default()
            });
            check("Invisible text, which will now show", &|s| Style { hidden: s.hidden, ..Default::default() });
            check("Text color", &|s| Style { color: s.color.clone(), ..Default::default() });
            check("Font or size", &|s| Style { font: s.font.clone(), size: s.size.clone(), ..Default::default() });
            check("Language of a phrase", &|s| Style { language: s.language.clone(), ..Default::default() });
            check("Speaker name", &|s| Style { speaker: s.speaker.clone(), ..Default::default() });
            check("Style classes", &|s| Style { classes: s.classes.clone(), ..Default::default() });
            let raw = |c: &Cue| c.runs.iter().filter(|r| r.raw.is_some()).map(|r| r.text.clone()).collect::<Vec<_>>();
            if raw(a) != raw(b) {
                note("Effects or markup only the source format has", n);
            }
        }
        let near = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 0.1,
            (a, b) => a == b,
        };
        if a.place.anchor != b.place.anchor || !near(a.place.x, b.place.x) || !near(a.place.y, b.place.y) {
            note("Position on screen", n);
        }
        if a.extra.iter().any(|(k, v)| b.extra.get(k) != Some(v)) {
            note("Settings only the source format has", n);
        }
        // Numbers are only counters, and writing renumbers them.
        if a.id != b.id && a.id.as_ref().is_some_and(|i| i.parse::<u64>().is_err()) {
            note("Caption names", n);
        }
    }
    let whole = |what| Loss { what, cues: original.cues.len(), first: 0 };
    if original.language.is_some() && original.language != kept.language {
        found.push(whole("Track language"));
    }
    // The language line is compared above.
    let header = |t: &Track| {
        let lines = t.header.as_deref().unwrap_or("").lines();
        lines.filter(|l| !l.starts_with("Language:")).collect::<Vec<_>>().join("\n").trim().to_string()
    };
    if !header(original).is_empty() && header(original) != header(kept) {
        found.push(whole("File header, including any named styles"));
    }
    if original.blocks != kept.blocks {
        found.push(whole("Notes, style sheets, regions or comments between captions"));
    }
    (found, shift)
}
