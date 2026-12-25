//! Shared rules for offline media jobs. Sources are only ever read, and each job writes to its own new folder.
pub mod ff;
pub mod originals;

use serde_json::Value;
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, String>;
pub type Job = fn(&Path, &Value) -> Result<Value>;

/// Run one job in a new folder and leave its result there as receipt.json.
pub fn run(jobs: &[(&str, Job)], preset: &str, output: &Path, config: &Value) -> Result<Value> {
    let job = jobs.iter().find(|j| j.0 == preset).ok_or("Unknown preset")?.1;
    let output = std::path::absolute(output).map_err(|e| e.to_string())?;
    // Before the folder is made, so that nothing is written to a source card. Presets take
    // one path or a list, and each path as text or as {"file": path}.
    let sources = match &config["sources"] {
        Value::Null => &[],
        Value::Array(list) => list.as_slice(),
        one => std::slice::from_ref(one),
    };
    for source in sources {
        let path = local_path(source.get("file").unwrap_or(source))?;
        let folder = Some(path).filter(|p| p.is_dir()).and_then(|p| fs::canonicalize(p).ok());
        if folder.is_some_and(|f| locate(&output).is_ok_and(|o| o.starts_with(f))) {
            return Err("The job folder cannot be inside the source".into());
        }
    }
    fs::create_dir_all(&output).map_err(|e| format!("Cannot create the job folder: {e}"))?;
    let receipt = output.join("receipt.json");
    if receipt.exists() {
        return Err("This job folder already holds a result. Use a new one.".into());
    }
    let result = job(&output, config)?;
    let text = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
    let mut file = File::create_new(&receipt).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => "Another program put a receipt.json in the job folder while this job ran. \
            It was left alone, so this result was not recorded. Use a new folder.".into(),
        _ => format!("Cannot save the receipt: {e}"),
    })?;
    if let Err(e) = file.write_all(text.as_bytes()) {
        drop(file);
        let _ = fs::remove_file(&receipt);
        return Err(format!("Cannot save the receipt: {e}"));
    }
    Ok(result)
}

/// The real location of a path whose last folders may not exist yet.
pub fn locate(path: &Path) -> Result<PathBuf> {
    let there = path.ancestors().find(|p| p.exists()).ok_or_else(|| format!("The drive for {} is not available", path.display()))?;
    let real = fs::canonicalize(there).map_err(|e| format!("Cannot open {}: {e}", there.display()))?;
    Ok(match path.strip_prefix(there) {
        Ok(rest) if rest != Path::new("") => real.join(rest),
        _ => real,
    })
}

/// What went wrong with this file, in plain words.
pub fn plain(file: &Path, error: &io::Error) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
    match error.kind() {
        // All of the file is held, or a part of it.
        _ if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) => in_use(file),
        ErrorKind::PermissionDenied => format!("You do not have permission to read {name}."),
        ErrorKind::NotFound => format!("{name} is no longer there."),
        _ => format!("Cannot read {name}: {error}"),
    }
}

pub(crate) fn in_use(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
    format!("Another program is using {name}. Close it there, then try again.")
}

/// Why this file cannot be read, in plain words. FFmpeg only says "Permission denied", or that
/// the file is damaged. Reads the first and last 16 MB, since a program can lock just a part.
pub fn can_read(file: &Path) -> Result<()> {
    const ENDS: u64 = 16 << 20;
    let mut open = fs::OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 1 | 2); // as FFmpeg opens it
    let read = |mut from: File| {
        for at in [0, from.metadata()?.len().saturating_sub(ENDS)] {
            from.seek(SeekFrom::Start(at))?;
            io::copy(&mut (&from).take(ENDS), &mut io::sink())?;
        }
        Ok(())
    };
    open.open(file).and_then(read).map_err(|e| plain(file, &e))
}

/// A normal absolute local path. Network shares and parent steps are refused, as in the app.
pub fn local_path(value: &Value) -> Result<PathBuf> {
    let text = value.as_str().ok_or("Select a local path")?;
    let slashes = text.replace('\\', "/");
    let path = Path::new(text);
    if slashes.starts_with("//") || slashes.split('/').any(|p| p == "..") || !path.is_absolute() {
        return Err("Select a normal absolute local path".into());
    }
    Ok(path.to_path_buf())
}

pub fn media_file(value: &Value) -> Result<PathBuf> {
    let path = local_path(value)?;
    if path.is_file() {
        Ok(path)
    } else {
        Err("Select an existing local media file".into())
    }
}

/// An optional number within limits. A wrong type is an error, never a silent default.
pub fn number(config: &Value, key: &str, default: f64, low: f64, high: f64) -> Result<f64> {
    match config.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|n| (low..=high).contains(n))
            .ok_or_else(|| format!("{key} must be between {low} and {high}")),
    }
}

pub fn round(value: f64) -> f64 {
    (value * 1000.).round() / 1000.
}

/// The whole command line: PRESET OUTPUT_DIR [--json-result], settings as JSON on
/// stdin, and exactly one JSON result on stdout.
pub fn cli(jobs: &[(&str, Job)]) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut text = String::new();
    let result = if args.len() < 2 {
        let names: Vec<_> = jobs.iter().map(|j| j.0).collect();
        Err(format!("Usage: {} OUTPUT_DIR < settings.json", names.join("|")))
    } else {
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())
            .and_then(|_| serde_json::from_str(&text).map_err(|e| format!("Invalid settings: {e}")))
            .and_then(|config| run(jobs, &args[0], args[1].as_ref(), &config))
    };
    match result {
        Ok(value) => println!("{value}"),
        Err(error) => {
            println!("{}", serde_json::json!({ "error": error }));
            if !args.iter().any(|a| a == "--json-result") {
                std::process::exit(1);
            }
        }
    }
}
