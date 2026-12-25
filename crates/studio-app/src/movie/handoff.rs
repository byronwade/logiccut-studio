//! The few things a tool job borrows from the movie service: a source file the
//! person already linked, a finished export, and the Save dialog. The page only
//! ever sends a ticket or a job ID. Paths come from here.
use super::*;

/// One source file, held to the exact file that was chosen.
#[derive(Clone, Debug)]
pub(crate) struct Source(InputStamp);
impl Source {
    pub(crate) fn path(&self) -> &Path {
        &self.0.path
    }
    /// Still the same file, byte count, time and place on the disk.
    pub(crate) fn verify(&self) -> StudioResult<()> {
        self.0.verify()
    }
    /// What it takes to find and recognize this file after a restart.
    pub(crate) fn asset(&self) -> StudioResult<Value> {
        let modified = self
            .0
            .modified
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| RELINK_SOURCE)?;
        Ok(json!({
            "grant": crate::phase6::protect(&grant(self.0.path.to_str().ok_or(RELINK_SOURCE)?))?,
            "size": self.0.size, "modified": modified.as_nanos().to_string(),
        }))
    }
}

/// Media is named by the ticket Studio issued when the person linked the file.
/// A path beside it is ignored, and a ticket from another vault entry is refused.
pub(crate) fn linked(asset: &Value) -> StudioResult<Source> {
    let ticket = asset["grant"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= 16384)
        .ok_or("Relink this file in the media library first.")?;
    let saved = crate::phase6::unprotect(ticket)
        .map_err(|_| "Relink this file in the media library first.")?;
    let name = saved
        .strip_prefix(&grant(""))
        .ok_or("Relink this file in the media library first.")?;
    let (raw, _) = check_path(name, false)?;
    let stamp = InputStamp::read(Path::new(&raw))?;
    if !stamp.matches(asset) {
        return Err("This file changed since it was linked. Relink it in the media library.".into());
    }
    a_recording(&stamp.path)?;
    Ok(Source(stamp))
}

/// Some "media" is only a list that names other files, and FFmpeg follows it
/// whatever the file is called. A real recording is not text at its start.
fn a_recording(path: &Path) -> StudioResult<()> {
    let mut start = Vec::new();
    File::open(path).and_then(|f| f.take(256).read_to_end(&mut start)).map_err(|_| RELINK_SOURCE)?;
    let text = start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&start).trim_ascii_start();
    let named = ["ffconcat", "#extm3u", "<", "v=0"].iter()
        .any(|n| text.get(..n.len()).is_some_and(|t| t.eq_ignore_ascii_case(n.as_bytes())));
    let words = !text.is_empty() && text.iter().take(64).all(|b| b.is_ascii_graphic() || b.is_ascii_whitespace());
    if named || words {
        return Err("This file is text, not a recording. Choose the video or sound itself.".into());
    }
    Ok(())
}

/// A finished export of the project on screen, with what Studio knows about it.
pub(crate) fn export(root: &Path, id: &str, origin: &exports::Origin) -> StudioResult<(Source, exports::Made)> {
    let (file, made) = exports::find(root, id, origin)?;
    let (raw, _) = check_path(&display_path(&file.canonicalize().map_err(|_| "This export has moved.")?)?, false)?;
    let stamp = InputStamp::read(Path::new(&raw))?;
    a_recording(&stamp.path)?;
    Ok((Source(stamp), made))
}

/// Copy a finished version and read the copy back. A copy that is not the file
/// that was checked is removed, so nobody posts a damaged one.
pub(crate) fn copy_checked(file: &Path, target: &Path, sha256: Option<&str>) -> StudioResult<()> {
    export_copy(file, target)?;
    let Some(want) = sha256 else { return Ok(()) };
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let same = File::open(target).and_then(|mut f| std::io::copy(&mut f, &mut hash))
        .is_ok_and(|_| format!("{:x}", hash.finalize()) == want.to_ascii_lowercase());
    if !same {
        let _ = fs::remove_file(target);
        return Err(DAMAGED.into());
    }
    Ok(())
}
pub(crate) const DAMAGED: &str = "This version is damaged. Make it again.";

/// Ask where to put a copy. An existing file is never replaced.
pub(crate) fn save_copy(owner: usize, file: &Path, sha256: Option<&str>) -> StudioResult<Value> {
    #[cfg(windows)]
    {
        let Some(target) = picker::dialog(owner, Some(file))?.into_iter().next() else {
            return Ok(json!({"saved":false}));
        };
        copy_checked(file, &target, sha256)?;
        Ok(json!({"saved":true}))
    }
    #[cfg(not(windows))]
    {
        let _ = (owner, file, sha256);
        Err("Saving a copy needs the Windows app.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_list_that_points_at_other_files_is_not_a_recording() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("concat.mp4");
        let says = |bytes: &[u8]| { fs::write(&file, bytes).unwrap(); a_recording(&file).is_ok() };
        for list in [
            &b"ffconcat version 1.0\nfile private.mp4\n"[..], b"\xEF\xBB\xBFffconcat version 1.0\nfile private.mp4", b"\r\n  ffconcat version 1.0\nfile a.mp4",
            b"#EXTM3U\n#EXT-X-TARGETDURATION:4\na.ts", b"#EXTM3U\x01\n", b"<?xml version=\"1.0\"?><MPD>", b"v=0\r\no=- 0 0", b"file 'private.mp4'\nfile b", b"FFCONCAT version 1.0",
        ] {
            assert!(!says(list), "{}", String::from_utf8_lossy(list));
        }
        // The first bytes of real containers.
        for real in [
            &b"\0\0\0 ftypisom\0\0\x02\0isomiso2"[..], b"\0\0\0\x14ftypqt  \0\0\0\0qt  ", b"\x1aE\xdf\xa3\x01\0\0\0", b"RIFF$\xa0\x0f\0WAVEfmt \x10\0\0\0",
            // A long sound file whose size happens to be four printable bytes.
            b"RIFF$ !#WAVEfmt \x10\0\0\0", b"RIFF\x24\x20\x21\0AVI LIST\x7a\0\0\0", b"ID3\x04\0\0\0\0\0#TSSE", b"\xff\xfb\x90d\0", b"fLaC\0\0\0\"", b"OggS\0\x02\0\0", b"GIF89a@\x01\xf0\0\xf7", b"\x89PNG\r\n\x1a\n", b"FLV\x01\x05\0\0\0\x09", b"FORM\0\x02\0\0AIFFCOMM\0",
        ] {
            assert!(says(real), "{real:?}");
        }
    }
    #[test]
    fn a_damaged_copy_is_never_left_behind() {
        let d = tempfile::tempdir().unwrap();
        let (file, target) = (d.path().join("film.mp4"), d.path().join("copy.mp4"));
        fs::write(&file, b"abc").unwrap();
        let sha = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        copy_checked(&file, &target, Some(sha)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"abc");
        fs::remove_file(&target).unwrap();
        fs::write(&file, b"abd").unwrap();
        assert_eq!(copy_checked(&file, &target, Some(sha)).unwrap_err(), DAMAGED);
        assert!(!target.exists());
    }
}
