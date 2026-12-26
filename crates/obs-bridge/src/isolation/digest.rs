//! A bounded look at what a recording contains. Size and time alone cannot
//! tell one file from another, and reading hours of video on Stop is too slow.
//! Changes that fall only between the samples are not noticed.
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(super) const BLOCK: u64 = 64 * 1024;
pub(super) const BLOCKS: u64 = 16;
pub(super) type Content = [u8; 32];

pub(super) fn sample(path: &Path) -> std::io::Result<Content> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut hash = Sha256::new();
    hash.update(len.to_le_bytes());
    let mut block = vec![0; BLOCK as usize];
    if len <= BLOCK * BLOCKS {
        loop {
            let n = file.read(&mut block)?;
            if n == 0 {
                break;
            }
            hash.update(&block[..n]);
        }
    } else {
        // Evenly spaced, always including the first and last block.
        let room = u128::from(len - BLOCK);
        for i in 0..BLOCKS {
            let at = room * u128::from(i) / u128::from(BLOCKS - 1);
            file.seek(SeekFrom::Start(at as u64))?;
            file.read_exact(&mut block)?;
            hash.update(&block);
        }
    }
    Ok(hash.finalize().into())
}
