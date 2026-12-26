//! A saved take with a program, two cameras and a title, then everything that
//! can go wrong with it on disk. No capture engine and no real media.
use super::*;
use std::fs;
use std::time::SystemTime;

#[path = "sample_tests.rs"]
mod sample_tests;

const FIRST: u64 = 2_000_000_000;
const HALF: u64 = 500_000_000;

struct Take {
    root: tempfile::TempDir,
    id: Uuid,
    program: PathBuf,
    folder: PathBuf,
}

fn place(x: f64) -> Value {
    json!({"x":x,"y":0.0,"w":320.0,"h":180.0,"rotation":0.0,"flip":false,
        "crop":{"left":0,"top":0,"right":0,"bottom":0},"order":1,"visible":true,"canvas":[640,360]})
}

fn history() -> Value {
    json!({"events":[
            {"ns":FIRST,"feed":1,"place":place(0.0),"art":null},
            {"ns":FIRST,"feed":2,"place":place(320.0),"art":null},
            {"ns":FIRST,"feed":3,"place":place(20.0),"art":0},
            {"ns":FIRST+HALF/2,"feed":1,"place":place(40.0),"art":null}],
        "cuts":[{"ns":FIRST,"scene":"scene-1"},{"ns":FIRST+HALF,"scene":"scene-2"}],
        "art":[{"kind":"title","text":"Golden hour","color":"#ffffff","size":48,"font":"Sans",
            "align":"left","background":"#000000","backgroundOpacity":0.0,"opacity":1.0}],
        "truncated":false})
}

