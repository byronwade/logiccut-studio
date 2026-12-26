//! A recording may still be draining, or contain only a partial file. Carry
//! the same completion check through prompt, MCP, ingest and library routes.
//! This policy applies to automatic processing. Manual recovery stays available.
use super::*;
use serde::Deserialize;
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};

pub struct RecordingGate {
    current: Option<RecordingStatus>,
    directory: Option<PathBuf>,
    mock: bool,
}

impl<B: StudioBackend> ObsController<B> {
    /// Snapshot native output once on its owner. Library scans and media jobs
    /// can then validate the chosen files without blocking the recording thread.
    pub fn recording_gate(&self) -> RecordingGate {
        RecordingGate {
            current: self.recording_status(),
            directory: self
                .recording_directory
                .clone()
                .or_else(recording::default_recording_directory),
            mock: self.backend.name() == "mock",
        }
    }

    pub fn check_recording_handoff(&self, args: &Value) -> Result<()> {
        self.recording_gate().check(args)
    }
}

impl RecordingStatus {
    pub fn ensure_finished(&self) -> Result<()> {
        if let Some(error) = self.error.as_ref() {
            return Err(if error.trim().is_empty() {
                incomplete()
            } else {
                Error::State(error.clone())
            });
        }
        if self.active || self.finalize_pending {
            return Err(Error::State(
                "Finish the recording with Stop before sending it to editing.".into(),
            ));
        }
        if self.stopped_utc.is_none_or(|stop| stop < self.started_utc)
            || !self.manifest_path.as_deref().is_some_and(|path| {
                path == self.config.manifest_path()
                    || recording::other_manifests(&self.config.output_path).any(|p| p == path)
            })
        {
            return Err(incomplete());
        }
        Ok(())
    }
}

fn incomplete() -> Error {
    Error::State("This take has no confirmed finish. To recover partial footage, choose the file manually in Edit.".into())
}

// Read only identifying fields. In particular, never follow a location supplied
// by a sidecar. A moved library uses only the local sibling recording.
#[derive(Deserialize)]
struct Receipt {
    format_version: String,
    backend: String,
    recording: RecordedFile,
    started_utc: chrono::DateTime<Utc>,
    stopped_utc: chrono::DateTime<Utc>,
    duration_ms: u64,
}

#[derive(Deserialize)]
struct RecordedFile {
    output_path: PathBuf,
}

fn key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let text = if cfg!(windows) {
        raw.replace('\\', "/").to_lowercase()
    } else {
        raw.to_string()
    };
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let mut parts = Vec::new();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.len() > 1 => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

fn is_managed(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    // Phase 6 names a take by UUID. Recording hotkeys and prompt defaults
    // prefix the UUID with "take-". Replays and imported audio use neither.
    let Some(stem) = [".mkv", ".mov", ".mp4", ".studio.json"]
        .iter()
        .find_map(|ext| name.strip_suffix(*ext))
    else {
        return false;
    };
    let id = stem.strip_prefix("take-").unwrap_or(stem);
    id.len() == 36 && uuid::Uuid::parse_str(id).is_ok()
}

fn manifest_of(path: &Path) -> PathBuf {
    if path
        .to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(".studio.json")
    {
        path.to_path_buf()
    } else {
        path.with_extension("studio.json")
    }
}

fn verified_receipt(path: &Path, status: Option<&RecordingStatus>, allow_mock: bool) -> Result<()> {
    let manifest = manifest_of(path);
    let checked = verified_by(&manifest, path, status, allow_mock);
    // Something else had the usual name when this take was stopped.
    if checked.is_err() && key(path) != key(&manifest) {
        for other in recording::other_manifests(path).filter(|p| p.exists()) {
            if verified_by(&other, path, status, allow_mock).is_ok() {
                return Ok(());
            }
        }
    }
    checked
}
fn verified_by(
    manifest: &Path,
    path: &Path,
    status: Option<&RecordingStatus>,
    allow_mock: bool,
) -> Result<()> {
    recording::verify_media(manifest).map_err(|_| incomplete())?;
    let file = File::open(manifest).map_err(|_| incomplete())?;
    let receipt: Receipt =
        serde_json::from_reader(BufReader::new(file)).map_err(|_| incomplete())?;
    let original = manifest.with_file_name(
        receipt
            .recording
            .output_path
            .file_name()
            .ok_or_else(incomplete)?,
    );
    let mock = allow_mock && receipt.backend == "mock";
    if receipt.format_version != "1.0"
        || (!mock && receipt.backend != "libobs")
        || receipt.stopped_utc < receipt.started_utc
        || !matches!(
            original.extension().and_then(|s| s.to_str()),
            Some("mkv" | "mov" | "mp4")
        )
        || key(&original.with_extension("studio.json")) != key(manifest)
            && !recording::other_manifests(&original).any(|p| key(&p) == key(manifest))
        || status.is_some_and(|current| {
            current.started_utc != receipt.started_utc
                || current.stopped_utc != Some(receipt.stopped_utc)
                || current.duration_ms != receipt.duration_ms
                || key(&current.config.output_path) != key(&original)
        })
    {
        return Err(incomplete());
    }
    if !mock {
        recording::verify_media(&original).map_err(|_| incomplete())?;
    }
    if key(path) != key(manifest) && key(path) != key(&original) {
        // Only an MP4 companion can share the MKV/MOV's manifest.
        if key(path) != key(&original.with_extension("mp4")) {
            return Err(incomplete());
        }
        recording::verify_media(path).map_err(|_| incomplete())?;
    }
    Ok(())
}

