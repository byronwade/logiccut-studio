//! File facts and moves that can never replace or delete anything.
use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Read to the end, giving each block to `each`, and return the SHA-256.
fn read_through(path: &Path, mut each: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<String> {
    let (mut file, mut hash, mut buffer) = (File::open(path)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hex(hash)),
            n => {
                hash.update(&buffer[..n]);
                each(&buffer[..n])?;
            }
        }
    }
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    read_through(path, |_| Ok(()))
}

/// Copy to a new file and return the hash of what was read. The copy is synced, not yet read back.
pub fn copy_new(from: &Path, to: &Path) -> io::Result<String> {
    let mut out = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let hash = read_through(from, |b| out.write_all(b))?;
    if let Ok(time) = fs::metadata(from).and_then(|m| m.modified()) {
        let _ = out.set_modified(time);
    }
    out.sync_all()?;
    Ok(hash)
}

/// Size, and change time in nanoseconds since 1970, or before it when negative.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stamp {
    pub bytes: u64,
    pub modified: i64,
}

pub fn stamp_of(meta: &fs::Metadata) -> Stamp {
    let modified = meta.modified().map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
        // Damaged dates can be thousands of years away.
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => i64::try_from(e.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    });
    Stamp { bytes: meta.len(), modified }
}

pub fn stamp(path: &Path) -> io::Result<Stamp> {
    fs::metadata(path).map(|m| stamp_of(&m))
}

pub fn now() -> i64 {
    UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos() as i64)
}

/// Write a whole new file and make sure it is on the disk.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// One spelling for each file or folder, so paths can be compared.
pub fn real(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// Paths without the \\?\ prefix, for people and other programs.
pub fn plain(path: &Path) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(p) if !p.starts_with("UNC\\") => p.into(),
        _ => path.to_path_buf(),
    }
}

#[cfg(windows)]
mod os {
    use std::{fs::File, io, os::windows::{ffi::OsStrExt, io::AsRawHandle}, path::Path};

    #[repr(C)]
    #[derive(Default)]
    struct Info {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        index: [u32; 2],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut Info) -> i32;
        fn GetDiskFreeSpaceExW(folder: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
    }

    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        let full = std::path::absolute(path)?;
        let text = full.as_os_str();
        // Long paths need the prefix that turns the old 260 character limit off.
        let long = text.len() >= 240 && !text.to_string_lossy().starts_with(r"\\");
        Ok(if long { r"\\?\" } else { "" }.encode_utf16().chain(text.encode_wide()).chain([0]).collect())
    }

    /// Written through to the disk, with neither the replace flag nor the copy-across-drives flag.
    pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        if unsafe { MoveFileExW(wide(from)?.as_ptr(), wide(to)?.as_ptr(), 8) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The volume and the file's number on it, plus how many names it has.
    pub fn identity(path: &Path) -> io::Result<((u64, u64), u32)> {
        let (file, mut info) = (File::open(path)?, Info::default());
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(((info.volume as u64, (info.index[0] as u64) << 32 | info.index[1] as u64), info.links))
    }

    pub fn free_space(folder: &Path) -> Option<u64> {
        let (mut free, mut total, mut all) = (0, 0, 0);
        let folder = wide(folder).ok()?;
        (unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &mut free, &mut total, &mut all) } != 0).then_some(free)
    }

    /// Cloud files that would have to be downloaded before they can be read.
    pub fn online_only(meta: &std::fs::Metadata) -> bool {
        std::os::windows::fs::MetadataExt::file_attributes(meta) & (0x1000 | 0x40000 | 0x40_0000) != 0
    }
}

#[cfg(not(windows))]
mod os {
    use std::{fs, io, os::unix::fs::MetadataExt, path::Path};
    pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if from.is_dir() {
            return fs::rename(from, to);
        }
        fs::hard_link(from, to)?;
        fs::remove_file(from)
    }
    pub fn identity(path: &Path) -> io::Result<((u64, u64), u32)> {
        fs::metadata(path).map(|m| ((m.dev(), m.ino()), m.nlink() as u32))
    }
    pub fn free_space(_: &Path) -> Option<u64> {
        None
    }
    pub fn online_only(_: &fs::Metadata) -> bool {
        false
    }
}
pub use os::{free_space, identity, online_only, rename_new};

pub fn need_space(folder: &Path, bytes: u64) -> Result<()> {
    match free_space(folder) {
        Some(free) if free < bytes + (64 << 20) => Err(format!(
            "Not enough free space: this needs about {:.1} GB and {:.1} GB is free",
            bytes as f64 / 1e9, free as f64 / 1e9)),
        _ => Ok(()),
    }
}
