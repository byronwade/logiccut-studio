//! Writing sidecars. Each file is read back and compared, so what a format cannot
//! hold is measured, not assumed.
use crate::{
    ass, markup,
    model::{losses, Format, Loss, Place, Track},
    read, Result,
};
use std::{fmt::Write, path::{Path, PathBuf}};

fn clock(ms: i64, point: char) -> String {
    format!("{:02}:{:02}:{:02}{point}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn settings(place: &Place) -> String {
    let (row, side) = ((place.anchor - 1) / 3, (place.anchor - 1) % 3);
    let side = side as usize;
    let mut out = String::new();
    if let (Some(x), Some(y)) = (place.x, place.y) {
        let _ = write!(out, " line:{y}%,{}", ["end", "center", "start"][row as usize]);
        let _ = write!(out, " position:{x}%,{}", ["line-left", "center", "line-right"][side]);
    } else if row > 0 {
        out += ["", " line:50%,center", " line:0"][row as usize];
    }
    if side != 1 {
        out += [" align:left", "", " align:right"][side];
    }
    out
}

pub fn text(track: &Track, format: Format) -> String {
    let mut out = String::new();
    match format {
        Format::Ass => return ass::write(track),
        Format::Srt => {
            for (n, cue) in track.cues.iter().enumerate() {
                let extra = cue.extra.get("srt").map(|e| format!("  {e}")).unwrap_or_default();
                let body = markup::write_srt(cue, track.format == Format::Srt);
                let _ = write!(out, "{}\n{} --> {}{extra}\n{body}\n\n", n + 1, clock(cue.start, ','), clock(cue.end, ','));
            }
            return out.replace('\n', "\r\n");
        }
        Format::Vtt => {}
    }
    let header = track.header.as_deref().filter(|_| track.format == Format::Vtt).unwrap_or("");
    out += "WEBVTT";
    out += header.trim_end();
    if let Some(l) = track.language.as_deref().filter(|_| !header.contains("\nLanguage:")) {
        let _ = write!(out, "\nLanguage: {l}");
    }
    out += "\n\n";
    let mut blocks = track.blocks.iter().filter(|b| b.format == Format::Vtt).peekable();
    for n in 0..=track.cues.len() {
        while let Some(b) = blocks.next_if(|b| b.after <= n || n == track.cues.len()) {
            out += &b.text;
            out += "\n\n";
        }
        let Some(cue) = track.cues.get(n) else { break };
        if let Some(id) = &cue.id {
            out += &id.replace("-->", "→").replace('\n', " ");
            out.push('\n');
        }
        // Keep the source's own settings unless the caption has been moved since.
        let own = cue.extra.get("vtt").filter(|s| read::place(s) == cue.place).map(|s| format!(" {s}"));
        let place = own.unwrap_or_else(|| settings(&cue.place));
        let _ = write!(out, "{} --> {}{place}\n{}\n\n", clock(cue.start, '.'), clock(cue.end, '.'), markup::write_vtt(cue));
    }
    out
}

pub struct Written {
    pub path: PathBuf,
    pub losses: Vec<Loss>,
    pub shift: i64,
}

pub fn save(track: &Track, format: Format, folder: &Path) -> Result<Written> {
    let text = text(track, format);
    let (mut back, report) = read::parse(&text, Some(format))?;
    // An SRT file carries its language in its name.
    let language = track.language.as_deref().filter(|l| crate::model::valid_language(l));
    if format == Format::Srt {
        back.language = language.map(str::to_string);
    }
    let (losses, shift) = losses(track, &back);
    if back.cues.len() != track.cues.len() || !report.bad.is_empty() {
        return Err(format!("The {} file did not read back correctly, so nothing was saved", format.name().to_uppercase()));
    }
    let name = language.map_or("captions".into(), |l| format!("captions.{l}"));
    let path = folder.join(format!("{name}.{}", format.name()));
    // A job that is run again finds its own file here, which is fine as it is.
    if std::fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(Written { path, losses, shift });
    }
    crate::unused(&path)?;
    let mut file = std::fs::File::create_new(&path).map_err(|e| format!("Cannot save the captions: {e}"))?;
    std::io::Write::write_all(&mut file, text.as_bytes()).map_err(|e| format!("Cannot save the captions: {e}"))?;
    Ok(Written { path, losses, shift })
}
