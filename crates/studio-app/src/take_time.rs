//! When a take began. A file's own time says when it was last written, which
//! for a long recording is an hour or more after the start.
use std::path::Path;

const MAX_DETAILS: u64 = 16 * 1024 * 1024;

/// Only files Studio named itself have details worth trusting beside them.
fn take_id(path: &Path) -> Option<uuid::Uuid> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let id = stem.strip_prefix("take-").unwrap_or(&stem);
    (id.len() == 36).then(|| uuid::Uuid::parse_str(id).ok()).flatten()
}

/// The start in milliseconds, or None when Studio didn't record this file.
/// This is for the label only. It never decides whether a file has changed.
pub fn captured(path: &Path) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Details {
        started_utc: chrono::DateTime<chrono::Utc>,
    }
    take_id(path)?;
    let details = path.with_extension("studio.json");
    let info = std::fs::symlink_metadata(&details).ok()?;
    if !info.is_file() || info.len() > MAX_DETAILS {
        return None;
    }
    let file = std::fs::File::open(details).ok()?;
    let details: Details = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    Some(details.started_utc.timestamp_millis()).filter(|ms| *ms > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_take_is_dated_by_its_start_and_other_files_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let id = "9d48b83f-96dc-4bd0-b3ce-7ed3f8dff670";
        let good = r#"{"started_utc":"2026-12-22T04:12:36Z","markers":[]}"#;
        let start = Some(1_797_912_756_000);
        for stem in [id.to_string(), format!("take-{id}")] {
            for ext in ["mkv", "mp4"] {
                let file = dir.path().join(format!("{stem}.{ext}"));
                std::fs::write(&file, b"picture").unwrap();
                assert_eq!(captured(&file), None);
                std::fs::write(file.with_extension("studio.json"), good).unwrap();
                assert_eq!(captured(&file), start);
                for bad in ["{", "{}", r#"{"started_utc":"yesterday"}"#] {
                    std::fs::write(file.with_extension("studio.json"), bad).unwrap();
                    assert_eq!(captured(&file), None);
                }
                std::fs::remove_file(file.with_extension("studio.json")).unwrap();
            }
        }
        let own = dir.path().join("take-home.mkv");
        std::fs::write(own.with_extension("studio.json"), good).unwrap();
        assert_eq!(captured(&own), None);
    }
}
