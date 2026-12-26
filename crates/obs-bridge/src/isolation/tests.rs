use super::*;

fn rate() -> Rate {
    Rate {
        width: 640,
        height: 360,
        base: [640, 360],
        num: 30,
        den: 1,
    }
}
fn cfg(path: PathBuf) -> RecordingConfig {
    RecordingConfig {
        output_path: path,
        container: RecordingContainer::Mkv,
        encoder: VideoEncoder::X264,
        audio_tracks: vec![1, 3, 6],
        fps: 30,
        resolution: [640, 360],
    }
}

#[test]
fn isolated_stop_targets_one_current_feed_and_keeps_prior_frames() -> Result<()> {
    let root = tempfile::tempdir()?;
    let id = Uuid::new_v4();
    let path = root.path().join(format!("{id}.mkv"));
    std::fs::write(&path, b"synthetic master")?;
    let selected: Vec<_> = [1, 2]
        .into_iter()
        .map(|n: u8| Selected {
            id: format!("source-{n}"),
            name: format!("Angle {n}"),
            role: Role::Angle,
            key: Some(u64::from(n)),
            address: 0,
            number: n,
        })
        .collect();
    let files = Files::create(&pick::Plan {
        id,
        path,
        selected: selected.clone(),
        width: 1280,
        scratch: 1,
    })?;
    let now = Instant::now();
    let mut run = Session {
        views: selected.iter().cloned().map(Camera::new).collect(),
        job: Job {
            id,
            started: Utc::now(),
            selected,
            count: 2,
            files,
            rate: rate(),
            tracks: vec![1, 3],
            scratch: 1,
            limit: 1280,
        },
        history: Default::default(),
        since: now,
        next: now,
        recheck: now,
        stopping: false,
    };
    let samples = Samples {
        first: 2_000_000_000,
        last: 2_966_666_666,
        pts: 966_666_666,
        count: 30,
        invalid: 0,
    };
    let at = samples.first + 500_000_000;
    assert!(run.stop_feed(Uuid::new_v4(), 1, at).is_err());
    assert!(run.stop_feed(id, 3, at).is_err());
    assert!(run.views.iter().all(Camera::pending));
    run.stop_feed(id, 2, at)?;
    assert!(run.stop_feed(id, 2, at + 300_000_000).is_err());
    assert!(run.views[0].pending());
    assert_eq!(run.views[1].cutoff, Some(at));
    assert_eq!(run.summary()["feeds"][1]["state"], "stopped");
    assert_eq!(run.summary()["missing"], 0);
    assert_eq!(run.summary()["active"], true);
    // Simulate two successful drains where the second muxer also flushed
    // black tail frames. Never expose frames past the operator's cutoff.
    for view in &mut run.views {
        std::fs::write(
            run.job.files.angle(view.selected.number),
            b"synthetic layer",
        )?;
        view.samples = samples;
        view.verified = Some(
            run.job
                .files
                .media(&run.job.files.angle(view.selected.number))?,
        );
        view.encoded = [640, 360];
        view.original = [640, 360];
    }
    let doc = journal::Receipt::build(&run.job, samples, Default::default(), &run.views)?;
    let session = doc.export(&run.job.files)?;
    assert_eq!(session["layers"][1]["duration"], 0.5);
    assert_eq!(session["layers"][1]["clips"][0]["duration"], 0.5);
    assert_eq!(session["layers"][0]["duration"], session["duration"]);
    assert_eq!(session["omissions"][0]["reason"], views::OPERATOR_STOP);
    assert_eq!(session["omissions"][0]["start"], 0.5);
    let angle = run.job.files.angle(1);
    std::fs::write(&angle, b"another picture")?;
    let changed = doc.export(&run.job.files)?;
    assert_eq!(changed["layers"].as_array().unwrap().len(), 1);
    assert_eq!(changed["layers"][0]["sourceId"], "source-2");
    assert!(changed["omissions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["name"] == "Angle 1" && o["reason"].as_str().unwrap().contains("changed")));
    Ok(())
}

#[test]
fn isolated_journal_is_sibling_only_and_never_blesses_unfinished_master() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let id = Uuid::new_v4();
    let path = dir.path().join(format!("{id}.mkv"));
    std::fs::write(&path, b"synthetic master")?;
    let plan = pick::Plan {
        id,
        path: path.clone(),
        selected: vec![],
        width: 1280,
        scratch: 1,
    };
    let files = Files::create(&plan)?;
    assert!(Files::create(&plan).is_err());
    let samples = Samples {
        first: 1_000_000_000,
        last: 1_966_666_667,
        pts: 966_666_667,
        count: 30,
        invalid: 0,
    };
    let job = Job {
        id,
        selected: vec![],
        limit: 1280,
        scratch: 1,
        count: 0,
        tracks: vec![1, 3, 6],
        started: Utc::now(),
        rate: rate(),
        files,
    };
    let doc = journal::Receipt::build(&job, samples, Default::default(), &[])?;
    job.files.save(&doc)?;
    assert!(job.files.save(&doc).is_err());
    let controller = ObsController::new(MockBackend::default());
    assert!(isolated_session(dir.path(), id, controller.recording_gate()).is_err());
    let receipt = json!({"format_version":"1.0","backend":"libobs","recording":cfg(path.clone()),
        "started_utc":job.started,"stopped_utc":job.started+chrono::Duration::seconds(1),"duration_ms":1000});
    std::fs::write(
        path.with_extension("studio.json"),
        serde_json::to_vec(&receipt)?,
    )?;
    let opened = isolated_session(dir.path(), id, controller.recording_gate())?;
    assert_eq!(opened["program"]["path"], json!(path));
    assert_eq!(opened["program"]["audioTracks"], json!([1, 3, 6]));
    let foreign = Uuid::new_v4();
    assert!(isolated_session(dir.path(), foreign, controller.recording_gate())?.is_null());
    std::fs::write(&path, b"another recorder")?;
    assert!(isolated_session(dir.path(), id, controller.recording_gate()).is_err());
    std::fs::write(&path, b"synthetic master")?;
    assert!(isolated_session(dir.path(), id, controller.recording_gate()).is_ok());
    let mut tampered = serde_json::to_value(&doc)?;
    tampered["master"] = json!("C:\\foreign.mkv");
    std::fs::write(
        job.files.folder.join("capture.json"),
        serde_json::to_vec(&tampered)?,
    )?;
    assert!(isolated_session(dir.path(), id, controller.recording_gate()).is_err());
    Ok(())
}

#[cfg(windows)]
fn solid_bmp(path: &Path, bgr: [u8; 3]) -> Result<()> {
    // Uncompressed 24-bit pixels with a four-byte aligned row length.
    let pixels = 320 * 180;
    let mut bytes = vec![0u8; 54];
    bytes[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, 54 + pixels * 3),
        (10, 54),
        (14, 40),
        (18, 320),
        (22, 180),
        (34, pixels * 3),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&24u16.to_le_bytes());
    bytes.extend_from_slice(&bgr.repeat(pixels));
    std::fs::write(path, bytes)?;
    Ok(())
}

