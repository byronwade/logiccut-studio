//! Burn captions into the picture. Every distinct moment is drawn and measured first,
//! so text that would leave the safe area is caught before the long encode.
use crate::{
    ass,
    fit::{self, Flag, Rules},
    flag, load,
    model::{color, Cue, Format, Place, Run, Style, Track},
    number, round,
    video::{self, Video},
    media_file, ff, unused, Result, Work,
};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, fmt::Write, path::Path};

struct Look {
    font: String,
    size: f64,
    text: String,
    edge: String,
    /// A solid panel behind the words instead of an outline.
    panel: bool,
    outline: f64,
    light: Light,
}

/// How the video stores brightness.
#[derive(Clone, Copy, PartialEq)]
enum Light {
    Normal,
    /// PQ or HLG, and whether its colors are the wide BT.2020 ones.
    Pq(bool),
    Hlg(bool),
}

impl Light {
    fn of(stream: &Value) -> Self {
        let wide = stream["color_primaries"] == "bt2020";
        match stream["color_transfer"].as_str() {
            Some("smpte2084") => Self::Pq(wide),
            Some("arib-std-b67") => Self::Hlg(wide),
            _ => Self::Normal,
        }
    }

    /// The same color as it must be stored in this video. In HDR, full white in the file is a
    /// glaring highlight, so captions are placed at 203 nits, the usual level for graphics.
    fn color(self, hex: &str) -> String {
        let (Self::Pq(wide) | Self::Hlg(wide)) = self else { return hex.into() };
        let [r, g, b] = linear(hex);
        let mix = |m: [f64; 3]| if wide { m[0] * r + m[1] * g + m[2] * b } else { 0. };
        let c = if wide { [mix([0.6274, 0.3293, 0.0433]), mix([0.0691, 0.9195, 0.0114]), mix([0.0164, 0.088, 0.8956])] } else { [r, g, b] };
        c.iter().fold("#".into(), |s, v| {
            let e = if matches!(self, Self::Pq(_)) {
                let p = (v * 203. / 10_000.).powf(0.1593017578125);
                ((0.8359375 + 18.8515625 * p) / (1. + 18.6875 * p)).powf(78.84375)
            } else {
                let e = v * 0.265;
                if e <= 1. / 12. { (3. * e).sqrt() } else { 0.17883277 * (12. * e - 0.28466892).ln() + 0.55991073 }
            };
            format!("{s}{:02x}", (e.clamp(0., 1.) * 255.).round() as u8)
        })
    }
}

