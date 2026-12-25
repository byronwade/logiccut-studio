use super::*;

#[test]
fn typed_animation_and_world_inputs() {
    for subject in ["rig2d", "rig3d", "orbit", "type", "simulation"] {
        let v = recipe::validate(json!({"subject":subject,"width":1280})).unwrap();
        assert_eq!(v["fps"], 24);
        assert_eq!(v["subject"], subject);
        assert_eq!(render::output_name(&v), "take.mov");
    }
    let forms = recipe::validate(json!({"subject":"objects","objects":[
        {"shape":"sphere","color":"#22bbae","size":[1,0.4,1.1],"spin":[2,0,0]},
        {"shape":"text","text":"Gold","position":[-2,0,1]}
    ],"transparent":false}))
    .unwrap();
    assert_eq!(render::output_name(&forms), "take.mp4");
    assert!(
        recipe::validate(json!({"keys":[{"frame":1,"bone":"head","angle":20.5}],
        "reach":[{"frame":8,"side":"L","x":0.9,"z":1.66}],
        "face":[{"frame":9,"open":0.5}],
        "track":[{"frame":12,"target":[0,0,1]}]}))
        .is_ok()
    );
}
#[test]
fn strict_bounds_and_no_executable_or_path_fields() {
    for bad in [
        json!({"script":"print()"}),
        json!({"url":"file:///private"}),
        json!({"path":"C:\\secret"}),
        json!({"artist":"anything"}),
        json!({"trusted":true}),
        json!({"fps":600}),
        json!({"seconds":0}),
        json!({"transparent":"yes"}),
        json!({"width":1000000}),
        json!({"subject":"objects"}),
        json!({"color":"orange"}),
        json!({"motion":"run script"}),
        json!({"keys":[{"frame":2,"bone":"abc","angle":1}]}),
        json!({"face":[{"frame":999,"open":1}]}),
        json!({"track":[{"frame":1,"target":[0]}]}),
        json!({"reach":[{"frame":1,"x":0,"z":0,"side":"../../"}]}),
        json!({"objects":[{"shape":"box","mesh":"/tmp/test.obj"}]}),
        json!({"objects":[{"shape":"text","text":"a\nb"}]}),
        json!({"objects":[{"shape":"cone","spin":[0,-20,0]}]}),
        json!({"objects":[{"shape":"gem","size":[0,1,1]}]}),
        json!({"objects":vec![json!({"shape":"box"});49]}),
        json!({"camera":{"command":"spawn"}}),
    ] {
        assert!(recipe::validate(bad.clone()).is_err(), "accepted {bad}");
    }
}
#[test]
fn library_checks_identifiers_and_reports_interrupted_work() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let k = Uuid::new_v4();
    let dir = safe_dir(p, &k.to_string()).unwrap();
    save(
        &dir,
        "job.json",
        &json!({"id":k,"type":"render","state":"running","recipe":{}}),
    )
    .unwrap();
    assert_eq!(status(p, k).unwrap()["state"], "interrupted");
    assert_eq!(index(p).unwrap().as_array().unwrap().len(), 1);
    assert!(id(&json!("../library")).is_err());
    assert!(artist::resolve(&json!({"ticket":"not a file"}), None, true).is_err());
    assert!(artist::resolve(&json!({}), Some(&dir), false).is_err());
    assert!(plain_file(&dir, "../job.json").is_err());
    assert!(stop(k).is_err());
    save(
        &dir,
        "job.json",
        &json!({"id":k,"type":"render","state":"ready","recipe":{}}),
    )
    .unwrap();
    assert_eq!(status(p, k).unwrap()["state"], "missing");
}
#[test]
fn artist_copy_is_independent_and_never_overwrites() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("shot.blend");
    let dest = tmp.path().join("working.blend");
    fs::write(&src, b"BLENDER-v520-test").unwrap();
    artist::copy_project(&src, &dest).unwrap();
    fs::write(&dest, b"Independent").unwrap();
    assert!(artist::copy_project(&src, &dest).is_err());
    assert_eq!(fs::read(&src).unwrap(), b"BLENDER-v520-test");
}
