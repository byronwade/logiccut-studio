//! The recording clock belongs to capture, not to draining or writing the sidecar.
//! The backend's first interruption remains visible even without a Stop request.
use super::*;
use chrono::DateTime;
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct RecordingInterruption {
    pub error: String,
    pub at: Instant,
    pub stopped_utc: DateTime<Utc>,
}

impl RecordingInterruption {
    pub(crate) fn now(error: String) -> Self {
        Self {
            error,
            at: Instant::now(),
            stopped_utc: Utc::now(),
        }
    }
    fn apply(self, status: &mut RecordingStatus, start: Option<Instant>) {
        status.active = false;
        status.finalize_pending = false;
        status.manifest_path = None;
        status.error = Some(self.error);
        if let Some(start) = start {
            status.duration_ms = self.at.saturating_duration_since(start).as_millis() as u64;
            status.stopped_utc = Some(self.stopped_utc.max(status.started_utc));
        }
    }
}

/// Call only after releasing the muxer and waiting for its destroy queue.
pub(crate) fn verify_media(path: &Path) -> Result<()> {
    let info = std::fs::symlink_metadata(path).map_err(|e| {
        Error::Native(format!(
            "Could not verify the recording at {}. {e}",
            path.display()
        ))
    })?;
    if !info.is_file() || info.len() == 0 {
        return Err(Error::Native(format!(
            "Recording failed. The output at {} is empty or is not a regular file.",
            path.display()
        )));
    }
    Ok(())
}

/// The remuxer's job can create a partial file before it reports failure.
/// Publish only complete files and leave both the original and competing writes intact.
pub(crate) fn publish_mp4(
    source: &Path,
    approved: &Path,
    write: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let target = source.with_extension("mp4");
    if authorized_parent(&target)? != approved || approved.canonicalize()? != approved {
        return Err(Error::State("The MP4 destination changed.".into()));
    }
    let filename = target
        .file_name()
        .ok_or_else(|| Error::Invalid("Missing MP4 filename.".into()))?;
    let destination = approved.join(filename);
    if destination.try_exists()? {
        return Err(Error::State(
            "Move or rename the existing MP4 before retrying.".into(),
        ));
    }
    let partial = tempfile::Builder::new()
        .prefix(".remux-")
        .suffix(".mp4")
        .tempfile_in(approved)?
        .into_temp_path();
    write(&partial)?;
    verify_media(&partial)?;
    if authorized_parent(&target)? != approved {
        return Err(Error::State(
            "The MP4 destination changed before the file was saved.".into(),
        ));
    }
    partial
        .persist_noclobber(&destination)
        .map_err(|e| e.error)?;
    verify_media(&destination)
}

/// Freeze scene and marker data at the first cut, across native finalization
/// retries as well as sidecar retries. Further editing cannot change the take.
pub(super) enum PendingTake {
    Draining(StudioManifest),
    Sidecar(StudioManifest),
}

/// Resolve the approved output directory before opening the muxer. A new
/// subdirectory may not exist yet. Pin its nearest existing ancestor as well.
pub(crate) fn authorized_parent(path: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    validate_output_path(path)?;
    let parent = path
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Error::Invalid("A recording needs an absolute destination.".into()))?;
    for base in parent.ancestors() {
        if base.try_exists()? {
            let suffix = parent
                .strip_prefix(base)
                .map_err(|_| Error::Invalid("Invalid recording directory.".into()))?;
            return Ok(base.canonicalize()?.join(suffix));
        }
    }
    Err(Error::Invalid(
        "The recording directory is unavailable.".into(),
    ))
}