/// Red, green and blue as amounts of light.
fn linear(hex: &str) -> [f64; 3] {
    [1, 3, 5].map(|i| {
        let v = hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0) as f64 / 255.;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

fn brightness(hex: &str) -> f64 {
    let [r, g, b] = linear(hex);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Too alike to read one on the other.
fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (brightness(a) + 0.05, brightness(b) + 0.05);
    a.max(b) / a.min(b) < 2.
}

impl Look {
    /// What an outline or panel adds around the letters.
    fn room(&self) -> f64 {
        self.outline + if self.panel { self.size * 0.18 } else { 0. }
    }
}

/// Pixels kept clear on each side.
#[derive(Clone, Copy)]
struct Safe {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

#[derive(Clone, Copy)]
struct Nudge {
    scale: f64,
    x: f64,
    y: f64,
}

fn font_for(language: Option<&str>) -> &'static str {
    // Han characters are drawn differently in each language, so the font must match.
    match language.map(|l| l.split('-').next().unwrap_or("")) {
        Some("ja") => "Yu Gothic UI",
        Some("zh") if language.is_some_and(|l| l.contains("Hant") || l.contains("TW") || l.contains("HK")) => "Microsoft JhengHei",
        Some("zh") => "Microsoft YaHei",
        Some("ko") => "Malgun Gothic",
        _ => "Arial",
    }
}

/// Whether this place only names an edge of the picture, so that captions there at the same
/// time stack up instead of covering each other.
fn stacks(p: &Place) -> bool {
    p.x.is_some() && (p.anchor < 4 && p.y == Some(100.) || p.anchor > 6 && p.y == Some(0.))
}

fn script(video: &Video, look: &Look, safe: Safe, cues: &[(&Cue, (i64, i64), Nudge)], measure: bool) -> String {
    // Measuring draws everything white on black, so outlines and panels count too.
    let shade = |c: &str| if measure { "#ffffff".into() } else { look.light.color(c) };
    let hex = |c: &str| ass::to_ass(&shade(c)).unwrap_or_default().replace("&H", "&H00").trim_end_matches('&').to_string();
    let (text, edge) = (hex(&look.text), hex(&look.edge));
    let (border, width, shadow) = if look.panel { (4, 0., look.size * 0.18) } else { (1, look.outline, 0.) };
    let room = look.room();
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\n{}\n\
         Style: Default,{},{},{text},{text},{edge},{edge},0,0,0,0,100,100,0,0,{border},{width:.1},{shadow:.1},2,{:.0},{:.0},{:.0},-1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        video.width, video.height, ass::STYLE_FORMAT, look.font, look.size,
        (safe.left + room).ceil(), (safe.right + room).ceil(), (safe.bottom + room).ceil(),
    );
    let (w, h) = (video.width as f64, video.height as f64);
    for (cue, (start, end), nudge) in cues {
        let anchor = cue.place.anchor;
        // Zero means the style's own margin.
        let mut margins = [0., 0., if anchor > 6 { (safe.top + room).ceil() } else { 0. }];
        let mut tags = if anchor == 2 { String::new() } else { format!("\\an{anchor}") };
        if let (Some(x), Some(y)) = (cue.place.x, cue.place.y) {
            let x = (x / 100. * w).clamp(safe.left + room, w - safe.right - room) + nudge.x;
            if stacks(&cue.place) {
                let edge = if anchor > 6 { safe.top + room + nudge.y } else { safe.bottom + room - nudge.y };
                let off = 2. * x - w;
                margins = match anchor % 3 {
                    1 => [x, 1., edge],
                    2 => [1. + off.max(0.), 1. - off.min(0.), edge],
                    _ => [1., w - x, edge],
                }.map(|m| m.ceil().max(1.));
            } else {
                let y = (y / 100. * h).clamp(safe.top + room, h - safe.bottom - room) + nudge.y;
                let _ = write!(tags, "\\pos({x:.1},{y:.1})");
            }
        }
        if nudge.scale < 1. {
            let _ = write!(tags, "\\fs{:.1}", look.size * nudge.scale);
        }
        // The look is chosen here, so only emphasis and color come from the captions.
        let (mut runs, mut edge) = (Vec::new(), look.edge.as_str());
        for r in cue.runs.iter().filter(|r| r.raw.is_none()) {
            let s = &r.style;
            let own = s.color.clone().filter(|c| color(c).is_some() && *c != look.text);
            let clash = own.as_ref().is_some_and(|c| alike(c, &look.edge));
            let own = own.filter(|_| !(clash && look.panel)).unwrap_or(look.text.clone());
            let style = Style {
                bold: s.bold, italic: s.italic, underline: s.underline, strike: s.strike, hidden: s.hidden,
                color: Some(shade(&own)).filter(|_| !measure), ..Default::default()
            };
            // Black letters need a light outline, whatever the rest of the captions use.
            let want = match () {
                _ if look.panel || !clash => look.edge.as_str(),
                _ if brightness(&own) < 0.18 => "#ffffff",
                _ => "#000000",
            };
            if want != edge && !measure {
                let tag = format!("{{\\3c{}}}", ass::to_ass(&shade(want)).unwrap_or_default());
                runs.push(Run { text: tag, style: style.clone(), raw: Some(Format::Ass) });
                edge = want;
            }
            runs.push(Run { text: r.text.clone(), style, raw: None });
        }
        let base = Style { color: Some(shade(&look.text)).filter(|_| !measure), ..Default::default() };
        let body = ass::runs(&runs, base, tags);
        let [left, right, edge] = margins;
        let _ = writeln!(out, "Dialogue: 0,{},{},Default,,{left},{right},{edge},,{body}", ass::stamp(*start), ass::stamp(*end));
    }
    out
}

/// Moments between which the set of visible captions does not change.
fn moments(cues: &[Cue]) -> (Vec<(i64, i64)>, Vec<Vec<usize>>) {
    let mut edges: Vec<i64> = cues.iter().flat_map(|c| [c.start, c.end]).collect();
    edges.sort_unstable();
    edges.dedup();
    let at = |t: i64| edges.partition_point(|e| *e < t);
    let mut shown = vec![Vec::new(); edges.len()];
    let spans = cues.iter().enumerate().map(|(n, c)| {
        let (a, b) = (at(c.start), at(c.end));
        shown[a..b].iter_mut().for_each(|s| s.push(n));
        (a as i64, b as i64)
    }).collect();
    (spans, shown)
}

type Bounds = [f64; 4];

/// No font has this name, so it shows what is drawn when a font is missing.
const NO_FONT: &str = "Studio has no such font";

struct Sheet<'a> {
    work: &'a Path,
    video: &'a Video,
    look: &'a Look,
    safe: Safe,
    threads: &'a str,
}

