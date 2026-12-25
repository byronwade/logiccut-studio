//! A display that is cropped and hangs off the canvas, beside a hidden camera.
use super::*;

fn shown(x: f64, crop: u32) -> bool {
    let rate = Rate {
        base: [1280, 720],
        width: 1280,
        height: 720,
        num: 30,
        den: 1,
    };
    let place: layout::Box2 = serde_json::from_value(json!({"x":x,"y":0.0,"w":640.0,"h":360.0,
        "rotation":0.0,"flip":false,"crop":{"left":crop,"top":0,"right":0,"bottom":0},
        "order":0,"visible":true,"canvas":[1920,1080]}))
    .unwrap();
    place.inside(rate)
}

fn catalog(full: bool) -> BTreeMap<String, Choice> {
    let choice = |kind, visible, full| Choice {
        hash: Some(3),
        kind,
        approval: approval(visible, kind, full),
        graphic: false,
        full,
        name: kind.into(),
        address: 9,
    };
    BTreeMap::from([
        ("display".into(), choice("Screen", true, full)),
        ("hidden".into(), choice("Camera", false, false)),
        ("camera".into(), choice("Camera", true, true)),
    ])
}

fn plan(token: Uuid, asked: Uuid, reviewed: bool, now: bool, allowed: &[&str]) -> Result<Plan> {
    let config = RecordingConfig {
        output_path: PathBuf::from(format!("{}.mkv", Uuid::new_v4())),
        container: RecordingContainer::Mkv,
        encoder: VideoEncoder::X264,
        audio_tracks: vec![1, 2],
        fps: 30,
        resolution: [1280, 720],
    };
    let request = serde_json::from_value(
        json!({"token":asked,"sources":["display","hidden","camera"],
        "hidden":allowed,"width":1280,"scratchBus":1}),
    )?;
    Catalog {
        born: Instant::now(),
        token,
        choices: catalog(reviewed),
        scratch: 1,
    }
    .plan(request, &catalog(now), &config)
}

#[test]
fn isolated_cropped_display_and_hidden_camera_are_reviewed_for_every_take() {
    assert!(shown(0., 0));
    let full = shown(900., 240);
    assert!(!full && !shown(900., 0) && !shown(0., 240));
    let take = Uuid::new_v4();
    for allowed in [&[][..], &["display"], &["hidden"]] {
        assert!(
            plan(take, take, full, full, allowed).is_err(),
            "{allowed:?}"
        );
    }
    let both = ["display", "hidden"];
    let approved = plan(take, take, full, full, &both).unwrap();
    assert_eq!(approved.selected.len(), 3);
    // The next take has its own review. The last approval does not carry over.
    assert!(plan(Uuid::new_v4(), take, full, full, &both).is_err());
    // Cropping a display after the review hides more than the person agreed to.
    assert!(plan(take, take, true, false, &both).is_err());
    assert!(plan(take, take, true, true, &both).is_ok());
}