impl Take {
    /// `lost` ends the second camera half a second in.
    fn new(lost: Option<&'static str>) -> Result<Self> {
        let root = tempfile::tempdir()?;
        let id = Uuid::new_v4();
        let program = root.path().join(format!("{id}.mkv"));
        fs::write(&program, b"program recording")?;
        let selected: Vec<_> = [(1, Role::Angle), (2, Role::Angle), (3, Role::Graphic)]
            .into_iter()
            .map(|(number, role)| Selected {
                id: format!("source-{number}"),
                name: format!("Layer {number}"),
                role,
                key: Some(1),
                address: 0,
                number,
            })
            .collect();
        let files = Files::create(&pick::Plan {
            id,
            path: program.clone(),
            selected: selected.clone(),
            width: 1280,
            scratch: 1,
        })?;
        let started = Utc::now();
        let samples = Samples {
            first: FIRST,
            last: FIRST + 966_666_666,
            pts: 966_666_666,
            count: 30,
            invalid: 0,
        };
        let mut views: Vec<_> = selected[..2].iter().cloned().map(Camera::new).collect();
        if let Some(reason) = lost {
            views[1].lose(FIRST + HALF, reason);
        }
        for view in &mut views {
            let angle = files.angle(view.selected.number);
            fs::write(&angle, format!("camera {} frames", view.selected.number))?;
            view.samples = samples;
            view.encoded = [640, 360];
            view.original = [640, 360];
            view.verified = Some(files.media(&angle)?);
        }
        let job = Job {
            id,
            started,
            selected,
            count: 2,
            files,
            rate: Rate {
                base: [640, 360],
                width: 640,
                height: 360,
                num: 30,
                den: 1,
            },
            tracks: vec![1, 3],
            scratch: 1,
            limit: 1280,
        };
        let doc =
            journal::Receipt::build(&job, samples, serde_json::from_value(history())?, &views)?;
        job.files.save(&doc)?;
        let config = json!({"output_path":program,"container":"mkv","encoder":"x264",
            "audio_tracks":[1,3],"fps":30,"resolution":[640,360]});
        fs::write(
            program.with_extension("studio.json"),
            serde_json::to_vec(
                &json!({"format_version":"1.0","backend":"libobs","recording":config,
                "started_utc":started,"stopped_utc":started+chrono::Duration::seconds(1),"duration_ms":1000}),
            )?,
        )?;
        Ok(Self {
            folder: job.files.folder.clone(),
            root,
            id,
            program,
        })
    }
    fn gate(&self) -> RecordingGate {
        ObsController::new(MockBackend::default()).recording_gate()
    }
    fn open(&self) -> Result<Value> {
        isolated_session(self.root.path(), self.id, self.gate())
    }
    fn recover(&self) -> Result<Value> {
        isolated_recovery(self.root.path(), self.id, self.gate())
    }
    fn journal(&self) -> PathBuf {
        self.folder.join("capture.json")
    }
    fn angle(&self, n: u8) -> PathBuf {
        self.folder.join(format!("feed-{n:02}.mkv"))
    }
    fn edit(&self, change: impl FnOnce(&mut Value)) -> Result<()> {
        let mut doc = serde_json::from_slice(&fs::read(self.journal())?)?;
        change(&mut doc);
        fs::write(self.journal(), serde_json::to_vec(&doc)?)?;
        Ok(())
    }
    fn media(&self) -> Vec<Vec<u8>> {
        [self.program.clone(), self.angle(1), self.angle(2)]
            .iter()
            .map(|p| fs::read(p).unwrap())
            .collect()
    }
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

/// Another file of the same length, with the first one's modification time.
fn swap(path: &Path) -> Vec<u8> {
    let (time, mut other) = (modified(path), fs::read(path).unwrap());
    fs::rename(path, path.with_extension("original")).unwrap();
    other.reverse();
    fs::write(path, &other).unwrap();
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
    assert_eq!(
        (modified(path), fs::metadata(path).unwrap().len()),
        (time, other.len() as u64)
    );
    other
}

fn names(doc: &Value) -> Vec<&str> {
    let rows = doc["layers"].as_array().unwrap();
    rows.iter().map(|l| l["name"].as_str().unwrap()).collect()
}

#[test]
fn isolated_replacement_with_the_same_size_and_time_is_never_the_original() -> Result<()> {
    let take = Take::new(None)?;
    assert_eq!(names(&take.open()?), ["Layer 1", "Layer 2", "Layer 3"]);
    // One changed camera is left out and named. The rest still open.
    let other = swap(&take.angle(2));
    let doc = take.open()?;
    assert_eq!(names(&doc), ["Layer 1", "Layer 3"]);
    let note = &doc["omissions"][0];
    assert_eq!(note["name"], "Layer 2");
    assert!(note["reason"].as_str().unwrap().contains("changed"));
    // A changed program cannot be lined up with anything.
    let program = swap(&take.program);
    assert_eq!(take.open().unwrap_err().to_string(), recover::PROGRAM);
    let offer = take.recover()?;
    assert_eq!(offer["reason"], recover::PROGRAM);
    assert_eq!(offer["programs"], json!([take.program]));
    assert_eq!(offer["feeds"], json!([take.angle(1)]));
    assert_eq!(offer["changed"], 1);
    // The panel names what it offers without reading the sentence.
    assert_eq!(offer["kind"], "replaced");
    assert_eq!(offer["names"], json!(["Layer 1"]));
    assert!(offer["startedUtc"].is_string());
    let states = |take: &Take| -> Vec<Value> {
        let rows = isolated_check(take.root.path(), take.id).unwrap();
        let rows = rows.as_array().unwrap();
        rows.iter().map(|r| r["state"].clone()).collect()
    };
    assert_eq!(states(&take), ["changed", "same", "changed"]);
    assert_eq!(states(&Take::new(None)?), ["same", "same", "same"]);
    assert_eq!(fs::read(&take.program)?, program);
    assert_eq!(fs::read(take.angle(2))?, other);
    assert_eq!(
        fs::read(take.program.with_extension("original"))?,
        b"program recording"
    );
    Ok(())
}

#[test]
fn isolated_take_opens_after_its_library_is_copied_and_from_older_versions() -> Result<()> {
    let take = Take::new(None)?;
    // A library move copies the bytes and restores each time.
    let moved = tempfile::tempdir()?;
    let relative = take.folder.strip_prefix(take.root.path()).unwrap();
    fs::create_dir_all(moved.path().join(relative))?;
    let manifest = take.program.with_extension("studio.json");
    for path in [
        take.program.clone(),
        manifest,
        take.journal(),
        take.angle(1),
        take.angle(2),
    ] {
        let to = moved
            .path()
            .join(path.strip_prefix(take.root.path()).unwrap());
        fs::write(&to, fs::read(&path)?)?;
        let file = fs::OpenOptions::new().write(true).open(&to)?;
        file.set_modified(modified(&path))?;
    }
    let doc = isolated_session(moved.path(), take.id, take.gate())?;
    assert_eq!(names(&doc), ["Layer 1", "Layer 2", "Layer 3"]);
    assert_eq!(doc["omissions"], json!([]));
    // Earlier takes saved a size and a time only.
    fs::remove_file(take.folder.join("samples.json"))?;
    assert_eq!(names(&take.open()?).len(), 3);
    Ok(())
}

#[test]
fn isolated_sample_reads_both_ends_and_the_middle_of_a_long_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("long.mkv");
    let len = (digest::BLOCK * digest::BLOCKS * 3) as usize;
    let mut data: Vec<u8> = (0..len).map(|n| (n % 251) as u8).collect();
    fs::write(&path, &data)?;
    let first = digest::sample(&path)?;
    assert_eq!(first, digest::sample(&path)?);
    let step = (len - digest::BLOCK as usize) / (digest::BLOCKS as usize - 1);
    for at in [0, step * 7 + 9, len - 1] {
        data[at] ^= 1;
        fs::write(&path, &data)?;
        assert_ne!(first, digest::sample(&path)?, "byte {at}");
        data[at] ^= 1;
    }
    Ok(())
}