fn persist_manifest(manifest: &StudioManifest, approved: Option<&Path>) -> Result<PathBuf> {
    let path = manifest.recording.manifest_path();
    let parent = authorized_parent(&path)?;
    if Some(parent.as_path()) != approved {
        return Err(Error::State(
            "The recording directory changed. Restore it before retrying Stop.".into(),
        ));
    }
    std::fs::create_dir_all(&parent)?;
    if parent.canonicalize()? != parent {
        return Err(Error::State("The recording folder was redirected.".into()));
    }
    let filename = path
        .file_name()
        .ok_or_else(|| Error::Invalid("Missing sidecar filename.".into()))?;
    // Stage alongside the take, including mock sessions, with identical volume
    // and directory privacy. Never overwrite an existing take or sidecar.
    let mut file = tempfile::NamedTempFile::new_in(&parent)?;
    file.write_all(&serde_json::to_vec_pretty(manifest)?)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(parent.join(filename))
        .map_err(|e| e.error)?;
    Ok(path)
}

/// Next to an unfinished or interrupted take. Each mark is written here at once,
/// so a full disk, a lost drive or a crash can't take the marks along.
pub(crate) fn partial_path(media: &Path) -> PathBuf {
    media.with_extension("studio.partial.json")
}

/// Never creates a folder and never replaces a file that this take did not
/// write. The recording itself matters more, so callers ignore a failure.
fn persist_partial(
    manifest: &StudioManifest,
    error: Option<&str>,
    approved: Option<&Path>,
    ours: bool,
) -> Result<()> {
    let path = partial_path(&manifest.recording.output_path);
    let parent = authorized_parent(&path)?;
    if Some(parent.as_path()) != approved || parent.canonicalize()? != parent {
        return Err(Error::State("The recording folder changed.".into()));
    }
    let mut value = serde_json::to_value(manifest)?;
    value["incomplete"] = json!(true);
    value["error"] = json!(error);
    let mut file = tempfile::NamedTempFile::new_in(&parent)?;
    file.write_all(&serde_json::to_vec_pretty(&value)?)?;
    file.as_file().sync_all()?;
    if ours {
        file.persist(&path).map_err(|e| e.error)?;
    } else {
        file.persist_noclobber(&path).map_err(|e| e.error)?;
    }
    Ok(())
}

pub(crate) fn other_manifests(media: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    (2..12).map(|n| media.with_extension(format!("studio-{n}.json")))
}

/// The usual name can't be used. Keep the details beside the take anyway.
fn persist_renamed(manifest: &StudioManifest, approved: Option<&Path>) -> Option<PathBuf> {
    other_manifests(&manifest.recording.output_path).find_map(|path| {
        let parent = authorized_parent(&path).ok()?;
        if Some(parent.as_path()) != approved || parent.canonicalize().ok()? != parent {
            return None;
        }
        let mut file = tempfile::NamedTempFile::new_in(&parent).ok()?;
        file.write_all(&serde_json::to_vec_pretty(manifest).ok()?)
            .ok()?;
        file.as_file().sync_all().ok()?;
        file.persist_noclobber(&path).ok()?;
        Some(path)
    })
}

pub(crate) fn default_recording_directory() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|base| base.is_absolute())
        .map(|base| base.join("LogicCut Studio").join("Recordings"))
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .filter(|base| base.is_absolute())
                .map(|base| base.join("Videos").join("LogicCut Studio"))
        })
}

impl<B: StudioBackend> ObsController<B> {
    /// Set the exact per-user destination for automatically named hotkey takes.
    /// RecordingConfig validates each final, unique filename before any I/O.
    pub fn set_recording_directory(&mut self, path: impl Into<PathBuf>) {
        self.recording_directory = Some(path.into());
    }
    pub(crate) fn recording_active(&self) -> bool {
        self.recording.as_ref().is_some_and(|s| s.active)
            && self.backend.recording_interruption().is_none()
    }

    pub(crate) fn recording_busy(&self) -> bool {
        self.pending_manifest.is_some()
            || self.recording.as_ref().is_some_and(|s| s.finalize_pending)
            || self.recording_active()
    }

    pub fn recording_status(&self) -> Option<RecordingStatus> {
        let mut status = self.recording.clone()?;
        if status.active && !status.finalize_pending {
            if let Some(interruption) = self.backend.recording_interruption() {
                interruption.apply(&mut status, self.clock);
            } else if let Some(start) = self.clock {
                status.duration_ms = start.elapsed().as_millis() as u64;
            }
        }
        Some(status)
    }