#[cfg(windows)]
fn verifies_red_only(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new(
        std::env::var_os("LOGICCUT_TEST_FFMPEG").unwrap_or_else(|| "ffmpeg.exe".into()),
    )
    .creation_flags(0x08000000)
    .args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-i",
    ])
    .arg(path)
    .args([
        "-an",
        "-vf",
        "scale=1:1,format=rgb24",
        "-f",
        "rawvideo",
        "-",
    ])
    .output()?;
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let pixels = &output.stdout;
    assert_eq!(pixels.len() % 3, 0);
    assert!(
        pixels
            .chunks_exact(3)
            .any(|p| p[0] > p[1].saturating_add(60)),
        "The approved red source did not render"
    );
    assert!(
        !pixels
            .chunks_exact(3)
            .any(|p| p[1] > p[0].saturating_add(60)),
        "The replacement green file leaked into the separate feed"
    );
    Ok(())
}

#[cfg(windows)]
fn exercise_source_change(
    studio: &mut ObsController<LibObsBackend>,
    folder: &Path,
    scene: &SceneInfo,
    plate: &SceneItem,
    angle: &SceneItem,
) -> Result<()> {
    let original = folder.join("red.bmp");
    let replacement = folder.join("green.bmp");
    solid_bmp(&original, [12, 12, 240])?;
    solid_bmp(&replacement, [12, 239, 12])?;
    let image = studio.add_source(
        &scene.id,
        "Still",
        SourceKind::Image,
        json!({"file":original,"unload":false}),
    )?;
    let id = Uuid::new_v4();
    let config = cfg(folder.join(format!("{id}.mkv")));
    let b = studio.backend();
    tick(studio, 160);
    let picks = b.isolated_choices(studio.scenes(), studio.program_id(), 1)?;
    let consent: Vec<_> = picks["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            !row["approval"].is_null()
                && [&angle.source.id, &plate.source.id, &image.source.id]
                    .iter()
                    .any(|source| row["id"].as_str() == Some(source.as_str()))
        })
        .map(|row| row["id"].clone())
        .collect();
    assert!(
        consent.contains(&json!(angle.source.id)),
        "The cropped camera requires explicit consent"
    );
    let request: IsolatedSelection = serde_json::from_value(json!({"token":picks["token"],
       "sources":[angle.source.id,image.source.id],"clean":plate.source.id,"width":960,
       "hidden":consent,"scratchBus":1}))?;
    b.prepare_isolated(request, studio.scenes(), studio.program_id(), &config)?;
    studio.start_recording(config)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        tick(studio, 100);
        let current = studio.backend().isolated_status();
        if current["recording"] == 3 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Could not start source-change test: {current}"
        );
    }
    tick(studio, 750);
    assert!(studio
        .backend()
        .stop_isolated_feed(Uuid::new_v4(), 1)
        .is_err());
    assert!(studio.backend().stop_isolated_feed(id, 4).is_err());
    // A color edit is safe, a native file replacement requires new consent.
    studio.update_source_settings(
        &scene.name,
        &angle.source.name,
        json!({"color":0xFF4499DDu32}),
        false,
    )?;
    assert_eq!(studio.backend().isolated_status()["recording"], 3);
    studio.update_source_settings(
        &scene.name,
        &image.source.name,
        json!({"file":replacement}),
        false,
    )?;
    // Revocation precedes the update itself. No capture-owner tick here.
    let changed = studio.backend().isolated_status();
    assert_eq!(changed["recording"], 2);
    assert_eq!(changed["feeds"][2]["issue"], views::REPLACED);
    let stopped = studio.backend().stop_isolated_feed(id, 2)?;
    assert_eq!(stopped["recording"], 1);
    assert!(studio.backend().stop_isolated_feed(id, 2).is_err());
    tick(studio, 1000);
    let still = studio.backend().isolated_status();
    assert_eq!(still["feeds"][1]["state"], "stopped");
    assert_eq!(still["feeds"][0]["state"], "recording");
    assert!(studio.recording_status().unwrap().active);
    studio.stop_recording()?.ensure_finished()?;
    let doc = isolated_session(folder, id, studio.recording_gate())?;
    let layers = doc["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 2, "{}", doc["omissions"]);
    let end = doc["duration"].as_f64().unwrap();
    for (row, reason) in layers.iter().zip([views::OPERATOR_STOP, views::REPLACED]) {
        let file = Path::new(row["path"].as_str().unwrap());
        let stop = row["start"].as_f64().unwrap() + row["duration"].as_f64().unwrap();
        assert!(stop < end - 0.4);
        assert!(doc["omissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["reason"] == reason && o["name"] == row["name"]));
        probe(file, 1, [320, 180])?;
        if row["sourceId"] == image.source.id {
            verifies_red_only(file)?;
        }
    }
    assert_eq!(layers[1]["sourceId"], image.source.id);
    assert_eq!(doc["clean"]["sourceId"], plate.source.id);
    Ok(())
}

#[cfg(windows)]
fn probe(path: &Path, expected_tracks: usize, expected_size: [u32; 2]) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new(
        std::env::var_os("LOGICCUT_TEST_FFPROBE").unwrap_or_else(|| "ffprobe.exe".into()),
    )
    .creation_flags(0x08000000)
    .args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-count_frames",
        "-show_entries",
        "format=duration:stream=codec_type,codec_name,width,height,nb_read_frames",
        "-of",
        "json",
    ])
    .arg(path)
    .output()?;
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: Value = serde_json::from_slice(&output.stdout)?;
    let streams = data["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["width"], expected_size[0]);
    assert_eq!(video["height"], expected_size[1]);
    assert!(
        video["nb_read_frames"]
            .as_str()
            .unwrap()
            .parse::<u32>()
            .unwrap()
            >= 12
    );
    assert_eq!(
        streams.iter().filter(|s| s["codec_name"] == "aac").count(),
        expected_tracks
    );
    eprintln!("Isolated recording proof {data}");
    Ok(())
}