#[derive(Default)]
struct Measured {
    /// Where the pixels of each frame are.
    boxes: Vec<Option<Bounds>>,
    missing: usize,
    /// The font really used, and whether it only stands in for the one asked for.
    font: Option<(String, bool)>,
}

impl Sheet<'_> {
    /// Draw frames as white on black and find their pixels. Each cue covers a range of frames.
    fn measure(&self, cues: &[(&Cue, (i64, i64), Nudge)], count: usize) -> Result<Measured> {
        let slot = |f: i64| (f * 4 - 2).max(0); // one frame each at 25 a second
        let cues: Vec<_> = cues.iter().map(|(c, (a, b), n)| (*c, (slot(*a), slot(*b)), *n)).collect();
        let (w, h) = (self.video.width as f64, self.video.height as f64);
        let mut text = script(self.video, self.look, self.safe, &cues, true);
        // One more frame draws both the font asked for and one that cannot exist.
        let last = count as i64;
        for font in [&self.look.font, NO_FONT] {
            let _ = writeln!(text, "Dialogue: 0,{},{},Default,,0,0,0,,{{\\fn{font}}}x", ass::stamp(slot(last)), ass::stamp(slot(last + 1)));
        }
        std::fs::write(self.work.join("layout.ass"), text).map_err(|e| format!("Cannot save the caption layout: {e}"))?;
        let shrink = (w.max(h) / 1920.).max(1.);
        let log = ff::ffmpeg(|c| {
            c.current_dir(self.work).args(["-threads", self.threads, "-filter_threads", self.threads, "-f", "lavfi"]);
            c.args(["-i", &format!("color=black:s={}x{}:r=25:d={}", (w / shrink).round(), (h / shrink).round(), (count + 1) as f64 / 25.)]);
            c.args(["-vf", "format=gray,ass=layout.ass,bbox", "-f", "null", "-"]);
        })?;
        let mut boxes = vec![None; count];
        for line in log.lines().filter(|l| l.contains("Parsed_bbox")) {
            let get = |key: &str| line.split(key).nth(1)?.split_whitespace().next()?.parse::<f64>().ok();
            if let (Some(n), Some(x1), Some(x2), Some(y1), Some(y2)) = (get(" n:").or_else(|| get("n:")), get("x1:"), get("x2:"), get("y1:"), get("y2:")) {
                if let Some(b) = boxes.get_mut(n as usize) {
                    *b = Some([x1 * shrink, y1 * shrink, (x2 + 1.) * shrink, (y2 + 1.) * shrink]);
                }
            }
        }
        // Only the first choice for a name counts. Later ones fill in single letters.
        let drawn = |name: &str| log.lines().find_map(|l| l.split_once(&format!("fontselect: ({name}, 400, 0) -> "))?.1.split(',').next().map(str::to_string));
        let font = drawn(&self.look.font).map(|f| {
            let same = plain(&f) == plain(&self.look.font);
            let stands_in = !same && drawn(NO_FONT).as_ref() == Some(&f);
            (f, stands_in)
        });
        let missing = log.lines().filter(|l| l.contains("failed to find any fallback") || l.contains("not found in fallback")).count();
        Ok(Measured { boxes, missing, font })
    }
}

