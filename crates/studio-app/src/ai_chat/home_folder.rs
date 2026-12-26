//! A Windows home folder has the person's name, and the address of a shared
//! folder can have the name of this PC. The page takes folders out of what it
//! says about the project, but not out of the person's own words. This is the
//! last lock, for every text of a message to ChatGPT.
use serde_json::Value;
use std::path::{Path, PathBuf};

struct Homes {
    /// Folders that hold home folders.
    above: Vec<String>,
    /// The name of this person's own one, and its short form.
    own: [String; 2],
    pc: String,
}
impl Homes {
    fn here() -> Self {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
        let short = short(&home).map(|p| name(p.file_name())).unwrap_or_default();
        Self::of(home, &short, &std::env::var("COMPUTERNAME").unwrap_or_default())
    }
    fn of(home: PathBuf, short: &str, pc: &str) -> Self {
        // Windows can keep them in another place, such as D:\Profiles.
        let above = name(home.parent().and_then(Path::file_name));
        Self {
            above: vec!["users".into(), "documents and settings".into(), above],
            own: [name(home.file_name()), short.into()],
            pc: pc.into(),
        }
    }
    /// "C:\Users\Name\Videos\a.mp4" becomes "~\Videos\a.mp4", and
    /// "\\NAME\Videos" becomes "\\PC\Videos". Everything else stays as it is.
    fn hide(&self, text: &str) -> String {
        let (mut out, mut done) = (String::with_capacity(text.len()), 0);
        for (at, _) in text.char_indices() {
            if at < done {
                continue;
            }
            let (before, rest) = (&text[done..at], &text[at..]);
            let home = self.home(before, rest).map(|(start, n)| (start, n, "~"));
            let found = home.or_else(|| Some((before.len(), self.shared(before, rest)?, "PC")));
            if let Some((start, n, word)) = found {
                out += &before[..start];
                out += word;
                done = at + n;
            }
        }
        out + &text[done..]
    }
    /// Where the path starts in the text before, and how much follows up to the
    /// end of the person's name.
    fn home(&self, before: &str, rest: &str) -> Option<(usize, usize)> {
        self.above.iter().find_map(|above| {
            let folder = spelled(rest, above)?;
            let at = folder + leading_bars(&rest[folder..]);
            let mut names = self.own.iter().filter_map(|own| spelled(&rest[at..], own));
            let end = at + names.find(|n| ends(&rest[at + n..], "._-~"))?;
            Some((path_start(before, &rest[folder..at])?, end))
        })
    }
    /// How long the name of this PC is, where it is the address of a shared folder.
    fn shared(&self, before: &str, rest: &str) -> Option<usize> {
        let n = spelled(rest, &self.pc)?;
        let head = before_bars(before);
        let bars = before[head.len()..].matches(['\\', '/', '%']).count();
        // Two of them inside a path are one that was written twice.
        let first = !head.ends_with(|c: char| c == ':' || c.is_ascii_alphanumeric());
        let last = |word: &str| {
            let end = head.len().checked_sub(word.len()).and_then(|at| head.get(at..));
            end.is_some_and(|end| end.eq_ignore_ascii_case(word))
        };
        let address = bars >= 2 && (first || last("file:")) || bars == 1 && last(r"\UNC");
        (address && ends(&rest[n..], "_-")).then_some(n)
    }
}
fn name(part: Option<&std::ffi::OsStr>) -> String {
    part.and_then(|n| n.to_str()).unwrap_or("").to_owned()
}
/// Windows can have a second name for a folder, such as "ANNALE~1".
#[cfg(windows)]
fn short(path: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut out = [0u16; 1024];
    // SAFETY: `wide` ends with a zero, and `out` is as long as it says.
    let n = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(wide.as_ptr(), out.as_mut_ptr(), out.len() as u32)
    } as usize;
    (n > 0 && n < out.len()).then(|| std::ffi::OsString::from_wide(&out[..n]).into())
}
#[cfg(not(windows))]
fn short(_: &Path) -> Option<PathBuf> {
    None
}
/// The first letter and its length. In an address it can be "%20" or "%C3%B6".
fn letter(text: &str) -> Option<(char, usize)> {
    let first = text.chars().next()?;
    let coded = |n: usize| {
        let code = text.get(n * 3..n * 3 + 3)?.strip_prefix('%')?;
        code.bytes().all(|b| b.is_ascii_hexdigit()).then(|| u8::from_str_radix(code, 16).ok())?
    };
    if first == '%' {
        let bytes: Vec<u8> = (0..4).map_while(coded).collect();
        for n in 1..=bytes.len() {
            if let Some(c) = std::str::from_utf8(&bytes[..n]).ok().and_then(|s| s.chars().next()) {
                return Some((c, n * 3));
            }
        }
    }
    Some((first, first.len_utf8()))
}
/// How long `name` is at the start of the text, in small or capital letters.
fn spelled(text: &str, name: &str) -> Option<usize> {
    let mut at = 0;
    for want in name.chars() {
        let (c, n) = letter(&text[at..])?;
        if c != want && !c.to_lowercase().eq(want.to_lowercase()) {
            return None;
        }
        at += n;
    }
    (at > 0).then_some(at)
}
/// Whether a name ends here. After one of `signs` it can go on: "Name.OFFICE" is
/// another folder, but "Name." is the end of a sentence.
fn ends(mut text: &str, signs: &str) -> bool {
    while let Some((c, n)) = letter(text) {
        if c.is_alphanumeric() {
            return false;
        }
        if !signs.contains(c) {
            break;
        }
        text = &text[n..];
    }
    true
}
/// A path has "\" or "/" between its folders, more of them inside JSON, and
/// "%5C" or "%2F" in an address.
fn leading_bars(text: &str) -> usize {
    let mut at = 0;
    while let Some(('\\' | '/', n)) = letter(&text[at..]) {
        at += n;
    }
    at
}
fn before_bars(mut text: &str) -> &str {
    loop {
        let last = text.len().checked_sub(3).and_then(|at| text.get(at..)).unwrap_or("");
        let bar = if text.ends_with(['\\', '/']) {
            1
        } else if ["%5c", "%2f"].iter().any(|c| last.eq_ignore_ascii_case(c)) {
            3
        } else {
            return text;
        };
        text = &text[..text.len() - bar];
    }
}
/// Where the path starts in the text before "Users", if that is a path.
fn path_start(before: &str, after: &str) -> Option<usize> {
    if after.is_empty() {
        return None;
    }
    let head = before_bars(before);
    let bars = &before[head.len()..];
    // With a drive: "C:", or "C%3A" in an address.
    let drive = head.strip_suffix(':').or_else(|| {
        let at = head.len().checked_sub(3)?;
        head.get(at..).filter(|end| end.eq_ignore_ascii_case("%3a")).map(|_| &head[..at])
    });
    if let Some(letter) = drive.filter(|_| !bars.is_empty()).and_then(|d| d.char_indices().next_back()) {
        let first = &head[..letter.0];
        let alone = before_bars(first) != first || !first.ends_with(char::is_alphanumeric);
        if letter.1.is_ascii_alphabetic() && alone {
            return Some(letter.0);
        }
    }
    // Part of a longer word, such as "superusers".
    if bars.is_empty() && head.ends_with(char::is_alphanumeric) {
        return None;
    }
    // Only Windows has these, so "example.com/users/anna" stays an address.
    let windows = |bars: &str| bars.contains(['\\', '%']);
    let word = head.rsplit(|c: char| c.is_whitespace() || "\"'`<>()[]{}=,;".contains(c)).next().unwrap_or("");
    let drive = word.strip_prefix("/mnt").unwrap_or(word).strip_prefix('/');
    let from_root = !bars.is_empty() && (word.is_empty() || drive.is_some_and(|d| d.len() == 1));
    (windows(bars) || windows(after) || from_root).then_some(before.len())
}
pub(super) fn hidden(text: &str) -> String {
    Homes::here().hide(text)
}
/// The same for everything in it.
pub(super) fn hidden_in(value: &Value) -> Value {
    fn walk(homes: &Homes, value: &Value) -> Value {
        match value {
            Value::String(s) => Value::String(homes.hide(s)),
            Value::Array(a) => a.iter().map(|v| walk(homes, v)).collect(),
            Value::Object(o) => o.iter().map(|(k, v)| (homes.hide(k), walk(homes, v))).collect(),
            v => v.clone(),
        }
    }
    walk(&Homes::here(), value)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn anna() -> Homes {
        Homes::of("C:\\Users\\Anna Lee".into(), "ANNALE~1", "ANNA-PC")
    }
    #[test]
    fn the_own_home_folder_loses_its_name() {
        for (from, to) in [
            (r"Use C:\Users\Anna Lee\Videos\clip.mp4 now", r"Use ~\Videos\clip.mp4 now"),
            (r"c:/users/anna lee/Videos/clip.mp4", r"~/Videos/clip.mp4"),
            (r"C:\\Users//ANNA LEE\/x", r"~\/x"),
            (r#"{"file":"C:\\Users\\Anna Lee\\x"}"#, r#"{"file":"~\\x"}"#),
            (r#"{"file":"C:\\Users\\Anna Lee\"}"#, r#"{"file":"~\"}"#),
            ("(C:\\Users\\Anna Lee)\n'C:\\Users\\Anna Lee'\nC:\\Users\\Anna Lee\n", "(~)\n'~'\n~\n"),
            (r"C:\Users\Anna Lee and D:\Films", r"~ and D:\Films"),
            (r"C:\Users\Anna Lee and/or the desktop", r"~ and/or the desktop"),
            (r"\\?\C:\Users\Anna Lee", r"\\?\~"),
            (r"\\.\C:\Users\Anna Lee\x", r"\\.\~\x"),
            (r"\\NAS\C$\Users\Anna Lee\x", r"\\NAS\C$\~\x"),
            (r"Users\Anna Lee\x", r"~\x"),
            ("file:///C:/Users/Anna%20Lee/x.mp4", "file:///~/x.mp4"),
            ("file%3A%2F%2F%2FC%3A%5CUsers%5CAnna%20Lee%5Cx", "file%3A%2F%2F%2F~%5Cx"),
            (r"C:%5CUsers%5CAnna Lee%5Cx", r"~%5Cx"),
            ("(/mnt/c/Users/Anna Lee/x)", "(/mnt/c/~/x)"),
            ("/c/users/Anna Lee/x", "/c/~/x"),
            (r"E:\Users\ANNALE~1\b and e:/users/annale~1", r"~\b and ~"),
            (r"C:\Documents and Settings\Anna Lee\x", r"~\x"),
            (r"C:/Documents%20and%20Settings/Anna%20Lee/x", r"~/x"),
            // At the end of a sentence, and two in one text.
            (r"It is in C:\Users\Anna Lee.", r"It is in ~."),
            (r"It is in C:\Users\Anna Lee. Use 50/50.", r"It is in ~. Use 50/50."),
            (r"C:\Users\Anna Lee- no", r"~- no"),
            (r"C:\Users\Anna Lee's clips", r"~'s clips"),
            (r"C:\Users\Anna Lee\a C:\Users\Anna Lee\b", r"~\a ~\b"),
        ] {
            assert_eq!(anna().hide(from), to, "{from}");
        }
        // Home folders that were moved, and a name with other letters.
        let of = |home: &str| Homes::of(home.into(), "", "");
        assert_eq!(of(r"D:\Profiles\Bob").hide(r"D:\Profiles\Bob\x and C:\Users\Bob\x"), r"~\x and ~\x");
        assert_eq!(of(r"D:\Users2\Bob").hide(r"D:\Users2\Bob\x"), r"~\x");
        for from in [r"In C:\USERS\BJÖRN ÖST now", "In C:/Users/Bj%C3%B6rn%20%c3%96st now"] {
            assert_eq!(of(r"C:\Users\Björn Öst").hide(from), "In ~ now");
        }
    }
    #[test]
    fn other_words_after_users_stay_as_they_are() {
        let bob = Homes::of(r"C:\Users\bob".into(), "bob", "BOB-PC");
        for same in [
            "GET /users/42/posts",
            "Add a text that says /users/login",
            r"App\Models\Users\Admin",
            r"Total users\nActive users\nNew",
            r"C:\Users\Public\Videos\a.mp4",
            r"C:\Users\bobby\Videos\a.mp4",
            r"C:\Users\bob.OFFICE\x and C:\Users\bob-old\x",
            r"C:\Users\Eve and/or the desktop",
            r"D:\Users\Björn Öst\a; E:\Users\EVELEE~1\b",
            "https://example.com/users/bob/picture.png",
            r"D:\Films\Users guide\x.mp4",
            r"C:\Users\",
            r"C:\Users",
            "50/50 for users/viewers",
            r"superusers\bob",
            "Add a box with my name bob",
            "100%zz %5 % Żółć über 日本語 \u{2060}$",
            "",
        ] {
            assert_eq!(bob.hide(same), same);
        }
        // Without a home folder nobody's name is known.
        assert_eq!(Homes::of(PathBuf::new(), "", "").hide(r"C:\Users\Bob\x \\\\x"), r"C:\Users\Bob\x \\\\x");
    }
    #[test]
    fn a_shared_folder_loses_the_name_of_this_pc_only() {
        for (from, to) in [
            (r"Use \\ANNA-PC\Videos\x", r"Use \\PC\Videos\x"),
            (r"\\anna-pc\Users\Anna Lee\x", r"\\PC\~\x"),
            (r"\\ANNA-PC\C$\Users\Anna Lee\x", r"\\PC\C$\~\x"),
            (r#"{"file":"\\\\ANNA-PC\\Videos"}"#, r#"{"file":"\\\\PC\\Videos"}"#),
            ("(//ANNA-PC/Videos) file://anna-pc/x", "(//PC/Videos) file://PC/x"),
            (r"%5C%5CANNA-PC%5Cx", r"%5C%5CPC%5Cx"),
            (r"\\?\UNC\ANNA-PC\x", r"\\?\UNC\PC\x"),
            (r"It is on \\ANNA-PC. \\ANNA-PC.local\x", r"It is on \\PC. \\PC.local\x"),
            // Letters that take more than one byte, and no space before the address.
            (r"場所は\\ANNA-PC\x", r"場所は\\PC\x"),
        ] {
            assert_eq!(anna().hide(from), to, "{from}");
        }
        for same in [
            r"\\ANNA-PC2\x \\ANNA-PC-2\x \\ANNA-PC_2\x",
            r"\\NAS\Videos\x",
            r"C:\\ANNA-PC\\x",
            r"Films\\ANNA-PC\\x",
            r"D:\ANNA-PC\x",
            r"日本\ANNA-PC\x",
            r"é\ANNA-PC\x",
            "https://anna-pc/x",
            "My PC is ANNA-PC",
        ] {
            assert_eq!(anna().hide(same), same);
        }
    }
}