    fn capture(&self, status: &RecordingStatus) -> StudioManifest {
        StudioManifest {
            format_version: "1.0".into(),
            obs_version: self.backend.obs_version(),
            backend: self.backend.name().into(),
            recording: status.config.clone(),
            audio_sample_rate: 48000,
            audio_speakers: "stereo".into(),
            track_names: self.track_names.clone(),
            scenes: self.scenes.clone(),
            sources: self
                .scenes
                .iter()
                .flat_map(|s| s.items.iter().map(|i| i.source.clone()))
                .collect(),
            markers: self.markers.clone(),
            started_utc: status.started_utc,
            stopped_utc: status.stopped_utc.unwrap_or_else(Utc::now),
            duration_ms: status.duration_ms,
            separate_feeds: native::has_feeds(&status.config.output_path),
        }
    }
    pub(crate) fn save_partial(&mut self, take: &StudioManifest, error: Option<&str>) {
        let parent = self.recording_parent.as_deref();
        if persist_partial(take, error, parent, self.partial_saved).is_ok() {
            self.partial_saved = true;
        }
    }
    pub(crate) fn save_marks(&mut self) {
        if let Some(status) = self.recording_status() {
            let take = self.capture(&status);
            self.save_partial(&take, None);
        }
    }
    fn discard_partial(&mut self, media: &Path) {
        if std::mem::take(&mut self.partial_saved) {
            let _ = std::fs::remove_file(partial_path(media));
        }
    }

    // Preserve the last error even if validating or opening the *next* take fails.
    pub(crate) fn sync_interruption(&mut self) {
        if let Some(status) = self
            .recording
            .as_mut()
            .filter(|s| s.active && !s.finalize_pending)
        {
            if let Some(issue) = self.backend.recording_interruption() {
                issue.apply(status, self.clock.take());
                let status = status.clone();
                let take = self.capture(&status);
                self.save_partial(&take, status.error.as_deref());
            }
        }
    }