#[test]
fn isolated_unusable_history_is_explained_and_leaves_every_file_alone() -> Result<()> {
    let take = Take::new(None)?;
    let (saved, media) = (fs::read(take.journal())?, take.media());
    let expect = |label: &str| {
        let history = fs::read(take.journal()).unwrap();
        let e = take.open().expect_err(label);
        assert_eq!(e.to_string(), recover::HISTORY, "{label}");
        let offer = take.recover().unwrap();
        assert_eq!(offer["reason"], recover::HISTORY, "{label}");
        assert_eq!(offer["feeds"], json!([take.angle(1), take.angle(2)]));
        assert_eq!(take.media(), media, "{label}");
        assert!(fs::read(take.journal()).unwrap() == history, "{label}");
        fs::write(take.journal(), &saved).unwrap();
        assert!(take.open().is_ok(), "{label}");
    };
    let raw: [(&str, Vec<u8>); 4] = [
        ("empty", vec![]),
        ("cut short", saved[..saved.len() / 2].to_vec()),
        ("not a history", b"[1,2,3]".to_vec()),
        ("oversized", {
            let mut big = saved.clone();
            big.resize(files::MAX_BYTES + 1, b' ');
            big
        }),
    ];
    for (label, bytes) in raw {
        fs::write(take.journal(), bytes)?;
        expect(label);
    }
    type Change = fn(&mut Value);
    let changes: [(&str, Change); 14] = [
        ("newer version", |d| d["version"] = json!(2)),
        ("another take", |d| d["id"] = json!(Uuid::new_v4())),
        ("unknown field", |d| d["path"] = json!("C:\\other.mkv")),
        ("another file type", |d| d["extension"] = json!("exe")),
        ("no frame rate", |d| d["rate"]["den"] = json!(0)),
        ("unknown mix", |d| d["tracks"] = json!([1, 9])),
        ("too many events", |d| {
            let row = d["history"]["events"][0].clone();
            let rows = (0..=layout::MAX_EVENTS as u64).map(|n| {
                let mut row = row.clone();
                row["ns"] = json!(FIRST + n);
                row
            });
            d["history"]["events"] = rows.collect();
        }),
        ("too many cuts", |d| {
            d["history"]["cuts"] = (0..1025u64)
                .map(|n| json!({"ns":FIRST+n,"scene":"scene-1"}))
                .collect()
        }),
        ("too many titles", |d| {
            let art = d["history"]["art"][0].clone();
            d["history"]["art"] = vec![art; 513].into();
        }),
        ("events out of order", |d| {
            d["history"]["events"].as_array_mut().unwrap().swap(0, 3)
        }),
        ("cuts out of order", |d| {
            d["history"]["cuts"].as_array_mut().unwrap().reverse()
        }),
        ("a scene Studio did not name", |d| {
            d["history"]["cuts"][1]["scene"] = json!("C:\\scene")
        }),
        ("a layer that was never chosen", |d| {
            d["history"]["events"][0]["feed"] = json!(9)
        }),
        ("a title that does not exist", |d| {
            d["history"]["events"][2]["art"] = json!(4)
        }),
    ];
    for (label, change) in changes {
        take.edit(change)?;
        expect(label);
    }
    Ok(())
}

