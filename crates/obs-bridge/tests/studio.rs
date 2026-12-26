use obs_bridge::*;
use serde_json::json;

fn studio() -> ObsController<MockBackend> {
    ObsController::new(MockBackend::default())
}
fn config(dir: &tempfile::TempDir) -> RecordingConfig {
    RecordingConfig {
        output_path: dir.path().join("episode.mkv"),
        container: RecordingContainer::Mkv,
        encoder: VideoEncoder::X264,
        audio_tracks: (1..=6).collect(),
        fps: 30,
        resolution: [1920, 1080],
    }
}
#[test]
fn scene_and_source_inventory_covers_every_kind() {
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    for (n, kind) in [
        SourceKind::CameraDshow,
        SourceKind::DroidCam,
        SourceKind::DisplayCapture,
        SourceKind::WindowCapture,
        SourceKind::Browser,
        SourceKind::Media,
        SourceKind::Image,
        SourceKind::Color,
        SourceKind::Text,
        SourceKind::AudioInput,
        SourceKind::AudioOutput,
        SourceKind::Custom("custom_input".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let item = c
            .add_source(
                &scene.id,
                &format!("Source {n}"),
                kind.clone(),
                json!({"device":"fixture"}),
            )
            .unwrap();
        assert_eq!(item.source.kind, kind);
        assert_eq!(item.source.settings["device"], "fixture");
        assert!(!item.source.kind.obs_id().is_empty());
    }
    assert_eq!(c.list_scenes()[0].items.len(), 12);
    assert_eq!(c.backend().scenes[&scene.id].items.len(), 12);
    assert!(c.create_scene("Main").is_err());
    assert!(c.create_scene(" ").is_err());
    assert!(c
        .add_source("missing", "x", SourceKind::Color, json!({}))
        .is_err());
    assert!(c
        .add_source(&scene.id, "Source 0", SourceKind::Color, json!({}))
        .is_err());
    assert!(c
        .add_source(&scene.id, "bad", SourceKind::Color, json!([]))
        .is_err());
}
#[test]
fn transforms_cover_all_fields_and_reject_invalid_values() {
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    let item = c
        .add_source(&scene.id, "Camera", SourceKind::CameraDshow, json!({}))
        .unwrap();
    let t = TransformSpec {
        pos: [125., 42.],
        scale: [0.5, -0.5],
        rot: 15.,
        crop: Crop {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4,
        },
        bounds: [640., 360.],
        bounds_type: BoundsType::ScaleInner,
        visible: false,
        order: 0,
    };
    assert_eq!(c.set_transform(&item.id, t.clone()).unwrap().transform, t);
    assert_eq!(c.backend().scenes[&scene.id].items[0].transform, t);
    for bad in [
        TransformSpec {
            scale: [0., 1.],
            ..t.clone()
        },
        TransformSpec {
            rot: f32::NAN,
            ..t.clone()
        },
        TransformSpec {
            order: -1,
            ..t.clone()
        },
        TransformSpec {
            bounds: [-1., 20.],
            ..t.clone()
        },
    ] {
        assert!(c.set_transform(&item.id, bad).is_err());
    }
    assert!(c.set_transform("missing", t).is_err());
}
#[test]
fn filters_cover_every_mapping_and_settings() {
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    let item = c
        .add_source(&scene.id, "Camera", SourceKind::CameraDshow, json!({}))
        .unwrap();
    for (n, kind) in [
        FilterKind::Lut,
        FilterKind::ColorCorrection,
        FilterKind::ChromaKey,
        FilterKind::NoiseSuppress,
        FilterKind::Compressor,
        FilterKind::CropPad,
        FilterKind::Custom("rvm_filter".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let f = FilterSpec {
            name: format!("Filter {n}"),
            kind,
            settings: json!({"amount":0.7}),
        };
        assert!(!f.kind.obs_id().is_empty());
        c.add_filter(&item.source.id, f).unwrap();
    }
    assert_eq!(c.list_scenes()[0].items[0].source.filters.len(), 7);
    assert_eq!(
        c.backend().scenes[&scene.id].items[0].source.filters[0].settings["amount"],
        0.7
    );
    assert!(c
        .add_filter(
            &item.source.id,
            FilterSpec {
                name: "Filter 0".into(),
                kind: FilterKind::Lut,
                settings: json!({})
            }
        )
        .is_err());
}
#[test]
fn all_six_track_masks_and_audio_validation() {
    for mask in 0..64u32 {
        let tracks = (1..=6u8)
            .filter(|i| mask & (1 << (i - 1)) != 0)
            .collect::<Vec<_>>();
        assert_eq!(tracks_to_mask(&tracks).unwrap(), mask);
    }
    for bad in [vec![0], vec![7], vec![1, 1], vec![255]] {
        assert!(tracks_to_mask(&bad).is_err());
    }
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    let item = c
        .add_source(&scene.id, "Mic", SourceKind::AudioInput, json!({}))
        .unwrap();
    let audio = AudioTrackConfig {
        tracks: vec![1, 2, 3, 4, 5, 6],
        volume_db: -6.,
        muted: true,
        sync_offset_ms: 125,
    };
    c.set_audio_tracks(&item.source.id, audio.clone()).unwrap();
    assert_eq!(c.backend().scenes[&scene.id].items[0].source.audio, audio);
    assert!((audio.linear_volume() - 0.5011872).abs() < 0.00001);
    for bad in [
        AudioTrackConfig {
            volume_db: f32::NAN,
            ..audio.clone()
        },
        AudioTrackConfig {
            volume_db: 27.,
            ..audio.clone()
        },
        AudioTrackConfig {
            sync_offset_ms: i64::MAX,
            ..audio.clone()
        },
    ] {
        assert!(c.set_audio_tracks(&item.source.id, bad).is_err());
    }
}
#[test]
fn recording_sidecar_contains_complete_schema_valid_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    let item = c
        .add_source(
            &scene.id,
            "DroidCam",
            SourceKind::DroidCam,
            json!({"port":4747}),
        )
        .unwrap();
    c.add_filter(
        &item.source.id,
        FilterSpec {
            name: "Key".into(),
            kind: FilterKind::ChromaKey,
            settings: json!({"key_color_type":"green"}),
        },
    )
    .unwrap();
    c.set_track_name(2, "Presenter ISO").unwrap();
    let cfg = config(&dir);
    let start = c.start_recording(cfg.clone()).unwrap();
    assert!(start.active);
    assert!(c.start_recording(cfg.clone()).is_err());
    c.add_marker("Good take").unwrap();
    let stop = c.stop_recording().unwrap();
    assert!(!stop.active);
    assert!(stop.stopped_utc.unwrap() >= start.started_utc);
    assert_eq!(
        c.recording_status().unwrap().manifest_path,
        stop.manifest_path
    );
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(stop.manifest_path.unwrap()).unwrap()).unwrap();
    let schema = serde_json::to_value(schemars::schema_for!(StudioManifest)).unwrap();
    jsonschema::validator_for(&schema)
        .unwrap()
        .validate(&raw)
        .unwrap();
    let manifest: StudioManifest = serde_json::from_value(raw).unwrap();
    assert_eq!(manifest.format_version, "1.0");
    assert_eq!(manifest.backend, "mock");
    assert_eq!(manifest.recording.audio_tracks, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(manifest.track_names[&2], "Presenter ISO");
    assert_eq!(manifest.markers[0].label, "Good take");
    assert!(manifest.markers[0].offset_ms <= manifest.duration_ms);
    assert_eq!(manifest.scenes.len(), 1);
    assert_eq!(manifest.sources[0].filters.len(), 1);
    assert!(
        !cfg.output_path.exists(),
        "mock never pretends to write media"
    );
    assert!(c.stop_recording().is_err());
    assert!(c.add_marker("Late").is_err());
    assert!(
        c.start_recording(cfg).is_err(),
        "cannot overwrite an existing sidecar"
    );
}
#[test]
fn a_details_file_that_cannot_be_written_never_blocks_the_next_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = studio();
    c.create_scene("Main").unwrap();
    let cfg = config(&dir);
    c.start_recording(cfg.clone()).unwrap();
    std::fs::write(cfg.manifest_path(), "existing data").unwrap();
    let stopped = c.stop_recording().unwrap();
    assert!(!stopped.active && stopped.manifest_path.is_none());
    let told = c.notices().last().unwrap().clone();
    assert!(told.problem && told.text.contains("The recording itself is not affected"));
    assert_eq!(
        std::fs::read_to_string(cfg.manifest_path()).unwrap(),
        "existing data"
    );
    // Stop tries again without stopping the engine twice.
    std::fs::remove_file(cfg.manifest_path()).unwrap();
    assert!(c.stop_recording().unwrap().manifest_path.unwrap().exists());
    let stops = |c: &ObsController<MockBackend>| {
        let done = c.backend().operations.iter();
        done.filter(|&s| s == "stop_recording").count()
    };
    assert_eq!(stops(&c), 1);

    let take = |name: &str| RecordingConfig {
        output_path: dir.path().join(name),
        ..cfg.clone()
    };
    // Blocked for good: the next recording starts, and the file in the way stays.
    c.start_recording(take("two.mkv")).unwrap();
    std::fs::write(take("two.mkv").manifest_path(), "in the way").unwrap();
    c.stop_recording().unwrap();
    c.start_recording(take("three.mkv")).unwrap();
    assert!(c.stop_recording().unwrap().manifest_path.unwrap().exists());
    let kept = std::fs::read_to_string(take("two.mkv").manifest_path()).unwrap();
    assert_eq!(kept, "in the way");
    assert_eq!(c.notices().len(), 2, "each loss is told once");
}
fn over(output: &str) -> EndedOutput {
    EndedOutput {
        output: output.into(),
        label: None,
        requested: false,
        was_live: true,
        disconnected: false,
        drive_full: false,
        saving: false,
        file_bytes: 1000,
        at: std::time::Instant::now(),
        utc: chrono::Utc::now(),
    }
}
#[test]
fn a_recording_that_ends_by_itself_is_over_and_the_person_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = studio();
    c.create_scene("Main").unwrap();
    let take = |name: &str| RecordingConfig {
        output_path: dir.path().join(name),
        container: RecordingContainer::Mkv,
        ..config(&dir)
    };
    c.start_recording(take("one.mkv")).unwrap();
    c.settle_outputs();
    assert!(c.recording_status().unwrap().active && c.notices().is_empty());

    let at = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(400));
    c.backend_mut().events = vec![OutputEvent::Ended(EndedOutput {
        drive_full: true,
        at,
        ..over("recording")
    })];
    c.settle_outputs();
    let status = c.recording_status().unwrap();
    assert!(!status.active, "Studio no longer says that it records");
    assert!(status.duration_ms < 300, "the length ends with the file");
    assert!(status.manifest_path.unwrap().exists());
    let told = &c.notices()[0].text;
    assert!(
        told.contains("drive is full") && told.contains("only the first part is saved"),
        "{told}"
    );
    // Stop can be on its way already. It is not a second problem.
    assert!(!c.stop_recording().unwrap().active);
    assert!(c.stop_recording().is_err());

    for (file, bytes, words) in [
        ("two.mkv", 0, "nothing was saved"),
        ("three.mov", 1000, "may not open"),
    ] {
        let mut next = take(file);
        if file.ends_with("mov") {
            next.container = RecordingContainer::Mov;
        }
        c.start_recording(next).unwrap();
        c.backend_mut().events = vec![OutputEvent::Ended(EndedOutput {
            file_bytes: bytes,
            ..over("recording")
        })];
        c.settle_outputs();
        let told = &c.notices().last().unwrap().text;
        assert!(told.contains(words) && told.contains("by itself"), "{told}");
    }
    // A stop that took too long and then ended is what the person asked for.
    let known = c.notices().len();
    c.start_recording(take("four.mkv")).unwrap();
    c.backend_mut().events = vec![OutputEvent::Ended(EndedOutput {
        requested: true,
        ..over("recording")
    })];
    c.settle_outputs();
    assert!(!c.recording_status().unwrap().active);
    assert_eq!(c.notices().len(), known);
}
#[test]
fn a_replay_buffer_or_stream_that_ends_by_itself_can_be_started_again() {
    let mut c = studio();
    c.configure_replay_buffer(20, 128).unwrap();
    c.start_replay_buffer().unwrap();
    c.save_replay(None).unwrap();
    c.backend_mut().events = vec![OutputEvent::Ended(EndedOutput {
        saving: true,
        ..over("replay_buffer")
    })];
    c.settle_outputs();
    assert_eq!(c.feature_status()["replay_buffer"]["active"], false);
    assert!(c.save_replay(None).is_err(), "a lost save is never silent");
    let told = c.notices().last().unwrap().text.clone();
    assert!(told.contains("The replay was not saved"), "{told}");
    c.start_replay_buffer().unwrap();

    for (was_live, disconnected, words) in [
        (false, false, "could not connect to Friend's channel"),
        (true, true, "lost the connection to Friend's channel"),
        (true, false, "stopped by itself"),
    ] {
        c.backend_mut().events = vec![OutputEvent::Ended(EndedOutput {
            label: Some("Friend's channel".into()),
            was_live,
            disconnected,
            ..over("destination:1")
        })];
        c.settle_outputs();
        let told = &c.notices().last().unwrap().text;
        assert!(told.contains(words), "{told}");
    }
    let ids: Vec<_> = c.notices().iter().map(|n| n.id).collect();
    assert_eq!(ids, [1, 2, 3, 4], "each has a number of its own");
}
#[test]
fn closing_ends_the_recording_and_reports_only_what_was_lost() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = studio();
    c.create_scene("Main").unwrap();
    c.start_recording(config(&dir)).unwrap();
    c.backend_mut().events = vec![OutputEvent::ReplaySaved];
    assert!(c.finish_outputs(45).is_empty());
    assert!(c
        .recording_status()
        .unwrap()
        .manifest_path
        .unwrap()
        .exists());
    let asked = |s: &String| s.starts_with("finish_replay") && s.contains("45");
    assert!(c.backend().operations.iter().any(asked));

    // An old problem is not told a second time. A new one is.
    c.backend_mut().events = vec![OutputEvent::ReplayLost];
    c.settle_outputs();
    assert!(c.finish_outputs(45).is_empty());
}
/// A file can't be moved out of a temp folder on another drive. A temp folder that is
/// not there fails at the same step on every PC. The variables belong to the whole
/// process, so this test starts itself once more.
#[test]
fn stopping_a_recording_never_needs_the_temp_folder() {
    const FOLDER: &str = "LOGICCUT_TEST_RECORDINGS";
    if let Some(folder) = std::env::var_os(FOLDER) {
        let mut c = studio();
        c.create_scene("Main").unwrap();
        for name in ["first.mkv", "second.mkv"] {
            c.start_recording(RecordingConfig {
                output_path: std::path::Path::new(&folder).join(name),
                container: RecordingContainer::Mkv,
                encoder: VideoEncoder::X264,
                audio_tracks: vec![1],
                fps: 30,
                resolution: [1920, 1080],
            })
            .unwrap();
            c.stop_recording().unwrap();
        }
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let recordings = dir.path().join("recordings");
    let missing = dir.path().join("temp on another drive");
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stopping_a_recording_never_needs_the_temp_folder",
        ])
        .env(FOLDER, &recordings)
        .env("TEMP", &missing)
        .env("TMP", &missing)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let mut files: Vec<_> = std::fs::read_dir(&recordings)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["first.studio.json", "second.studio.json"]);
    assert!(!missing.exists());
}
/// This starts itself once more too, for the same reason.
#[test]
fn a_shortcut_records_into_the_folder_of_the_running_program() {
    if std::env::var_os("LOGICCUT_TEST_SHORTCUT").is_some() {
        let mut c = studio();
        c.create_scene("Main").unwrap();
        c.set_hotkey("start_recording", vec!["Ctrl+F9".into()])
            .unwrap();
        c.trigger_hotkey("start_recording").unwrap();
        c.stop_recording().unwrap();
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_shortcut_records_into_the_folder_of_the_running_program",
        ])
        .env("LOGICCUT_TEST_SHORTCUT", "1")
        .env("LOGICCUT_ARTIFACT_DIR", dir.path())
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let recordings = std::fs::read_dir(dir.path().join("recordings")).unwrap();
    assert_eq!(recordings.count(), 1);
}
#[test]
fn recording_validation_and_path_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let good = config(&dir);
    good.validate().unwrap();
    for path in [
        "/record.mkv",
        "//?/D:/record.mkv",
        "D:/",
        "relative.mkv",
        "C:relative.mkv",
        "//server/share/record.mkv",
        "C:/../record.mkv",
        "C:/file:stream.mkv",
        "C:/folder./record.mkv",
        "🌊/clip.mkv",
    ] {
        assert!(
            RecordingConfig {
                output_path: path.into(),
                ..good.clone()
            }
            .validate()
            .is_err(),
            "{path}"
        );
    }
    // Studio saves beside itself, and it can be on any drive.
    for path in ["D:/record.mkv", r"q:\Videos\Aufnahme für mich\take.mkv"] {
        RecordingConfig {
            output_path: path.into(),
            ..good.clone()
        }
        .validate()
        .unwrap();
    }
    for bad in [
        RecordingConfig {
            fps: 0,
            ..good.clone()
        },
        RecordingConfig {
            resolution: [1919, 1080],
            ..good.clone()
        },
        RecordingConfig {
            audio_tracks: vec![],
            ..good.clone()
        },
        RecordingConfig {
            container: RecordingContainer::HybridMp4,
            ..good.clone()
        },
    ] {
        assert!(bad.validate().is_err());
    }
    let mut c = studio();
    assert!(c.start_recording(good).is_err());
    assert!(c.stop_recording().is_err());
}
#[test]
fn obs_collection_uses_importable_source_and_scene_shapes() {
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    let item = c
        .add_source(
            &scene.id,
            "Display",
            SourceKind::DisplayCapture,
            json!({"monitor":0}),
        )
        .unwrap();
    c.set_transform(
        &item.id,
        TransformSpec {
            pos: [320., 180.],
            visible: false,
            ..Default::default()
        },
    )
    .unwrap();
    c.set_audio_tracks(
        &item.source.id,
        AudioTrackConfig {
            tracks: vec![1, 6],
            sync_offset_ms: 20,
            ..Default::default()
        },
    )
    .unwrap();
    let collection = c.export_scene_collection();
    assert_eq!(collection["current_scene"], "Main");
    let sources = collection["sources"].as_array().unwrap();
    let source = sources.iter().find(|s| s["name"] == "Display").unwrap();
    assert_eq!(source["id"], "monitor_capture");
    assert_eq!(source["mixers"], 33);
    assert_eq!(source["sync"], 20_000_000);
    let scene = sources.iter().find(|s| s["id"] == "scene").unwrap();
    assert_eq!(scene["settings"]["items"][0]["pos"]["x"], 320.);
    assert_eq!(scene["settings"]["items"][0]["visible"], false);
    assert!(uuid::Uuid::parse_str(source["uuid"].as_str().unwrap()).is_ok());
    assert_eq!(scene["settings"]["items"][0]["source_uuid"], source["uuid"]);
}

#[test]
fn stack_order_stays_consistent_between_backend_models_and_export() {
    let mut c = studio();
    let scene = c.create_scene("Main").unwrap();
    let mut items = vec![];
    for name in ["Backdrop", "Presenter", "Overlay"] {
        items.push(
            c.add_source(&scene.id, name, SourceKind::Color, json!({}))
                .unwrap(),
        );
    }
    assert_eq!(
        items.iter().map(|i| i.transform.order).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    c.set_transform(
        &items[2].id,
        TransformSpec {
            order: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let scenes = c.list_scenes();
    assert_eq!(
        scenes[0]
            .items
            .iter()
            .map(|i| i.source.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Overlay", "Backdrop", "Presenter"]
    );
    assert_eq!(
        scenes[0]
            .items
            .iter()
            .map(|i| i.transform.order)
            .collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert_eq!(c.backend().scenes[&scene.id].items[0].id, items[2].id);
    let export = c.export_scene_collection();
    let scene = export["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "scene")
        .unwrap();
    assert_eq!(scene["settings"]["items"][0]["name"], "Overlay");
}