/// A font's name without spaces or the endings its file adds, such as ArialMT.
fn plain(font: &str) -> String {
    let name: String = font.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    ["psmt", "mt", "regular"].iter().fold(name, |n, end| n.strip_suffix(end).map(str::to_string).unwrap_or(n))
}

/// The part of the picture captions must stay in, and how far a box may miss it.
struct Area {
    edges: Bounds,
    slack: f64,
    size: (f64, f64),
}

impl Area {
    fn outside(&self, b: &Bounds) -> bool {
        let (a, s) = (self.edges, self.slack);
        b[0] < a[0] - s || b[1] < a[1] - s || b[2] > a[2] + s || b[3] > a[3] + s
    }

    /// How much smaller this box must be to fit, or 1 and more when it only has to move.
    fn fit(&self, b: &Bounds) -> f64 {
        let (a, s, (w, h)) = (self.edges, self.slack, self.size);
        let fit = ((a[2] - a[0]) / (b[2] - b[0])).min((a[3] - a[1]) / (b[3] - b[1]));
        // Text running off both sides is wider than it measures.
        let cut = b[0] <= s && b[2] >= w - s || b[1] <= s && b[3] >= h - s;
        if cut { fit.min(0.6) } else { fit }
    }

    /// Shrink or move one caption. False when neither would help.
    fn correct(&self, nudge: &mut Nudge, b: &Bounds, fit: f64, may_move: bool) -> bool {
        let a = self.edges;
        if fit < 1. {
            nudge.scale = (nudge.scale * fit * 0.985).max(0.2);
        } else if may_move {
            nudge.x += (a[0] - b[0]).max(0.) - (b[2] - a[2]).max(0.);
            nudge.y += (a[1] - b[1]).max(0.) - (b[3] - a[3]).max(0.);
        }
        fit < 1. || may_move
    }
}