    pub fn stop_recording(&mut self) -> Result<RecordingStatus> {
        if !matches!(
            self.pending_manifest.as_ref(),
            Some(PendingTake::Sidecar(_))
        ) {
            self.sidecar_failed = false;
            let Some(status) = self.recording.as_mut() else {
                return Err(Error::State("no active recording".into()));
            };
            if !status.active && !status.finalize_pending {
                return Err(match status.error.clone() {
                    Some(error) => Error::Native(error),
                    None => Error::State("no active recording".into()),
                });
            }

            let observed = self.backend.recording_interruption();
            // Freeze before any drain. Sidecar and remux retries retain this exact cut.
            let start = self.clock.take();
            if let Some(start) = start {
                status.duration_ms = start.elapsed().as_millis() as u64;
                status.stopped_utc = Some(Utc::now().max(status.started_utc));
            }
            let result = self.backend.stop_recording();
            status.active = false;
            status.finalize_pending = false;
            status.error = None;
            if let Some(issue) = observed {
                issue.apply(status, start);
            }
            let current = status.clone();
            let capture = match self.pending_manifest.take() {
                Some(PendingTake::Draining(take)) => take,
                _ => self.capture(&current),
            };
            let status = self.recording.as_mut().unwrap();
            if let Err(err) = result {
                if let Error::RecordingPending {
                    ref message,
                    active,
                } = err
                {
                    self.pending_manifest = Some(PendingTake::Draining(capture));
                    status.active = active;
                    status.finalize_pending = true;
                    status.error = Some(message.clone());
                    return Err(err);
                }
                // A late native callback can be more specific than initial polling.
                let message = match err {
                    Error::Native(message) => message,
                    other => status.error.take().unwrap_or_else(|| other.to_string()),
                };
                status.error = Some(message.clone());
                self.save_partial(&capture, Some(&message));
                return Err(Error::Native(message));
            }
            if let Some(error) = status.error.clone() {
                self.save_partial(&capture, Some(&error));
                return Err(Error::Native(error));
            }
            self.pending_manifest = Some(PendingTake::Sidecar(capture));
        }

        // A sidecar retry must never bless a file removed or truncated after Stop.
        let manifest = match self.pending_manifest.as_ref() {
            Some(PendingTake::Sidecar(manifest)) => manifest.clone(),
            _ => return Err(Error::State("The recording is still finalizing.".into())),
        };
        let status = self.recording.as_mut().unwrap();
        if self.backend.name() != "mock" {
            if let Err(error) = verify_media(&manifest.recording.output_path) {
                let message = match &error {
                    Error::Native(message) => message.clone(),
                    other => other.to_string(),
                };
                status.error = Some(message.clone());
                status.finalize_pending = false;
                self.pending_manifest = None;
                self.save_partial(&manifest, Some(&message));
                return Err(error);
            }
        }
        let parent = self.recording_parent.clone();
        let retried = std::mem::replace(&mut self.sidecar_failed, true);
        // Something still blocks the usual name after a retry. The next take
        // must not wait for it.
        let saved = persist_manifest(&manifest, parent.as_deref()).or_else(|error| {
            retried
                .then(|| persist_renamed(&manifest, parent.as_deref()))
                .flatten()
                .ok_or(error)
        });
        match saved {
            Ok(path) => {
                self.pending_manifest = None;
                status.manifest_path = Some(path);
                status.finalize_pending = false;
                status.error = None;
                let done = status.clone();
                self.discard_partial(&manifest.recording.output_path);
                Ok(done)
            }
            Err(error) if retried => {
                let message = format!(
                    "The recording is saved, but not its marks and details. {error}. You can record again."
                );
                self.pending_manifest = None;
                status.finalize_pending = false;
                status.error = Some(message.clone());
                self.save_partial(&manifest, Some(&message));
                Err(Error::Native(message))
            }
            Err(error) => {
                let message =
                    format!("Could not save the recording details. {error}. Retry Stop to finish.");
                status.finalize_pending = true;
                status.error = Some(message.clone());
                Err(Error::RecordingPending {
                    active: false,
                    message,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Minimal output host that can report an interruption and then erroneously
    // return success from Stop. The controller must fail closed in that case.
    #[derive(Default)]
    struct Probe {
        issue: Option<RecordingInterruption>,
        fail_once: Option<Error>,
        stops: usize,
    }
    impl StudioBackend for Probe {
        fn name(&self) -> &str {
            "recording-test"
        }
        fn obs_version(&self) -> String {
            "test".into()
        }
        fn create_scene(&mut self, _: &SceneInfo) -> Result<()> {
            Ok(())
        }
        fn add_source(&mut self, _: &str, _: &SceneItem) -> Result<()> {
            unreachable!()
        }
        fn set_transform(&mut self, _: &str, _: &TransformSpec) -> Result<()> {
            unreachable!()
        }
        fn add_filter(&mut self, _: &str, _: &FilterSpec) -> Result<()> {
            unreachable!()
        }
        fn set_audio_tracks(&mut self, _: &str, _: &AudioTrackConfig) -> Result<()> {
            unreachable!()
        }
        fn start_recording(&mut self, _: &RecordingConfig) -> Result<()> {
            self.issue = None;
            Ok(())
        }
        fn stop_recording(&mut self) -> Result<()> {
            self.stops += 1;
            self.issue = None;
            self.fail_once.take().map_or(Ok(()), Err)
        }
        fn recording_interruption(&self) -> Option<RecordingInterruption> {
            self.issue.clone()
        }
    }

    fn take(dir: &tempfile::TempDir) -> (ObsController<Probe>, RecordingConfig) {
        let mut studio = ObsController::new(Probe::default());
        studio.create_scene("Test").unwrap();
        let config = RecordingConfig {
            output_path: dir.path().join("take.mkv"),
            encoder: VideoEncoder::X264,
            container: RecordingContainer::Mkv,
            audio_tracks: vec![1],
            fps: 30,
            resolution: [640, 360],
        };
        // The product only accepts Windows C: outputs. Set initial state
        // directly on other hosts to exercise lifecycle tests there too.
        #[cfg(windows)]
        studio.start_recording(config.clone()).unwrap();
        #[cfg(not(windows))]
        {
            studio.clock = Some(Instant::now());
            studio.recording_parent = Some(authorized_parent(&config.output_path).unwrap());
            studio.recording = Some(RecordingStatus {
                active: true,
                started_utc: Utc::now(),
                config: config.clone(),
                stopped_utc: None,
                duration_ms: 0,
                manifest_path: None,
                error: None,
                finalize_pending: false,
            });
        }
        (studio, config)
    }

    #[test]
    fn asynchronous_failure_freezes_markers_and_stays_failed_on_stop() {
        let dir = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"partial").unwrap();
        studio.clock = Some(Instant::now() - std::time::Duration::from_secs(1));
        let mut issue = RecordingInterruption::now("Disk full".into());
        issue.at = studio.clock.unwrap() + std::time::Duration::from_millis(640);
        studio.backend_mut().issue = Some(issue);
        let s = studio.recording_status().unwrap();
        assert!(!s.active && !s.finalize_pending);
        assert_eq!(s.duration_ms, 640);
        assert!(s.stopped_utc.is_some());
        assert_eq!(s.error.as_deref(), Some("Disk full"));
        assert!(studio.add_marker("too late").is_err());
        for _ in 0..2 {
            assert!(studio
                .stop_recording()
                .unwrap_err()
                .to_string()
                .contains("Disk full"));
            assert_eq!(studio.recording_status().unwrap().duration_ms, 640);
        }
        assert_eq!(studio.backend().stops, 1);
        assert!(!config.manifest_path().exists());
        assert_eq!(std::fs::read(&config.output_path).unwrap(), b"partial");
        #[cfg(windows)]
        {
            let mut next = config.clone();
            assert!(studio.start_recording(next.clone()).is_err());
            assert_eq!(
                studio.recording_status().unwrap().error.as_deref(),
                Some("Disk full")
            );
            next.output_path = dir.path().join("second.mkv");
            assert!(studio
                .start_recording(next.clone())
                .unwrap()
                .error
                .is_none());
            std::fs::write(&next.output_path, b"recorded").unwrap();
            assert!(studio
                .stop_recording()
                .unwrap()
                .manifest_path
                .unwrap()
                .exists());
        }
    }

    fn details(config: &RecordingConfig) -> Value {
        serde_json::from_slice(&std::fs::read(partial_path(&config.output_path)).unwrap()).unwrap()
    }

    #[test]
    fn marks_survive_an_interruption_and_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"partial").unwrap();
        for n in 1..=3 {
            studio.add_marker(&format!("Mark {n}")).unwrap();
            // A crash from here on keeps what was marked so far.
            let v = details(&config);
            assert_eq!(v["markers"].as_array().unwrap().len(), n);
            assert_eq!(v["incomplete"], true);
        }
        studio.backend_mut().issue = Some(RecordingInterruption::now("The disk is full.".into()));
        studio.sync_interruption();
        let v = details(&config);
        assert_eq!(v["error"], "The disk is full.");
        assert_eq!(v["markers"][2]["label"], "Mark 3");
        assert!(serde_json::from_value::<StudioManifest>(v).is_ok());
        assert!(studio.stop_recording().is_err());
        assert!(!config.manifest_path().exists());
        #[cfg(windows)]
        {
            let mut next = config.clone();
            next.output_path = dir.path().join("second.mkv");
            studio.start_recording(next.clone()).unwrap();
            std::fs::write(&next.output_path, b"recorded").unwrap();
            studio.add_marker("Good").unwrap();
            assert_eq!(details(&config)["markers"].as_array().unwrap().len(), 3);
            studio.stop_recording().unwrap();
            // A finished take has one details file.
            assert!(!partial_path(&next.output_path).exists() && next.manifest_path().exists());
        }
    }

    #[test]
    fn a_late_failure_keeps_the_marks_and_a_blocked_name_does_not_block_recording() {
        let dir = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"partial").unwrap();
        // Someone else's file under this name is left alone. The take goes on.
        std::fs::write(partial_path(&config.output_path), b"theirs").unwrap();
        studio.add_marker("One").unwrap();
        assert_eq!(std::fs::read(partial_path(&config.output_path)).unwrap(), b"theirs");
        std::fs::remove_file(partial_path(&config.output_path)).unwrap();
        studio.backend_mut().fail_once = Some(Error::RecordingPending {
            active: false,
            message: "Finish writing".into(),
        });
        assert!(studio.stop_recording().is_err());
        studio.backend_mut().fail_once = Some(Error::Native("The disk is full.".into()));
        assert!(studio.stop_recording().is_err());
        assert_eq!(details(&config)["markers"][0]["label"], "One");

        let dir = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"recorded").unwrap();
        studio.add_marker("Two").unwrap();
        std::fs::write(config.manifest_path(), b"existing").unwrap();
        assert!(studio.stop_recording().is_err());
        assert!(studio.recording_busy());
        let done = studio.stop_recording().unwrap();
        assert!(!studio.recording_busy() && done.error.is_none());
        let other = done.manifest_path.unwrap();
        assert_ne!(other, config.manifest_path());
        let saved: StudioManifest = serde_json::from_slice(&std::fs::read(other).unwrap()).unwrap();
        // It is a finished take, so it can go straight to editing.
        assert!(studio.recording_status().unwrap().ensure_finished().is_ok());
        assert_eq!(saved.markers[0].label, "Two");
        assert_eq!(std::fs::read(config.manifest_path()).unwrap(), b"existing");
        assert!(!partial_path(&config.output_path).exists());
    }