#[test]
fn isolated_recovery_is_quiet_for_ordinary_takes_and_names_an_unsaved_layout() -> Result<()> {
    let take = Take::new(None)?;
    fs::remove_file(take.journal())?;
    assert!(take.open()?.is_null());
    let offer = take.recover()?;
    assert_eq!(offer["reason"], recover::UNSAVED);
    // Without the layout, Studio knows neither that it was never saved nor
    // that the files are the ones it recorded.
    for text in [recover::UNSAVED, recover::HISTORY] {
        assert!(text.contains("it can't check them against the original recording"));
        assert!(!text.contains("not saved") && !text.contains("were not changed"));
    }
    assert_eq!(offer["feeds"].as_array().unwrap().len(), 2);
    let other = isolated_recovery(take.root.path(), Uuid::new_v4(), take.gate())?;
    assert!(other.is_null());
    // The original program can be gone while its MP4 copy is still there.
    let take = Take::new(None)?;
    fs::remove_file(&take.program)?;
    assert_eq!(take.open().unwrap_err().to_string(), recover::GONE);
    fs::write(take.program.with_extension("mp4"), b"compatible copy")?;
    let offer = take.recover()?;
    assert_eq!(offer["kind"], "gone");
    assert_eq!(offer["feeds"].as_array().unwrap().len(), 2);
    // It has no original to be checked against, so it is not offered.
    assert_eq!(offer["programs"], json!([]));
    Ok(())
}

#[test]
fn isolated_recovery_waits_until_the_recording_has_finished() -> Result<()> {
    let take = Take::new(None)?;
    fs::remove_file(take.journal())?;
    for path in [
        take.program.clone(),
        take.program.with_extension("studio.json"),
    ] {
        fs::remove_file(path)?;
    }
    let mut studio = ObsController::new(MockBackend::default());
    studio.create_scene("Main")?;
    studio.start_recording(serde_json::from_value(
        json!({"output_path":take.program,"container":"mkv",
        "encoder":"x264","audio_tracks":[1],"fps":30,"resolution":[640,360]}),
    )?)?;
    let e = isolated_recovery(take.root.path(), take.id, studio.recording_gate()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "Finish this recording before opening its files."
    );
    studio.stop_recording()?;
    let offer = isolated_recovery(take.root.path(), take.id, studio.recording_gate())?;
    assert_eq!(offer["feeds"].as_array().unwrap().len(), 2);
    Ok(())
}

#[cfg(windows)]
#[test]
fn isolated_folder_that_points_elsewhere_is_never_followed() -> Result<()> {
    let take = Take::new(None)?;
    let far = tempfile::tempdir()?;
    let away = far.path().join("away");
    fs::rename(&take.folder, &away)?;
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&take.folder)
        .arg(&away)
        .output()?;
    assert!(made.status.success());
    assert!(take.angle(1).is_file(), "The link itself works");
    assert_eq!(take.open().unwrap_err().to_string(), recover::FOLDER);
    let offer = take.recover()?;
    assert_eq!(offer["reason"], recover::FOLDER);
    assert_eq!(offer["feeds"], json!([]));
    assert_eq!(fs::read(away.join("feed-01.mkv"))?, b"camera 1 frames");
    Ok(())
}

