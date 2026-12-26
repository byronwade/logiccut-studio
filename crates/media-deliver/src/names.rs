//! File names that every system accepts, and versions that never collide.
use crate::Result;
use std::path::Path;

pub const LAST: u32 = 9999;
const RESERVED: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];

/// One safe file name part: no reserved characters, device names, or trailing dots and spaces.
pub fn safe(text: &str) -> String {
    let swapped: String = text
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        // Direction marks can make a name look like something else.
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        .collect();
    let name = swapped.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or("").trim().to_lowercase();
    let port = ["com", "lpt"].iter().any(|p| {
        stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)))
    });
    if port || RESERVED.contains(&stem.as_str()) { format!("_{name}") } else { name.to_owned() }
}

/// At most `limit` UTF-16 units, which is what Windows counts.
pub fn shorten(text: &str, limit: usize) -> &str {
    let mut used = 0;
    let end = text.char_indices().find(|(_, c)| { used += c.len_utf16(); used > limit }).map_or(text.len(), |(i, _)| i);
    text[..end].trim_end_matches(['.', ' '])
}

pub struct Template(String);

const TOKENS: &[&str] = &["title", "target", "language", "size", "version"];

impl Template {
    pub fn new(text: &str) -> Result<Template> {
        let mut rest = text;
        while let Some(i) = rest.find(['{', '}']) {
            let end = rest[i..].find('}').filter(|_| rest[i..].starts_with('{'));
            let token = end.map(|e| &rest[i + 1..i + e]).unwrap_or("");
            if !TOKENS.contains(&token) {
                return Err("Use {title}, {target}, {language}, {size} and {version} in file names".into());
            }
            rest = &rest[i + token.len() + 2..];
        }
        if text.contains(['/', '\\']) {
            return Err("A file name cannot contain folders. Set the destination instead.".into());
        }
        if text.matches("{version}").count() > 1 {
            return Err("Use {version} once in a file name".into());
        }
        // Without a version, a second delivery would have nowhere to go.
        Ok(Template(if text.contains("{version}") { text.into() } else { format!("{text}_v{{version}}") }))
    }

    /// The name around its version number, as (before, after).
    pub fn around(&self, title: &str, target: &str, language: &str, size: &str) -> (String, String) {
        let mark = "\u{1}";
        // An empty part takes its separator with it.
        let mut name = self.0.replace("{version}", mark);
        for (token, value) in [("{title}", title), ("{target}", target), ("{language}", language), ("{size}", size)] {
            if value.is_empty() {
                for s in ['_', '-', ' ', '.'] {
                    name = name.replace(&format!("{s}{token}"), "");
                }
            }
            name = name.replace(token, value);
        }
        let (a, b) = name.split_once(mark).unwrap();
        let joined = safe(&format!("{a}\u{e000}{b}"));
        let (a, b) = joined.split_once('\u{e000}').unwrap();
        (a.to_owned(), b.to_owned())
    }
}

pub fn numbered(around: &(String, String), version: u32) -> String {
    format!("{}{version:02}{}", around.0, around.1)
}

/// The highest version already used by any of these names, whatever the file type or letter case.
pub fn latest(folder: &Path, names: &[(String, String)]) -> std::io::Result<u32> {
    let names: Vec<_> = names.iter().map(|(a, b)| (a.to_lowercase(), b.to_lowercase())).collect();
    let mut top = 0;
    for entry in std::fs::read_dir(folder)? {
        let found = entry?.file_name().to_string_lossy().to_lowercase();
        for (before, after) in &names {
            let Some(rest) = found.strip_prefix(before.as_str()) else { continue };
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let tail = &rest[digits..];
            if tail.strip_prefix(after.as_str()).is_some_and(|t| t.is_empty() || t.starts_with(['.', '-'])) {
                // Longer numbers are not ours. Ours stop at 9999.
                top = top.max(rest[..digits].parse().ok().filter(|n| *n <= LAST).unwrap_or(0));
            }
        }
    }
    Ok(top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_everywhere() {
        for (raw, want) in [
            ("My: film / cut?", "My film cut"), ("CON", "_CON"), ("con.txt", "_con.txt"), ("Lpt1", "_Lpt1"), ("com¹", "_com¹"),
            ("Console", "Console"), ("end... ", "end"), ("..\\..\\up", "up"), ("日本語 é", "日本語 é"), ("a\u{202e}4pm", "a4pm"), ("\n", ""),
        ] {
            assert_eq!(safe(raw), want, "{raw:?}");
        }
        assert_eq!(shorten("ab😀cd", 3), "ab");
        assert_eq!(shorten("ab cd", 3), "ab");
    }

    #[test]
    fn templates_drop_empty_parts_and_always_have_a_version() {
        let t = Template::new("{title}_{target}_{language}").unwrap();
        assert_eq!(numbered(&t.around("Film", "square", "", ""), 3), "Film_square_v03");
        assert_eq!(numbered(&t.around("Film", "square", "es", ""), 12), "Film_square_es_v12");
        let t = Template::new("v{version} {title}").unwrap();
        assert_eq!(numbered(&t.around("Film", "", "", ""), 1), "v01 Film");
        for bad in ["{titel}", "{title", "title}", "a/{title}", "{version}{version}"] {
            assert!(Template::new(bad).is_err(), "{bad}");
        }
    }
}