pub fn run(output: &Path, config: &Value) -> Result<Value> {
    let source = media_file(&config["video"])?;
    let mut video = video::probe(&source)?;
    let shape = (video.width, video.height);
    (video.width, video.height) = (shape.0 - shape.0 % 2, shape.1 - shape.1 % 2); // H.264 needs even sizes
    let sound: Vec<&str> = video::of(&video.streams, "audio").map(video::codec).collect();
    let portable = sound.iter().all(|a| matches!(*a, "aac" | "mp3" | "ac3" | "eac3" | "alac" | "opus" | "flac"));
    let result = output.join(if portable { "burned.mp4" } else { "burned.mkv" });
    let layout = output.join("burn.ass");
    unused(&result)?;
    unused(&layout)?;
    let (w, h) = (video.width as f64, video.height as f64);
    let tall = h > w;
    let rules = Rules::parse(config, if tall { 24. } else { 42. }, if tall { 3. } else { 2. })?;
    let rules = Rules { retime: flag(config, "retime", false)?, ..rules };
    let mut flags: Vec<Flag> = Vec::new();
    let (mut track, report) = load(config, &rules, output, &mut flags)?;

    // Phone apps cover the edges of a tall picture with their own buttons and text.
    let edges = if tall { [8., 12., 12., 20.] } else { [5.; 4] };
    if !matches!(config["safe_area"], Value::Null | Value::Object(_)) {
        return Err("safe_area must hold left, right, top and bottom as percentages".into());
    }
    let of = |key: &str, n: usize| number(&config["safe_area"], key, edges[n], 0., 40.);
    let safe = Safe { left: of("left", 0)? * w / 100., right: of("right", 1)? * w / 100., top: of("top", 2)? * h / 100., bottom: of("bottom", 3)? * h / 100. };
    let size = number(config, "size_percent", if tall { 3.4 } else { 5.4 }, 1., 20.)? * h / 100.;
    let paint = |key: &str, default: &str| match &config[key] {
        Value::Null => Ok(default.to_string()),
        v => v.as_str().and_then(color).ok_or_else(|| format!("{key} must be a color such as #ffcc00")),
    };
    let look = Look {
        font: match &config["font"] {
            Value::Null => font_for(track.language.as_deref()).into(),
            v => v.as_str().map(str::trim).filter(|f| !f.is_empty() && f.len() < 100 && !f.contains([',', '\n', '\r', '{', '\\'])).ok_or("font must be the name of an installed font")?.into(),
        },
        size: size.round(),
        text: paint("text_color", "#ffffff")?,
        edge: paint("edge_color", "#000000")?,
        panel: flag(config, "panel", false)?,
        outline: (size * 0.055).max(1.5),
        light: video::of(&video.streams, "video").next().map_or(Light::Normal, Light::of),
    };
    if w - safe.left - safe.right <= 2. * look.room() || h - safe.top - safe.bottom <= 2. * look.room() {
        return Err("The safe area leaves no room for captions this large. Make the safe area or the text smaller.".into());
    }
    let threads = (number(config, "threads", 4., 1., 32.)? as i64).to_string();
    let quality = number(config, "quality", 18., 0., 40.)?;

    let changes = fit::fit(&mut track, &rules, &video.grid, Some(video.frames), &mut flags);
    let languages = fit::languages(&track, &mut flags);
    let seen = |c: &Cue| video.grid.nearest(c.start) < video.frames && c.visible();
    let unseen = track.cues.iter().filter(|c| !c.visible() && !c.text().trim().is_empty()).count();
    let numbers: Vec<usize> = (0..track.cues.len()).filter(|n| seen(&track.cues[*n])).collect();
    let cues: Vec<Cue> = numbers.iter().map(|n| track.cues[*n].clone()).collect();
    if cues.is_empty() {
        return Err("None of these captions fall inside the video".into());
    }

    // Measure, shrink or move whatever sticks out, then measure again.
    let (spans, shown) = moments(&cues);
    let mut nudges = vec![Nudge { scale: 1., x: 0., y: 0. }; cues.len()];
    let area = Area { edges: [safe.left, safe.top, w - safe.right, h - safe.bottom], slack: (w.max(h) / 1920.).max(1.), size: (w, h) };
    let mut adjusted = vec![false; cues.len()];
    let work = Work::new(output)?;
    let sheet = Sheet { work: &work.0, video: &video, look: &look, safe, threads: &threads };

    // Captions that share the screen are fitted alone first, so a wide one cannot shrink its neighbor.
    let mut check: Vec<usize> = shown.iter().filter(|s| s.len() > 1).flatten().copied().collect();
    for _ in 1..=8 {
        check.sort_unstable();
        check.dedup();
        if check.is_empty() {
            break;
        }
        let list: Vec<_> = check.iter().enumerate().map(|(i, n)| (&cues[*n], (i as i64, i as i64 + 1), nudges[*n])).collect();
        let found = sheet.measure(&list, check.len())?.boxes;
        check = check.into_iter().zip(found).filter_map(|(n, b)| {
            let b = b.filter(|b| area.outside(b))?;
            adjusted[n] |= area.correct(&mut nudges[n], &b, area.fit(&b), cues[n].place.x.is_some());
            adjusted[n].then_some(n)
        }).collect();
    }

    let mut boxes = vec![None; shown.len()];
    let (mut missing, mut font) = (0, None);
    let mut check: Vec<usize> = (0..shown.len()).filter(|m| !shown[*m].is_empty()).collect();
    for pass in 1..=8 {
        // Lay out only the moments still in question.
        let at = |m: i64| check.partition_point(|c| (*c as i64) < m) as i64;
        let list: Vec<_> = spans.iter().enumerate().map(|(n, (a, b))| (&cues[n], (at(*a), at(*b)), nudges[n])).filter(|c| c.1 .1 > c.1 .0).collect();
        let found = sheet.measure(&list, check.len())?;
        if pass == 1 {
            (missing, font) = (found.missing, found.font);
        }
        // A caption may be on screen through many moments, but is corrected once, for the worst.
        let mut worst: BTreeMap<usize, (f64, Bounds)> = BTreeMap::new();
        for (m, b) in check.iter().zip(found.boxes) {
            boxes[*m] = b;
            let Some(b) = b.filter(|b| area.outside(b)) else { continue };
            let fit = area.fit(&b);
            for n in &shown[*m] {
                let w = worst.entry(*n).or_insert((fit, b));
                if fit < w.0 {
                    *w = (fit, b);
                }
            }
        }
        let mut again = Vec::new();
        for (n, (fit, b)) in worst {
            let (from, to) = (spans[n].0 as usize, spans[n].1 as usize);
            let alone = shown[from..to].iter().all(|s| s.len() == 1);
            if area.correct(&mut nudges[n], &b, fit, alone && cues[n].place.x.is_some()) {
                adjusted[n] = true;
                again.extend(from..to);
            }
        }
        again.sort_unstable();
        again.dedup();
        if again.is_empty() {
            break;
        }
        check = again;
    }
    let mut stray = 0;
    for (n, cue) in cues.iter().enumerate() {
        let mut report = |problem, detail: &str| flags.push(Flag { cue: numbers[n] + 1, start: cue.start as f64 / 1000., problem, detail: detail.into() });
        if boxes[spans[n].0 as usize].is_none() {
            report("blank", "Nothing visible is drawn for this caption");
        }
        let own = spans[n].0 as usize..spans[n].1 as usize;
        if boxes[own].iter().flatten().any(|b| area.outside(b)) {
            stray += 1;
            report("outside", "Part of this caption is outside the safe area");
        } else if adjusted[n] {
            report("adjusted", "It did not fit the safe area, so it was made smaller or moved");
        }
    }
    // Captions pinned to the very same point cannot make way for each other.
    let mut covered = BTreeSet::new();
    for set in shown.iter().filter(|s| s.len() > 1) {
        let mut taken: BTreeMap<_, usize> = BTreeMap::new();
        for n in set.iter().filter(|n| cues[**n].place.x.is_some() && !stacks(&cues[**n].place)) {
            let p = &cues[*n].place;
            let point = (p.anchor, p.x.map(f64::to_bits), p.y.map(f64::to_bits));
            let first = *taken.entry(point).or_insert(*n);
            if cues[first].text() != cues[*n].text() && covered.insert(*n) {
                let detail = format!("It is drawn on top of caption {}, because both are set to the same position at the same time", numbers[first] + 1);
                flags.push(Flag { cue: numbers[*n] + 1, start: cues[*n].start as f64 / 1000., problem: "covered", detail });
            }
        }
    }
    if unseen > 0 {
        flags.push(Flag { cue: 0, start: 0., problem: "hidden", detail: format!("{unseen} captions are fully see-through in the file, so they were not drawn") });
    }
    let (drawn, stands_in) = font.unwrap_or((look.font.clone(), false));
    if stands_in {
        flags.push(Flag { cue: 0, start: 0., problem: "font", detail: format!("The font \"{}\" is not installed, so {drawn} was used instead", look.font) });
    }
    if missing > 0 {
        flags.push(Flag { cue: 0, start: 0., problem: "font", detail: format!("{missing} characters have no installed font and will show as boxes") });
    }

    let k = video.grid.stretch();
    let times: Vec<_> = cues.iter().map(|c| {
        let at = |ms: i64| video.grid.between(video.grid.nearest(ms));
        (at(c.start), at(c.end))
    }).collect();
    let list: Vec<_> = cues.iter().zip(times).zip(&nudges).map(|((c, t), n)| (c, t, *n)).collect();
    std::fs::write(work.0.join("burn.ass"), script(&video, &look, safe, &list, false)).map_err(|e| format!("Cannot save the captions: {e}"))?;
    let mut filter = if k > 1 { format!("setpts=PTS*{k},ass=burn.ass,setpts=PTS/{k}") } else { "ass=burn.ass".into() };
    let odd = shape != (video.width, video.height);
    if odd {
        filter = format!("crop={w}:{h}:0:0,{filter}");
    }
    ff::ffmpeg(|c| {
        // A fixed name in the work folder keeps every user path out of the filter text.
        c.current_dir(&work.0).args(["-threads", &threads, "-filter_threads", &threads]);
        ff::input(c, &source);
        c.args(["-map", "0:V:0", "-map", "0:a?", "-vf", &filter, "-fps_mode", "passthrough", "-enc_time_base", "demux"]);
        c.args(["-c:v", "libx264", "-preset", "medium", "-crf", &quality.to_string(), "-threads", &threads, "-c:a", "copy"]);
        if portable {
            c.args(["-movflags", "+faststart"]);
        }
        c.args(["-f", if portable { "mp4" } else { "matroska" }, "video"]);
    })?;
    let kept = video::count(&work.0.join("video"))?;
    if let Some(what) = video.cut(kept) {
        let lost = cues.iter().filter(|c| video.grid.nearest(c.start) >= kept).count();
        let lost = if lost > 0 { format!(" {lost} captions after that point are not in the finished file.") } else { String::new() };
        flags.push(Flag { cue: 0, start: 0., problem: "incomplete", detail: what + &lost });
    }
    work.finish("video", &result)?;
    work.finish("burn.ass", &layout)?;
    // The first and last frame each caption is on, which an editor can check by eye.
    let frames: Vec<Value> = cues.iter().zip(&numbers).filter(|(c, _)| video.grid.nearest(c.start) < kept).map(|(c, n)| {
        json!({ "cue": n + 1, "first": video.grid.nearest(c.start), "last": (video.grid.nearest(c.end) - 1).min(kept - 1) })
    }).collect();
    let mut bounds = [f64::MAX, f64::MAX, 0f64, 0f64];
    for b in boxes.iter().flatten() {
        bounds = [bounds[0].min(b[0]), bounds[1].min(b[1]), bounds[2].max(b[2]), bounds[3].max(b[3])];
    }
    let mut result = json!({
        "preset": "captions-burn", "source": source, "output": result,
        "video": { "width": video.width, "height": video.height, "fps": round(video.grid.fps()), "frames": kept, "variable_rate": video.grid.varies(), "square_pixels": video.square },
        "font": if stands_in { &drawn } else { &look.font }, "size": look.size,
        "safe_area": { "left": round(area.edges[0]), "top": round(area.edges[1]), "right": round(area.edges[2]), "bottom": round(area.edges[3]), "drawn": bounds.map(round), "outside": stray },
        "changes": changes, "language": languages, "frames": frames, "flags": flags, "report": report,
        "ignored": ignored(&track, &video.streams),
    });
    let mut notes = Vec::new();
    if !video.square {
        notes.push("This video has stretched pixels, so letters will look slightly wide or narrow.".to_string());
    }
    if odd {
        notes.push(format!("The picture is {} by {}, but finished video needs even sizes, so one line of pixels was trimmed to make it {w} by {h}.", shape.0, shape.1));
    }
    if look.light != Light::Normal {
        notes.push("This is an HDR video. Caption white is set to 203 nits, the usual level for graphics.".into());
    }
    if !notes.is_empty() {
        result["note"] = notes.join(" ").into();
    }
    Ok(result)
}