    #[test]
    fn terminal_backend_failure_survives_a_nonempty_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"partial").unwrap();
        studio.backend_mut().fail_once = Some(Error::Native("Muxer failed".into()));
        assert!(studio.stop_recording().is_err());
        let s = studio.recording_status().unwrap();
        assert!(!s.active && !s.finalize_pending);
        assert_eq!(s.error.as_deref(), Some("Muxer failed"));
        assert!(!config.manifest_path().exists());
    }

    #[test]
    fn missing_empty_or_nonfile_output_never_gets_a_manifest() {
        for kind in 0..3 {
            let dir = tempfile::tempdir().unwrap();
            let (mut studio, config) = take(&dir);
            match kind {
                1 => std::fs::write(&config.output_path, b"").unwrap(),
                2 => std::fs::create_dir(&config.output_path).unwrap(),
                _ => {}
            }
            assert!(studio.stop_recording().is_err());
            let s = studio.recording_status().unwrap();
            assert!(!s.active && !s.finalize_pending && s.error.is_some());
            assert!(s.manifest_path.is_none() && !config.manifest_path().exists());
        }
    }

    #[test]
    fn retries_finish_once_and_keep_the_original_duration() {
        for active in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let (mut studio, config) = take(&dir);
            std::fs::write(&config.output_path, b"recorded").unwrap();
            studio.backend_mut().fail_once = Some(Error::RecordingPending {
                active,
                message: "Finish writing".into(),
            });
            assert!(studio.stop_recording().is_err());
            let pending = studio.recording_status().unwrap();
            assert_eq!(pending.active, active);
            assert!(pending.finalize_pending && pending.error.is_some());
            assert!(studio.recording_busy());
            assert!(studio.add_marker("too late").is_err());
            assert!(studio
                .import_scene_collection(json!({"sources":[]}))
                .unwrap_err()
                .to_string()
                .contains("Stop outputs"));
            // An independent live edit during the retry must not rewrite this take.
            studio.scenes[0].name = "New scene".into();
            let saved = studio.stop_recording().unwrap();
            assert_eq!(saved.duration_ms, pending.duration_ms);
            assert_eq!(saved.stopped_utc, pending.stopped_utc);
            let file = saved.manifest_path.unwrap();
            let take: StudioManifest =
                serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            assert_eq!(take.scenes[0].name, "Test");
            assert!(!saved.finalize_pending && saved.error.is_none());
        }
    }

    #[test]
    fn remux_can_retry_without_losing_originals_or_competing_writes() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().canonicalize().unwrap();
        let path = dir.path().join("capture.mkv");
        let target = path.with_extension("mp4");
        std::fs::write(&path, b"source").unwrap();
        assert!(publish_mp4(&path, &parent, |staged| {
            std::fs::write(staged, b"partial")?;
            Err(Error::State("disk full".into()))
        })
        .is_err());
        assert!(!target.exists());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
        assert!(publish_mp4(&path, &parent, |_| Ok(())).is_err());
        assert!(publish_mp4(&path, &parent, |staged| {
            std::fs::write(staged, b"converted")?;
            std::fs::write(&target, b"existing")?;
            Ok(())
        })
        .is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        std::fs::rename(&target, dir.path().join("prior.mp4")).unwrap();
        publish_mp4(&path, &parent, |staged| {
            std::fs::write(staged, b"remuxed")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"remuxed");
        assert_eq!(std::fs::read(&path).unwrap(), b"source");
    }

    #[test]
    fn sidecar_refuses_redirected_destination_even_in_simulation() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"recorded").unwrap();
        studio.recording_parent = Some(other.path().canonicalize().unwrap());
        assert!(studio
            .stop_recording()
            .unwrap_err()
            .to_string()
            .contains("directory changed"));
        assert!(!config.manifest_path().exists());
        assert_eq!(std::fs::read_dir(other.path()).unwrap().count(), 0);
        studio.recording_parent = Some(dir.path().canonicalize().unwrap());
        assert!(studio
            .stop_recording()
            .unwrap()
            .manifest_path
            .unwrap()
            .is_file());
        assert_eq!(studio.backend().stops, 1);
    }

    #[test]
    fn retrying_sidecar_checks_the_recording_again_without_stopping_twice() {
        let dir = tempfile::tempdir().unwrap();
        let (mut studio, config) = take(&dir);
        std::fs::write(&config.output_path, b"recorded").unwrap();
        std::fs::write(config.manifest_path(), b"existing").unwrap();
        assert!(studio.stop_recording().is_err());
        let pending = studio.recording_status().unwrap();
        assert!(!pending.active && pending.finalize_pending && pending.error.is_some());
        assert_eq!(std::fs::read(config.manifest_path()).unwrap(), b"existing");
        std::fs::write(&config.output_path, b"").unwrap();
        assert!(studio.stop_recording().is_err());
        assert!(!studio.recording_busy());
        assert_eq!(studio.backend().stops, 1);
        assert_eq!(std::fs::read(config.manifest_path()).unwrap(), b"existing");
    }

    #[cfg(windows)]
    #[test]
    fn recording_hotkeys_use_the_per_user_destination_and_no_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("My takes");
        let mut studio = ObsController::new(MockBackend::default());
        studio.create_scene("Test").unwrap();
        studio.set_recording_directory(&target);
        studio
            .set_hotkey("start_recording", vec!["F8".into()])
            .unwrap();
        studio
            .set_hotkey("stop_recording", vec!["F9".into()])
            .unwrap();
        for _ in 0..2 {
            studio.trigger_hotkey("start_recording").unwrap();
            let file = studio.recording_status().unwrap().config.output_path;
            assert_eq!(file.parent(), Some(target.as_path()));
            studio.trigger_hotkey("stop_recording").unwrap();
        }
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 2);
        // Explicit replay folders take precedence. Otherwise keep replays with
        // the operator's recordings, including for the replay hotkey.
        for explicit in [None, Some(dir.path().join("Replay takes"))] {
            studio
                .configure_replay_to(15, 64, explicit.clone())
                .unwrap();
            let op = studio.backend().operations.last().unwrap();
            let (_, args) = op.split_once(':').unwrap();
            let args: Value = serde_json::from_str(args).unwrap();
            assert_eq!(
                args["directory"],
                json!(explicit.unwrap_or_else(|| target.join("Replays")))
            );
        }
        studio.set_recording_directory("relative");
        assert!(studio.trigger_hotkey("start_recording").is_err());
        assert!(studio.configure_replay_buffer(15, 64).is_err());
    }
}
