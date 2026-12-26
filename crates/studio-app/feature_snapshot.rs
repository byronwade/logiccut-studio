//! Validate each recorded requirement before packaging the offline feature view.
//! This reads only the checked-in production record, with no runtime dependencies.
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn verify_entry(row: &Value) -> Result<(), String> {
    for field in ["title", "group", "Verify"] {
        if row[field].as_str().is_none_or(|v| v.trim().is_empty()) {
            return Err(format!("{} is missing {field}", row["id"]));
        }
    }
    if matches!(row["state"].as_str(), Some("Partial" | "Checked"))
        && row["Evidence"].as_str().is_none_or(|v| v.trim().is_empty())
    {
        return Err(format!("{} needs verification evidence", row["id"]));
    }
    Ok(())
}

pub fn read(source: &str, baseline: &str) -> Result<Vec<Value>, String> {
    let mut seen = BTreeSet::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut group = "";
    let mut active = false;
    for (n, line) in source.lines().enumerate() {
        let malformed = || format!("Review feature tracker line {}", n + 1);
        if let Some(header) = line.strip_prefix("## ") {
            active = false;
            group = header;
        } else if line.starts_with("- [") {
            let (mark, text) = line.split_once(" **").ok_or_else(malformed)?;
            let (id, rest) = text.split_once("** · ").ok_or_else(malformed)?;
            let (area, number) = id.split_once('-').ok_or_else(malformed)?;
            let mut parts = rest.splitn(3, " · ");
            let priority = parts.next().ok_or_else(malformed)?;
            let state = parts.next().ok_or_else(malformed)?;
            let title = parts.next().ok_or_else(malformed)?;
            if area.is_empty()
                || !area.bytes().all(|ch| ch.is_ascii_uppercase())
                || number.len() < 2
                || !number.bytes().all(|ch| ch.is_ascii_digit())
                || !matches!(priority, "P0" | "P1" | "P2" | "P3")
                || !matches!(state, "Checked" | "Partial" | "Planned" | "In progress")
                || mark != if state == "Checked" { "- [x]" } else { "- [ ]" }
                || !seen.insert(id.to_string())
            {
                return Err(malformed());
            }
            rows.push(json!({"id":id,"title":title,"priority":priority,"state":state,"group":group,"area":area}));
            active = true;
        } else if let Some(detail) = line.strip_prefix("  - ") {
            let (field, value) = detail
                .strip_prefix("**")
                .and_then(|s| s.split_once("** "))
                .ok_or_else(malformed)?;
            if !active || !matches!(field, "Notes" | "Verify" | "Scope" | "Evidence") {
                return Err(malformed());
            }
            let row = rows.last_mut().ok_or_else(malformed)?;
            if !row[field].is_null() {
                return Err(malformed());
            }
            row[field] = json!(value.trim());
        }
    }
    for entry in &rows {
        verify_entry(entry)?;
    }
    for rule in baseline.split_whitespace() {
        let (area, count) = rule.split_once('=').ok_or("Invalid feature baseline")?;
        for i in 1..=count.parse::<u32>().map_err(|_| "Invalid feature range")? {
            let id = format!("{area}-{i:02}");
            if !seen.contains(&id) {
                return Err(format!("Missing feature {id}"));
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE:&str="## Studio\n- [x] **SC-01** · P0 · Checked · Scenes\n  - **Verify** Open a project.\n  - **Evidence** Opened on Windows.";
    #[test]
    fn valid_snapshot() {
        let rows = read(EXAMPLE, "SC=1").unwrap();
        assert_eq!(rows[0]["title"], "Scenes");
        assert_eq!(rows[0]["id"], "SC-01");
    }
    #[test]
    fn reject_incomplete_or_duplicate_evidence() {
        assert!(read(EXAMPLE, "SC=2").is_err());
        assert!(read(&[EXAMPLE, EXAMPLE].join("\n"), "SC=1").is_err());
        assert!(read(&EXAMPLE.replace("[x]", "[ ]"), "SC=1").is_err());
        assert!(read(&EXAMPLE.replace("Evidence", "Notes"), "SC=1").is_err());
        assert!(read(&EXAMPLE.replace("Verify", "Scope"), "SC=1").is_err());
    }
}