impl RecordingGate {
    pub fn in_directory(mut self, directory: PathBuf) -> Self {
        self.directory = Some(directory);
        self
    }

    /// The open take can still be written to, so its parts are not ready.
    pub(crate) fn writing(&self, path: &Path) -> bool {
        let stem = |path: &Path| key(&path.with_extension(""));
        self.current.as_ref().is_some_and(|c| {
            (c.active || c.finalize_pending) && stem(&c.config.output_path) == stem(path)
        })
    }

    pub fn check_path(&self, path: &Path) -> Result<()> {
        let managed = path
            .parent()
            .zip(self.directory.as_deref())
            .is_some_and(|(dir, root)| key(dir) == key(root));
        if managed
            && path.file_name().is_some_and(|n| {
                n.to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with(".remux-")
            })
        {
            return Err(incomplete());
        }
        if let Some(current) = &self.current {
            // An independently recorded microphone may share the take's stem.
            // Only the captured file, its receipt and MP4 companion belong to it.
            let output = &current.config.output_path;
            let candidate = key(path);
            if candidate == key(output)
                || candidate == key(&current.config.manifest_path())
                || candidate == key(&output.with_extension("mp4"))
            {
                current.ensure_finished()?;
                return verified_receipt(path, Some(current), self.mock);
            }
        }
        if managed && is_managed(path) {
            return verified_receipt(path, None, false);
        }
        // Explicit imports and replays have no Studio sidecar.
        Ok(())
    }