#[test]
fn isolated_disconnected_camera_keeps_the_program_and_every_other_layer() -> Result<()> {
    // One source is taken away mid-take. The other stays where it was.
    let scene = |ids: &[&str]| -> Vec<SceneInfo> {
        let items: Vec<_> = ids
            .iter()
            .map(|id| {
                json!({"id":format!("item-{id}"),"transform":TransformSpec::default(),
                    "source":{"id":id,"name":id,"kind":"color","settings":{},"filters":[],
                        "audio":AudioTrackConfig::default()}})
            })
            .collect();
        serde_json::from_value(json!([{"id":"scene-1","name":"Studio","items":items}])).unwrap()
    };
    let camera = |id: &str, key| Selected {
        id: id.into(),
        name: id.into(),
        role: Role::Angle,
        key,
        address: 0,
        number: 1,
    };
    let now = scene(&["source-1"]);
    assert_eq!(pick::departed(&now, &camera("source-1", None)), None);
    assert_eq!(
        pick::departed(&now, &camera("source-2", None)),
        Some(views::DISCONNECTED)
    );
    assert_eq!(
        pick::departed(&now, &camera("source-1", Some(1))),
        Some(views::REPLACED)
    );

    let whole = Take::new(None)?.open()?;
    let take = Take::new(Some(views::DISCONNECTED))?;
    let doc = take.open()?;
    assert_eq!(names(&doc), names(&whole));
    for key in ["duration", "cuts"] {
        assert_eq!(doc[key], whole[key]);
    }
    assert_eq!(
        doc["program"]["audioTracks"],
        whole["program"]["audioTracks"]
    );
    assert_eq!(doc["program"]["duration"], whole["program"]["duration"]);
    assert_eq!(doc["layers"][0]["clips"].as_array().unwrap().len(), 2);
    for (part, whole) in [(0, 0), (2, 2)].map(|(a, b)| (&doc["layers"][a], &whole["layers"][b])) {
        assert_eq!(part["duration"], whole["duration"]);
        assert_eq!(part["name"], whole["name"]);
    }
    let cut = &doc["layers"][1];
    assert_eq!(
        (&cut["start"], &cut["duration"]),
        (&json!(0.0), &json!(0.5))
    );
    let gaps = doc["omissions"].as_array().unwrap();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert_eq!(gaps[0]["name"], "Layer 2");
    assert_eq!(gaps[0]["reason"], views::DISCONNECTED);
    assert_eq!(gaps[0]["start"], 0.5);
    let end = gaps[0]["start"].as_f64().unwrap() + gaps[0]["duration"].as_f64().unwrap();
    assert!((end - doc["duration"].as_f64().unwrap()).abs() < 1e-6);
    Ok(())
}

#[test]
fn isolated_backup_with_rounded_file_times_is_still_the_original() -> Result<()> {
    let take = Take::new(None)?;
    for path in [take.program.clone(), take.angle(1), take.angle(2)] {
        let file = fs::OpenOptions::new().write(true).open(&path)?;
        let since = modified(&path)
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let even = Duration::from_secs(since.as_secs() / 2 * 2 - 2);
        file.set_modified(std::time::UNIX_EPOCH + even)?;
    }
    let doc = take.open()?;
    assert_eq!(names(&doc), ["Layer 1", "Layer 2", "Layer 3"]);
    assert_eq!(doc["omissions"], json!([]));
    // With no sample to compare, the time is all there is.
    fs::remove_file(take.folder.join("samples.json"))?;
    assert_eq!(take.open().unwrap_err().to_string(), recover::PROGRAM);
    Ok(())
}

#[cfg(windows)]
#[test]
fn isolated_busy_file_is_never_called_replaced() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let take = Take::new(None)?;
    let details = take.program.with_extension("studio.json");
    for path in [
        take.program.clone(),
        take.angle(2),
        take.journal(),
        details,
    ] {
        // A backup or a virus scanner can hold a file this way.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)?;
        let label = path.display();
        let e = take.open().expect_err("A reduced edit is never built");
        assert_eq!(e.to_string(), recover::BUSY, "{label}");
        let offer = take.recover()?;
        assert_eq!(offer["kind"], "busy", "{label}");
        assert_eq!(offer["changed"], 0, "{label}");
        // A saved edit learns that the files could not be compared.
        let rows = isolated_check(take.root.path(), take.id)?;
        if path == take.journal() {
            assert_eq!(rows, "unchecked", "{label}");
        } else if let Some(rows) = rows.as_array() {
            assert!(rows.iter().all(|r| r["state"] != "changed"), "{label}");
        }
        drop(held);
        assert_eq!(names(&take.open()?).len(), 3, "{label}");
        assert!(take.recover()?.is_null(), "{label}");
    }
    Ok(())
}

