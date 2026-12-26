//! The files of a project that several people edit together. A file is known by its content, travels in
//! pieces that are each checked, and goes on where it stopped after a break. Nothing here decides what is
//! sent: the page asks for one file at a time, and only after the person shared the project.
mod jobs;
mod travel;

pub use jobs::{Job, Jobs};
pub use travel::{fetch, send, Place, Kind};

use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// Why a file did not travel. `code` is for the page, `text` is for the person.
#[derive(Clone, Debug, PartialEq)]
pub struct Fail {
    pub code: &'static str,
    pub text: String,
}
pub type Result<T> = std::result::Result<T, Fail>;
pub fn fail<T>(code: &'static str, text: impl Into<String>) -> Result<T> {
    Err(Fail { code, text: text.into() })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub(crate) fn fingerprint(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Media only. A teammate can never put a program or a script on this PC.
const MEDIA: &str = "mp4 m4v mov mkv webm avi mpg mpeg m2v mxf m2ts ts mts flv ogv 3gp gif vob dv wmv mp3 mp2 flac aif aiff wav m4a aac ogg opus weba wma ac3 caf dts mka alac png bmp tga jpg jpeg tif tiff webp exr dpx avif";
pub fn media(ext: &str) -> bool {
    !ext.is_empty() && MEDIA.split(' ').any(|m| m == ext)
}
pub fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

const WHOLE: u64 = 4 << 20;
const END: u64 = 1 << 20;
const SAMPLE: usize = 64 << 10;
const SAMPLES: u64 = 32;

/// The same content has the same mark on every PC, whatever the file is called. A long recording is not read
/// from end to end for it: its size, both ends and 32 places in between tell it apart from every other one.
/// Whether each piece arrived whole is checked separately.
pub fn mark(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hash = Sha256::new();
    hash.update(b"logiccut.file/1\n");
    hash.update(size.to_le_bytes());
    let mut part = |file: &mut File, at: u64, len: usize| -> std::io::Result<()> {
        let mut bytes = vec![0; len];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut bytes)?;
        hash.update(&bytes);
        Ok(())
    };
    if size <= WHOLE {
        part(&mut file, 0, size as usize)?;
    } else {
        part(&mut file, 0, END as usize)?;
        let step = (size - 2 * END - SAMPLE as u64) / (SAMPLES - 1);
        for i in 0..SAMPLES {
            part(&mut file, END + i * step, SAMPLE)?;
        }
        part(&mut file, size - END, END as usize)?;
    }
    Ok(hex(&hash.finalize()))
}

/// Bytes this person can still write there, if the system says.
pub(crate) fn free(folder: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(folder: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
        }
        let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let (mut free, mut total, mut all) = (0, 0, 0);
        // SAFETY: the path ends with a zero and the three numbers live until the call returns.
        (unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, &mut all) } != 0).then_some(free)
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_file_is_known_by_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            mark(&path).unwrap()
        };
        let long: Vec<u8> = (0..9_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        assert_eq!(write("a.mp4", &long), write("other name.mov", &long));
        let mut other = long.clone();
        other[8_999_999] ^= 1;
        assert_ne!(write("a.mp4", &long), write("b.mp4", &other));
        let mut other = long.clone();
        other[1 << 20] ^= 1;
        assert_ne!(write("a.mp4", &long), write("b.mp4", &other));
        assert_ne!(write("a.mp4", &long), write("b.mp4", &long[..8_999_999]));
        for size in [0, 1, WHOLE as usize - 1, WHOLE as usize, WHOLE as usize + 1] {
            assert_eq!(write("c.mp4", &long[..size]).len(), 64);
        }
        assert_ne!(write("d.png", b"one"), write("e.png", b"two"));
    }

    #[test]
    fn only_media_can_arrive() {
        for good in ["mp4", "wav", "exr"] {
            assert!(media(good));
        }
        for bad in ["", "exe", "mp4 m4v", "js", "lnk", "MP4", "../mp4", "mp4."] {
            assert!(!media(bad), "{bad}");
        }
        assert_eq!(extension(Path::new("a/Take 1.MOV")), "mov");
    }
}