    pub fn check(&self, args: &Value) -> Result<()> {
        let mut selected = false;
        let mut check = |value: &Value| -> Result<()> {
            if let Some(path) = value.as_str().filter(|p| !p.trim().is_empty()) {
                selected = true;
                self.check_path(Path::new(path))?;
            }
            Ok(())
        };
        for key in ["recording", "manifest", "file"] {
            check(&args[key])?;
        }
        if let Some(mapping) = args["mapping"].as_array() {
            for row in mapping {
                for key in ["camera", "mic", "file", "path"] {
                    check(&row[key])?;
                }
            }
        }
        // Legacy CLI options can name a take as a positional or --option=path.
        if let Some(values) = args["args"].as_array() {
            for arg in values.iter().filter_map(Value::as_str) {
                let path = if arg.starts_with('-') {
                    arg.split_once('=').map(|(_, value)| value).unwrap_or("")
                } else {
                    arg
                };
                let path = Path::new(path.trim_matches(['"', '\'']));
                if path.extension().is_some() {
                    self.check_path(path)?;
                }
            }
        }
        if !selected {
            if let Some(current) = &self.current {
                self.check_path(&current.config.output_path)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(dir: &tempfile::TempDir) -> RecordingStatus {
        let started = Utc::now();
        let config = RecordingConfig {
            output_path: dir
                .path()
                .join(format!("take-{}.mkv", uuid::Uuid::new_v4())),
            container: RecordingContainer::Mkv,
            encoder: VideoEncoder::X264,
            audio_tracks: vec![1],
            fps: 30,
            resolution: [640, 360],
        };
        RecordingStatus {
            active: false,
            manifest_path: Some(config.manifest_path()),
            config,
            started_utc: started,
            stopped_utc: Some(started + chrono::Duration::seconds(1)),
            duration_ms: 1000,
            error: None,
            finalize_pending: false,
        }
    }

    fn write_receipt(current: &RecordingStatus) {
        std::fs::write(&current.config.output_path, b"media").unwrap();
        std::fs::write(
            current.config.manifest_path(),
            serde_json::to_vec(&json!({
                "format_version":"1.0","backend":"libobs","recording":current.config,
                "started_utc":current.started_utc,"stopped_utc":current.stopped_utc,
                "duration_ms":current.duration_ms
            }))
            .unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn details_kept_under_another_name_still_confirm_the_take() {
        let dir = tempfile::tempdir().unwrap();
        let mut take = take(&dir);
        write_receipt(&take);
        let usual = take.config.manifest_path();
        let other = take.config.output_path.with_extension("studio-2.json");
        std::fs::rename(&usual, &other).unwrap();
        std::fs::write(&usual, b"theirs").unwrap();
        take.manifest_path = Some(other.clone());
        let file = take.config.output_path.clone();
        for current in [Some(take), None] {
            let gate = RecordingGate { current, directory: Some(dir.path().to_owned()), mock: false };
            assert!(gate.check_path(&file).is_ok());
            assert!(gate.check_path(&usual).is_err());
        }
        std::fs::write(&other, b"{}").unwrap();
        let gate = RecordingGate { current: None, directory: Some(dir.path().to_owned()), mock: false };
        assert!(gate.check_path(&file).is_err());
    }

    #[test]
    fn recording_handoff_checks_each_ingest_route_and_keeps_unrelated_files_available() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let take = take(&dir);
        write_receipt(&take);
        let file = &take.config.output_path;
        let manifest = take.config.manifest_path();
        let replay = dir.path().join("Replay 2026-12-22.mkv");
        let external = outside.path().join(file.file_name().unwrap());
        let mut gate = RecordingGate {
            current: Some(take.clone()),
            directory: Some(dir.path().to_owned()),
            mock: false,
        };
        assert!(gate
            .check(&json!({"recording":file,"manifest":manifest}))
            .is_ok());
        for mode in 0..5 {
            let mut status = take.clone();
            match mode {
                0 => status.active = true,
                1 => status.error = Some("Disk full".into()),
                2 => status.finalize_pending = true,
                3 => status.manifest_path = None,
                _ => status.stopped_utc = None,
            }
            gate.current = Some(status);
            for input in [
                json!({"command":"intake"}),
                json!({"recording":file}),
                json!({"manifest":manifest}),
                json!({"file":file.with_extension("mp4")}),
                json!({"file":external,"mapping":[{"camera":file,"mic":replay}]}),
                json!({"mapping":[{"camera":replay,"mic":file}]}),
                json!({"recording":external,"args":["--studio-manifest",manifest]}),
                json!({"recording":external,"args":[format!("--file={}",file.display())]}),
            ] {
                assert!(
                    gate.check(&input).is_err(),
                    "accepted {input} in state {mode}"
                );
            }
            assert!(gate.check(&json!({"recording":external})).is_ok());
            assert!(gate.check(&json!({"file":replay})).is_ok());
        }
    }

    #[test]
    fn recording_handoff_same_stem_microphone_is_independent_of_capture_status() {
        let dir = tempfile::tempdir().unwrap();
        let take = take(&dir);
        write_receipt(&take);
        let file = &take.config.output_path;
        let mic = file.with_extension("wav");
        std::fs::write(&mic, b"audio").unwrap();
        let mut gate = RecordingGate {
            current: Some(take.clone()),
            directory: Some(dir.path().to_owned()),
            mock: false,
        };
        assert!(gate
            .check(&json!({"mapping":[{"camera":file,"mic":mic}]}))
            .is_ok());
        for mode in 0..3 {
            let mut status = take.clone();
            match mode {
                0 => status.active = true,
                1 => status.error = Some("Disk full".into()),
                _ => status.finalize_pending = true,
            }
            gate.current = Some(status);
            assert!(gate.check(&json!({"file":mic})).is_ok());
            assert!(gate.check(&json!({"mapping":[{"mic":mic}]})).is_ok());
            assert!(gate
                .check(&json!({"mapping":[{"camera":file,"mic":mic}]}))
                .is_err());
            assert!(gate.check_path(&file.with_extension("mp4")).is_err());
            assert!(gate.check_path(&take.config.manifest_path()).is_err());
        }
    }

    #[test]
    fn recording_handoff_after_restart_requires_matching_receipt_for_managed_takes_only() {
        let dir = tempfile::tempdir().unwrap();
        let take = take(&dir);
        let file = &take.config.output_path;
        let gate = RecordingGate {
            current: None,
            directory: Some(dir.path().to_owned()),
            mock: false,
        };
        std::fs::write(file, b"partial").unwrap();
        assert!(gate.check_path(file).is_err());
        assert!(gate.check_path(&dir.path().join(".remux-tmp.mp4")).is_err());
        let bare = uuid::Uuid::new_v4();
        assert!(gate
            .check_path(&dir.path().join(format!("{bare}.mp4")))
            .is_err());
        assert!(gate
            .check_path(&dir.path().join(format!("{bare}.wav")))
            .is_ok());
        assert!(gate.check_path(&dir.path().join("Replay 01.mkv")).is_ok());
        assert!(gate
            .check_path(&dir.path().join("take-external.mov"))
            .is_ok());
        std::fs::write(take.config.manifest_path(), b"unrelated").unwrap();
        assert!(gate.check_path(file).is_err());
        write_receipt(&take);
        assert!(gate.check_path(file).is_ok());
        let mp4 = file.with_extension("mp4");
        assert!(gate.check_path(&mp4).is_err());
        std::fs::write(&mp4, b"finished").unwrap();
        assert!(gate.check_path(&mp4).is_ok());
        std::fs::write(file, b"").unwrap();
        assert!(gate.check_path(file).is_err());
        assert!(gate.check_path(&mp4).is_err());
    }
}