#[test]
fn isolated_take_whose_details_are_gone_still_has_a_time_to_be_named_by() -> Result<()> {
    let take = Take::new(None)?;
    fs::remove_file(take.program.with_extension("studio.json"))?;
    let saved: Value = serde_json::from_slice(&fs::read(take.journal())?)?;
    let offer = take.recover()?;
    assert_eq!(offer["kind"], "unconfirmed");
    assert_eq!(offer["startedUtc"], saved["started_utc"]);
    fs::remove_file(take.journal())?;
    assert!(take.recover()?["startedUtc"].is_string());
    Ok(())
}

#[test]
fn isolated_take_without_its_separate_files_says_so() -> Result<()> {
    let take = Take::new(None)?;
    fs::rename(&take.folder, take.root.path().join("elsewhere"))?;
    // Takes from older versions never said that they had any.
    assert!(take.recover()?.is_null());
    let details = take.program.with_extension("studio.json");
    let mut saved: Value = serde_json::from_slice(&fs::read(&details)?)?;
    saved["separate_feeds"] = json!(true);
    fs::write(&details, serde_json::to_vec(&saved)?)?;
    let offer = take.recover()?;
    assert_eq!(offer["kind"], "files");
    assert_eq!(offer["reason"], recover::FILES);
    assert_eq!(offer["programs"], json!([take.program]));
    Ok(())
}

#[test]
fn isolated_recording_details_remember_that_separate_files_were_made() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut studio = ObsController::new(MockBackend::default());
    studio.create_scene("Main")?;
    for separate in [true, false] {
        let id = Uuid::new_v4();
        let path = root.path().join(format!("{id}.mkv"));
        if separate {
            let folder = root.path().join("isolated").join(id.to_string());
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("feed-01.mkv"), b"camera")?;
        }
        studio.start_recording(serde_json::from_value(json!({"output_path":path,
            "container":"mkv","encoder":"x264","audio_tracks":[1],"fps":30,"resolution":[640,360]}))?)?;
        studio.stop_recording()?;
        let saved: Value =
            serde_json::from_slice(&fs::read(path.with_extension("studio.json"))?)?;
        let expected = if separate { json!(true) } else { Value::Null };
        assert_eq!(saved["separate_feeds"], expected);
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn isolated_link_with_no_target_is_not_an_ordinary_take() -> Result<()> {
    let take = Take::new(None)?;
    let away = take.root.path().join("away");
    fs::rename(&take.folder, &away)?;
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&take.folder)
        .arg(&away)
        .output()?;
    assert!(made.status.success());
    fs::rename(&away, take.root.path().join("gone"))?;
    let offer = take.recover()?;
    assert_eq!(offer["kind"], "folder");
    assert_eq!(offer["feeds"], json!([]));
    Ok(())
}

#[cfg(windows)]
#[test]
fn isolated_folder_restored_in_other_letter_case_still_opens() -> Result<()> {
    let take = Take::new(None)?;
    let upper = take.id.to_string().to_uppercase();
    fs::rename(&take.folder, take.folder.with_file_name(upper))?;
    let parent = take.root.path().join("isolated");
    fs::rename(&parent, take.root.path().join("Isolated"))?;
    assert_eq!(names(&take.open()?).len(), 3);
    assert!(take.recover()?.is_null());
    Ok(())
}

#[test]
fn isolated_lost_frames_are_a_note_and_not_a_gap() -> Result<()> {
    let take = Take::new(None)?;
    take.edit(|doc| doc["feeds"][0]["samples"]["count"] = json!(29))?;
    let doc = take.open()?;
    let notes = doc["omissions"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    assert!(notes[0]["reason"]
        .as_str()
        .unwrap()
        .contains("frames were missing"));
    assert_eq!(notes[0]["duration"], 0.0);
    Ok(())
}

#[test]
fn isolated_cameras_that_share_a_name_are_told_apart() -> Result<()> {
    let take = Take::new(Some(views::DISCONNECTED))?;
    take.edit(|doc| {
        for (n, name) in ["Camera", "Camera", "Camera 1"].into_iter().enumerate() {
            doc["feeds"][n]["name"] = json!(name);
        }
    })?;
    let doc = take.open()?;
    assert_eq!(names(&doc), ["Camera 2", "Camera 3", "Camera 1"]);
    let note = &doc["omissions"][0];
    assert_eq!(note["name"], "Camera 3");
    assert_eq!(note["source"], doc["layers"][1]["id"]);
    Ok(())
}