#[cfg(windows)]
fn tick(studio: &ObsController<LibObsBackend>, millis: u64) {
    let end = Instant::now() + Duration::from_millis(millis);
    while Instant::now() < end {
        studio
            .backend()
            .tick_isolated(studio.scenes(), studio.program_id());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "One native verification slot. Synthetic colors and images only with libobs, x264, FFprobe and FFmpeg."]
fn isolated_native_angles_survive_one_failed_writer_and_keep_master() -> Result<()> {
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }
    let sandbox = tempfile::tempdir()?;
    let mut paths = ffi::ObsRuntimePaths::discover()?;
    let cwd = sandbox.path().join("cwd");
    let folder = sandbox.path().join("recordings");
    std::fs::create_dir(&cwd)?;
    std::fs::create_dir(&folder)?;
    let restore = Restore(std::env::current_dir()?);
    std::env::set_current_dir(&cwd)?;
    paths.plugins.retain(|p| {
        matches!(
            p.name.as_str(),
            "obs-ffmpeg" | "obs-x264" | "image-source" | "obs-outputs"
        )
    });
    let mut studio = ObsController::new(LibObsBackend::new(paths)?);
    studio.backend_mut().features.encoder.auto_remux = false;
    let set = studio.create_scene("Studio")?;
    let plate = studio.add_source(
        &set.id,
        "Background",
        SourceKind::Color,
        json!({"width":640,"height":360,"color":0xFF884822u32}),
    )?;
    let camera = studio.add_source(
        &set.id,
        "Camera",
        SourceKind::Color,
        json!({"width":320,"height":180,"color":0xFF2277EDu32}),
    )?;
    let other = studio.create_scene("Cutaway")?;
    let hidden = studio.add_source(
        &other.id,
        "Second camera",
        SourceKind::Color,
        json!({"width":320,"height":180,"color":0xFF449944u32}),
    )?;
    studio.select_scene(&set.id)?;
    let id = Uuid::new_v4();
    let config = cfg(folder.join(format!("{id}.mkv")));
    let selection = |s: &ObsController<LibObsBackend>, consent: bool| -> Result<()> {
        let b = s.backend();
        let choices = b.isolated_choices(s.scenes(), s.program_id(), 1)?;
        let request: IsolatedSelection = serde_json::from_value(json!({"token":choices["token"],
            "sources":[camera.source.id,hidden.source.id],"clean":plate.source.id,"width":1280,
            "hidden":if consent{vec![&hidden.source.id]}else{vec![]},"scratchBus":1}))?;
        b.prepare_isolated(request, s.scenes(), s.program_id(), &config)
    };
    assert!(selection(&studio, false).is_err());
    assert!(studio.recording_status().is_none());
    selection(&studio, true)?;
    for scene in studio.scenes() {
        assert!(studio.backend().isolated_scene_in_use(scene));
    }
    studio.start_recording(config.clone())?;
    for scene in studio.scenes() {
        assert!(studio.backend().isolated_scene_in_use(scene));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        tick(&studio, 100);
        let status = studio.backend().isolated_status();
        if status["recording"] == 3 {
            break;
        }
        assert!(Instant::now() < deadline, "Start failed: {status}");
    }
    tick(&studio, 450);
    let mut moved = camera.transform.clone();
    moved.pos = [64., 48.];
    moved.crop.left = 8;
    studio.set_transform(&camera.id, moved)?;
    studio.add_marker("First move")?;
    tick(&studio, 350);
    studio.select_scene(&other.id)?;
    tick(&studio, 350);
    studio.select_scene(&set.id)?;
    {
        let state = studio.backend().isolation.borrow();
        let run = state.running.as_ref().unwrap();
        assert!(run.views[2].selected.id == hidden.source.id);
        run.views[2].inject_writer_failure()?;
    }
    tick(&studio, 600);
    assert!(studio.recording_status().unwrap().active);
    assert_eq!(studio.backend().isolated_status()["missing"], 1);
    assert!(isolated_session(&folder, id, studio.recording_gate())?.is_null());
    let done = studio.stop_recording()?;
    done.ensure_finished()?;
    for scene in studio.scenes() {
        assert!(!studio.backend().isolated_scene_in_use(scene));
    }
    let receipt = isolated_session(&folder, id, studio.recording_gate())?;
    assert_eq!(receipt["format"], "logiccut.isolated/1");
    assert_eq!(receipt["program"]["audioTracks"], json!([1, 3, 6]));
    assert_eq!(receipt["markers"][0]["name"], "First move");
    assert!(receipt["cuts"].as_array().unwrap().len() >= 3);
    assert!(receipt["omissions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["name"] == "Second camera"));
    assert_eq!(receipt["layers"].as_array().unwrap().len(), 1);
    let clips = receipt["layers"][0]["clips"].as_array().unwrap();
    assert!(clips.iter().any(|v| v["visible"] == false));
    assert!(
        clips
            .iter()
            .any(|v| v["crop"]["left"] == 8
                && v["x"].as_f64().is_some_and(|x| (x - 64.).abs() < 1.0)),
        "{clips:?}"
    );
    for v in clips {
        assert_eq!(v["mute"], true)
    }
    let master = PathBuf::from(receipt["program"]["path"].as_str().unwrap());
    let clean = PathBuf::from(receipt["clean"]["path"].as_str().unwrap());
    let isolated = PathBuf::from(receipt["layers"][0]["path"].as_str().unwrap());
    assert_eq!(master, config.output_path);
    assert_ne!(master, clean);
    assert_ne!(clean, isolated);
    let firsts = [
        &receipt["program"],
        &receipt["clean"],
        &receipt["layers"][0],
    ];
    let origin = firsts[0]["firstNs"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    for track in firsts {
        let stamp = track["firstNs"].as_str().unwrap().parse::<u64>().unwrap();
        let delta = track["start"].as_f64().unwrap() - track["in"].as_f64().unwrap();
        let expected = (stamp as i128 - origin as i128) as f64 / 1e9;
        assert!((delta - expected).abs() < 0.000001);
    }
    probe(&master, 3, [640, 360])?;
    probe(&clean, 1, [640, 360])?;
    probe(&isolated, 1, [320, 180])?;
    let len = std::fs::metadata(&master)?.len();
    std::fs::rename(&isolated, isolated.with_extension("backup"))?;
    let available = isolated_session(&folder, id, studio.recording_gate())?;
    assert!(available["layers"].as_array().unwrap().is_empty());
    assert_eq!(std::fs::metadata(&master)?.len(), len);
    exercise_source_change(&mut studio, &folder, &set, &plate, &camera)?;
    let ordinary = cfg(folder.join("ordinary.mkv"));
    studio.start_recording(ordinary.clone())?;
    assert!(studio.backend().isolated_status().is_null());
    std::thread::sleep(Duration::from_millis(800));
    studio.stop_recording()?.ensure_finished()?;
    assert!(ordinary.manifest_path().exists());
    drop(studio);
    drop(restore);
    assert_eq!(std::fs::read_dir(cwd)?.count(), 0);
    Ok(())
}
