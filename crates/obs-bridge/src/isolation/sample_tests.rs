//! What Studio remembers about the content of a take's files, and what an
//! earlier Studio makes of the same folder.
use super::*;
use std::time::Duration;

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<_> = value.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}
fn states(take: &Take) -> Result<Vec<String>> {
    let rows = isolated_check(take.root.path(), take.id)?;
    Ok(rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["state"].as_str().unwrap().to_owned())
        .collect())
}

/// Preview 3 refuses a layout with a field it does not know. The person could
/// then open only the program of a take that this version recorded.
#[test]
fn isolated_take_from_this_version_opens_in_an_earlier_one() -> Result<()> {
    let take = Take::new(None)?;
    let doc: Value = serde_json::from_slice(&fs::read(take.journal())?)?;
    assert_eq!(
        keys(&doc),
        [
            "extension", "feeds", "history", "id", "program", "program_file", "rate",
            "started_utc", "tracks", "version"
        ]
    );
    let feeds = doc["feeds"].as_array().unwrap();
    for feed in feeds {
        assert_eq!(
            keys(feed),
            [
                "cutoff", "encoded", "file", "issue", "name", "number", "original", "role",
                "samples", "source"
            ]
        );
    }
    for file in [&doc["program_file"], &feeds[0]["file"], &feeds[1]["file"]] {
        assert_eq!(keys(file), ["bytes", "modified_ns"]);
    }
    Ok(())
}

/// The first takes with samples have them inside the layout.
#[test]
fn isolated_samples_decide_wherever_they_were_saved() -> Result<()> {
    for inside in [false, true] {
        let take = Take::new(None)?;
        if inside {
            let sample = |path: &Path| json!(digest::sample(path).unwrap());
            let (program, one, two) =
                (sample(&take.program), sample(&take.angle(1)), sample(&take.angle(2)));
            take.edit(|doc| {
                doc["program_file"]["content"] = program;
                doc["feeds"][0]["file"]["content"] = one;
                doc["feeds"][1]["file"]["content"] = two;
            })?;
            let _ = fs::remove_file(take.folder.join("samples.json"));
        }
        // A backup rounds the time of a file it did not change.
        let time = modified(&take.angle(1)) - Duration::from_secs(1);
        fs::File::options()
            .write(true)
            .open(take.angle(1))?
            .set_modified(time)?;
        assert_eq!(states(&take)?, ["same", "same", "same"], "inside: {inside}");
        // The same length and time, but another recording.
        swap(&take.angle(2));
        assert_eq!(states(&take)?, ["same", "same", "changed"], "inside: {inside}");
        assert_eq!(names(&take.open()?).len(), 2, "inside: {inside}");
    }
    Ok(())
}

/// With damaged samples nobody can tell whether a file was replaced, so Studio does not call it the original.
#[test]
fn isolated_take_with_damaged_samples_opens_but_is_not_called_compared() -> Result<()> {
    let take = Take::new(None)?;
    let (all, samples) = (names(&take.open()?).len(), take.folder.join("samples.json"));
    let whole = fs::read(&samples)?;
    for damaged in [&b""[..], &[0; 64], &whole[..whole.len() / 2]] {
        fs::write(&samples, damaged)?;
        let seen = isolated_check(take.root.path(), take.id)?;
        assert_eq!(seen, json!("unchecked"), "{} bytes", damaged.len());
        assert_eq!(names(&take.open()?).len(), all, "the take itself still opens");
    }
    fs::write(&samples, whole)?;
    assert_eq!(states(&take)?, ["same", "same", "same"]);
    Ok(())
}

#[cfg(windows)]
#[test]
fn isolated_file_that_windows_will_not_read_is_not_called_in_use() -> Result<()> {
    let take = Take::new(None)?;
    let rule = |how: &[&str]| {
        let done = std::process::Command::new("icacls")
            .arg(take.angle(2))
            .args(how)
            .output()
            .unwrap();
        assert!(done.status.success());
    };
    rule(&["/deny", "*S-1-1-0:(RD)"]);
    let e = fs::File::open(take.angle(2)).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
    let seen = states(&take)?;
    let offer = take.recover()?;
    rule(&["/remove:d", "*S-1-1-0"]);
    assert_eq!(seen, ["same", "same", "unread"]);
    // No take is rebuilt without a camera that may still be good.
    assert_eq!((&offer["kind"], &offer["changed"]), (&json!("busy"), &json!(0)));
    assert_eq!(states(&take)?, ["same", "same", "same"]);
    Ok(())
}