/// Burned captions use one clear look, and the new file holds one picture and its sound.
/// Say what the sources had beyond that.
fn ignored(track: &Track, streams: &[Value]) -> Vec<&'static str> {
    let any = |f: &dyn Fn(&Cue) -> bool| track.cues.iter().any(f);
    let mut out = Vec::new();
    if any(&|c| c.runs.iter().any(|r| r.raw.is_some())) {
        out.push("Effects, karaoke timing and other format-only markup");
    }
    if any(&|c| c.runs.iter().any(|r| r.style.font.is_some() || r.style.size.is_some())) || track.format == Format::Ass {
        out.push("Fonts and sizes in the caption file");
    }
    if track.format == Format::Ass {
        out.push("Outline colors, shadows and half see-through text in the caption file");
    }
    if any(&|c| c.runs.iter().any(|r| r.style.speaker.is_some())) {
        out.push("Speaker names");
    }
    if any(&|c| c.extra.get("vtt").is_some_and(|s| s.contains("vertical:") || s.contains("region:") || s.contains("size:"))) {
        out.push("Vertical text, regions and box widths");
    }
    if track.blocks.iter().any(|b| b.text.starts_with("STYLE")) || any(&|c| c.runs.iter().any(|r| !r.style.classes.is_empty())) {
        out.push("Style sheets and style classes");
    }
    if video::of(streams, "subtitle").next().is_some() {
        out.push("Caption tracks already in the video");
    }
    if video::of(streams, "video").count() > 1 {
        out.push("Every video track after the first");
    }
    if streams.iter().any(|s| s["disposition"]["attached_pic"] == 1) {
        out.push("The cover picture");
    }
    if video::data(streams) > 0 {
        out.push("Timecode and other data tracks");
    }
    out
}
