use super::*;

/// A small engine: a camera has a picture two looks after it starts, as long as
/// its bus has room. It starts only when it goes from hidden to shown, like the
/// real one, and never tries again on its own.
struct Desk {
    awake: Awake,
    now: Instant,
    scenes: Vec<(&'static str, Vec<&'static str>)>,
    /// Source, device.
    sources: Vec<(&'static str, &'static str)>,
    program: &'static str,
    preview: Option<&'static str>,
    room: usize,
    broken: BTreeSet<&'static str>,
    held: Vec<String>,
    make_way: Vec<String>,
    /// Source: looks until its picture, or none when it failed to open.
    open: BTreeMap<&'static str, Option<u32>>,
    starts: BTreeMap<&'static str, u32>,
    /// What was started while neither on air nor in Preview. Always empty.
    by_itself: Vec<&'static str>,
}
impl Desk {
    fn new(scenes: &[(&'static str, &[&'static str])], sources: &[(&'static str, &'static str)]) -> Self {
        let mut awake = Awake::default();
        awake.switch(true);
        let mut d = Self {
            awake,
            now: Instant::now(),
            scenes: scenes.iter().map(|(s, c)| (*s, c.to_vec())).collect(),
            sources: sources.to_vec(),
            program: scenes[0].0,
            preview: None,
            room: 9,
            broken: BTreeSet::new(),
            held: vec![],
            make_way: vec![],
            open: BTreeMap::new(),
            starts: BTreeMap::new(),
            by_itself: vec![],
        };
        d.engine();
        d
    }
    fn picture(&self, id: &str) -> bool {
        self.open.get(id) == Some(&Some(0))
    }
    fn on(&self) -> Vec<&'static str> {
        let on = |s: &&(&'static str, Vec<&'static str>)| s.0 == self.program || Some(s.0) == self.preview;
        self.scenes.iter().filter(on).flat_map(|s| s.1.clone()).collect()
    }
    /// One picture of the engine: what is shown or held runs, the rest sleeps.
    fn engine(&mut self) {
        let on_air = self.on();
        let runs = |id: &str| on_air.contains(&id) || self.held.iter().any(|h| h == id);
        self.open.retain(|id, _| runs(id));
        for (id, device) in self.sources.clone() {
            if !runs(id) || self.open.contains_key(id) {
                continue;
            }
            let used = |s: &&(&str, &str)| self.open.get(s.0).is_some_and(|o| o.is_some());
            let busy = self.sources.iter().filter(used).any(|s| s.1 == device);
            let full = self.sources.iter().filter(used).count() >= self.room;
            let fails = busy || full || self.broken.contains(id);
            self.open.insert(id, (!fails).then_some(2));
            *self.starts.entry(id).or_default() += 1;
            if !on_air.contains(&id) {
                self.by_itself.push(id);
            }
        }
        for left in self.open.values_mut().flatten() {
            *left = left.saturating_sub(1);
        }
    }
    fn look(&mut self, live: bool) {
        self.now += LOOK;
        if live {
            self.awake.seen = Some(self.now);
        }
        let plan = if self.awake.live(self.now, false) {
            let cameras: Vec<_> = self.sources.iter().map(|(id, device)| Camera {
                key: AwakeCamera { source: (*id).into(), device: (*device).into() },
                scenes: self.scenes.iter().filter(|s| s.1.contains(id)).map(|s| s.0.into()).collect(),
                shown: self.on().contains(id),
                picture: self.picture(id),
                can_hold: self.sources.iter().filter(|s| s.1 == *device).count() == 1,
            }).collect();
            self.awake.plan(self.now, &self.held, &cameras)
        } else {
            self.awake.dark.clear();
            Plan::default()
        };
        self.held = plan.hold.iter().map(|k| k.source.clone()).collect();
        self.make_way = plan.make_way;
        for id in plan.again {
            let id = self.sources.iter().find(|s| s.0 == id).unwrap().0;
            self.open.remove(id);
        }
        self.engine();
    }
    fn work(&mut self, seconds: u64) {
        for _ in 0..seconds * 4 {
            self.look(true);
        }
    }
    fn show(&mut self, scene: &'static str) {
        if self.make_way.iter().any(|s| s == scene) {
            self.held.clear();
        }
        self.program = scene;
        self.engine();
    }
}

const THREE: &[(&str, &[&str])] = &[("one", &["a"]), ("two", &["b"]), ("three", &["c"])];
const ALL: &[(&str, &str)] = &[("a", "1"), ("b", "2"), ("c", "3")];
const TWO: &[(&str, &[&str])] = &[("one", &["a"]), ("two", &["b"])];
const BOTH: &[(&str, &str)] = &[("a", "1"), ("b", "2")];

#[test]
fn no_camera_starts_that_was_not_shown() {
    let mut d = Desk::new(THREE, ALL);
    d.work(600);
    assert_eq!((d.held.clone(), d.starts.len()), (vec!["a".to_string()], 1));
    // In every order of changes only what is shown starts.
    for (n, scene) in ["two", "one", "two", "one", "one", "two"].iter().enumerate() {
        d.show(scene);
        d.work(n as u64);
        d.look(false);
    }
    assert!(!d.starts.contains_key("c") && d.by_itself.is_empty());
}
#[test]
fn the_second_change_to_a_camera_has_its_picture_at_once() {
    let mut d = Desk::new(THREE, ALL);
    d.work(1);
    for scene in ["two", "three"] {
        d.show(scene);
        d.work(1);
    }
    assert_eq!(d.held, ["a", "b", "c"]);
    for scene in ["one", "two", "three", "one"] {
        d.show(scene);
        assert!(["a", "b", "c"].iter().all(|c| d.picture(c)), "{scene}");
        d.look(true);
    }
    // Nothing was opened a second time.
    assert!(d.starts.values().all(|n| *n == 1), "{:?}", d.starts);
    assert!(d.make_way.is_empty() && d.by_itself.is_empty());
}
#[test]
fn preview_counts_as_shown() {
    let mut d = Desk::new(THREE, ALL);
    d.preview = Some("two");
    d.engine();
    d.work(1);
    d.preview = Some("one");
    d.work(1);
    d.show("two");
    assert!(d.picture("b"));
    assert_eq!((d.held.clone(), d.starts["b"]), (vec!["a".to_string(), "b".into()], 1));
    assert!(d.by_itself.is_empty());
}
#[test]
fn a_camera_left_before_its_picture_sleeps_again() {
    let mut d = Desk::new(TWO, BOTH);
    d.work(1);
    d.show("two");
    d.look(true);
    d.show("one");
    d.work(5);
    // Nothing keeps it, and flipping through the scenes is no reason to doubt it.
    assert_eq!(d.held, ["a"]);
    assert!(!d.open.contains_key("b") && d.make_way.is_empty());
}
#[test]
fn the_lights_go_out_ten_seconds_after_leaving_and_not_before() {
    let mut d = Desk::new(TWO, BOTH);
    d.work(1);
    d.show("two");
    d.work(1);
    for _ in 0..39 {
        d.look(false);
        assert_eq!(d.held.len(), 2);
    }
    d.look(false);
    assert!(d.held.is_empty() && !d.picture("a") && d.picture("b"));
    // Coming back starts nothing: the one that was let go was not shown since.
    d.work(60);
    assert_eq!((d.held.clone(), d.starts["a"]), (vec!["b".to_string()], 1));
    // Never seen live: nothing is held at all.
    let mut d = Desk::new(TWO, BOTH);
    for scene in ["two", "one", "two"] {
        d.look(false);
        d.show(scene);
        d.look(false);
        assert!(d.held.is_empty());
    }
}
#[test]
fn an_output_keeps_them_ready_without_a_window_and_the_switch_wins() {
    let mut a = Awake::default();
    let now = Instant::now();
    a.seen = Some(now);
    assert!(!a.live(now, true), "off until the settings are read");
    a.switch(true);
    assert!(a.live(now, false) && a.live(now + LINGER * 9, true));
    assert!(!a.live(now + LINGER, false));
    a.switch(false);
    assert!(!a.live(now, true));
    assert!(wanted(&json!({})) && wanted(&json!({"camerasReady":true})) && !wanted(&json!({"camerasReady":false})));
}
#[test]
fn a_full_bus_costs_one_wait_and_is_then_as_without_holds() {
    // Two cameras, room for one.
    let mut d = Desk::new(TWO, BOTH);
    d.room = 1;
    d.work(1);
    d.show("two");
    d.work(4);
    assert!(!d.picture("b"), "the kept one is in its way");
    d.work(2);
    assert!(d.picture("b") && d.held.is_empty());
    assert_eq!(d.starts["b"], 2);
    // From now on every change gives the camera the PC for itself.
    for _ in 0..3 {
        d.show("one");
        d.work(1);
        assert!(d.picture("a"));
        d.show("two");
        d.work(1);
        assert!(d.picture("b"));
        d.work(20);
    }
    assert!(d.by_itself.is_empty());
}
#[test]
fn a_camera_left_dark_beside_a_full_bus_opens_the_next_time() {
    let mut d = Desk::new(TWO, BOTH);
    d.room = 1;
    d.work(1);
    d.show("two");
    d.work(3);
    d.show("one");
    d.look(true);
    assert!(d.picture("a"));
    assert_eq!(d.make_way, ["two"]);
    d.show("two");
    d.work(1);
    assert!(d.picture("b"));
}
#[test]
fn a_camera_that_does_not_open_stops_nothing() {
    let mut d = Desk::new(&[("one", &["a"]), ("two", &["x"]), ("three", &["c"])], &[("a", "1"), ("x", "2"), ("c", "3")]);
    d.broken.insert("x");
    for scene in ["one", "three", "two"] {
        d.show(scene);
        d.work(2);
    }
    assert_eq!(d.held, ["a", "c"]);
    // One wait and one more try, then it is known.
    d.work(20);
    let tries = d.starts["x"];
    assert_eq!(tries, 2);
    d.work(60);
    assert_eq!(d.starts["x"], tries);
    for scene in ["one", "three", "two"] {
        d.show(scene);
        d.work(2);
    }
    d.work(60);
    assert_eq!(d.held, ["a", "c"], "nothing makes way for it any more");
    // Shown again it is tried once, like every camera.
    assert_eq!(d.starts["x"], tries + 1);
}
#[test]
fn one_device_in_two_sources_is_not_held_and_the_others_are() {
    let mut d = Desk::new(&[("one", &["a"]), ("two", &["again"]), ("three", &["c"])], &[("a", "1"), ("again", "1"), ("c", "3")]);
    for scene in ["one", "three", "one", "two"] {
        d.show(scene);
        d.work(1);
        assert!(d.on().iter().all(|c| d.picture(c)), "{scene}");
    }
    assert_eq!(d.held, ["c"]);
}
#[test]
fn what_the_engine_lets_go_by_itself_is_not_started_again() {
    let mut d = Desk::new(THREE, ALL);
    for scene in ["one", "two", "three"] {
        d.show(scene);
        d.work(1);
    }
    // One is removed.
    d.sources.remove(1);
    d.scenes[1].1.clear();
    d.look(true);
    assert_eq!(d.held, ["a", "c"]);
    // One is unplugged and loses its picture.
    d.open.insert("a", None);
    d.look(true);
    assert_eq!(d.held, ["c"]);
    // Another project with the same scenes: every hold is gone.
    d.held.clear();
    d.open.clear();
    d.engine();
    d.work(60);
    assert_eq!(d.held, ["c"], "only what is on air");
    assert!(d.by_itself.is_empty());
}

fn scenes() -> Vec<SceneInfo> {
    let camera = |id: &str, device: &str, more: Value| {
        let mut settings = json!({"video_device_id":device,"active":true,"deactivate_when_not_showing":true});
        for (k, v) in more.as_object().unwrap() {
            settings[k] = v.clone();
        }
        item(id, SourceKind::CameraDshow, settings)
    };
    let mut hidden = camera("hidden", "h", json!({}));
    hidden.transform.visible = false;
    let mut group = item("group", SourceKind::Custom("group".into()), json!({}));
    group.children = vec![camera("grouped", "g", json!({}))];
    let scene = |id: &str, items| SceneInfo { id: id.into(), name: id.into(), items };
    vec![
        scene("one", vec![camera("a", "1", json!({})), hidden, item("two", SourceKind::Custom("scene".into()), json!({}))]),
        scene("two", vec![camera("b", "2", json!({})), group, item("one", SourceKind::Custom("scene".into()), json!({}))]),
        scene("three", vec![
            camera("off", "3", json!({"active":false})),
            camera("startup", "4", json!({"active":false,"studio_held":true})),
            camera("unplugged", "5", json!({})),
            camera("always", "6", json!({"deactivate_when_not_showing":false})),
            camera("twice", "1", json!({})),
            item("phone", SourceKind::DroidCam, json!({"activated":true,"deactivate_wns":true})),
        ]),
    ]
}
fn item(id: &str, kind: SourceKind, settings: Value) -> SceneItem {
    SceneItem {
        children: vec![],
        id: format!("item-{id}"),
        source: SourceInfo {
            id: id.into(),
            name: id.into(),
            kind,
            settings,
            filters: vec![],
            audio: Default::default(),
        },
        transform: Default::default(),
    }
}
#[test]
fn only_webcams_that_are_on_plugged_in_and_shown_somewhere_count() {
    let listed = json!(["1", "2", "3", "4", "6", "g", "h"].map(|d| json!({"device_id":d})));
    let found = cameras(&scenes(), &["one"], &listed, |id| id == "a");
    let row = |c: &Camera| (c.key.source.clone(), c.shown, c.picture, c.can_hold);
    assert_eq!(found.iter().map(row).collect::<Vec<_>>(), [
        ("a".into(), true, true, false), // The same device is in "twice".
        ("b".into(), true, false, true), // A scene inside the scene on air.
        ("grouped".into(), true, false, true),
        ("always".into(), false, false, false),
        ("twice".into(), false, false, false),
    ]);
    assert_eq!(found[1].scenes, ["one", "two"]);
    // Before the first list nothing is known about plugs.
    assert!(cameras(&scenes(), &[], &Value::Null, |_| false).iter().any(|c| c.key.source == "unplugged"));
}

/// The program itself, with the stand-in for the engine.
#[test]
fn the_program_holds_and_lets_go_with_the_page_the_switch_and_the_outputs() {
    let dir = tempfile::tempdir().unwrap();
    let studio = StudioState::mock().unwrap();
    let api = Phase6::new(studio.clone(), dir.path().into());
    let first = studio.create_scene("Desk".into()).unwrap()["id"].as_str().unwrap().to_owned();
    let second = studio.create_scene("Guest".into()).unwrap()["id"].as_str().unwrap().to_owned();
    let add = |scene: &str, name: &str, device: &str| {
        studio.add_source(scene.into(), name.into(), "camera".into(), Some(
            json!({"video_device_id":device,"active":true,"deactivate_when_not_showing":true}))).unwrap()["source"]["id"]
            .as_str().unwrap().to_owned()
    };
    let (a, b) = (add(&first, "Left", "1"), add(&second, "Right", "2"));
    let pictures = [a.clone(), b.clone()];
    studio.execute({
        let first = first.clone();
        move |i| {
            i.server.controller.select_scene(&first).map_err(|e| e.to_string())?;
            let Backend::Mock(m) = i.server.controller.backend_mut() else { unreachable!() };
            m.pictures.extend(pictures);
            Ok(())
        }
    }).unwrap();
    // The clock of the test, so that nothing waits.
    let held = |after: u64| studio.execute(move |i| {
        i.awake.looked = None;
        i.tick_awake_at(Instant::now() + Duration::from_secs(after));
        i.awake.looked = Some(Instant::now() + Duration::from_secs(3600));
        let mut held = i.server.controller.backend().awake();
        held.sort();
        Ok(held)
    }).unwrap();
    let show = |scene: &str| {
        let scene = scene.to_owned();
        studio.execute(move |i| i.server.controller.select_scene(&scene).map_err(|e| e.to_string())).unwrap();
    };
    let (one, mut both) = (vec![a.clone()], vec![a.clone(), b.clone()]);
    both.sort();
    assert!(held(0).is_empty());
    api.request("preview", json!({})).unwrap();
    assert!(held(0).is_empty(), "another place asked for the picture");
    api.request("preview", json!({"live":true})).unwrap();
    assert_eq!(held(0), one, "only the camera on air, not the one of the other scene");
    show(&second);
    assert_eq!(held(0), both);
    show(&first);
    assert_eq!(held(9), both);
    assert!(held(10).is_empty());
    assert_eq!(held(0), one, "back on the page: nothing starts");
    // Preview counts as shown.
    let cue = |on: bool, name: &'static str| studio.execute(move |i| {
        let c = &mut i.server.controller;
        c.set_studio_mode(on).map_err(|e| e.to_string())?;
        if on { c.set_preview_scene(name).map_err(|e| e.to_string())?; }
        Ok(())
    }).unwrap();
    cue(true, "Guest");
    assert_eq!(held(0), both);
    cue(true, "Desk");
    cue(false, "");
    assert_eq!(held(0), both);
    assert!(held(10).is_empty());

    // Every output keeps them, with no page open.
    for (start, stop) in [
        ("start_stream", "stop_stream"),
        ("start_replay_buffer", "stop_replay_buffer"),
        ("phase6_start_destination", "phase6_stop_destination"),
    ] {
        let run = |op: &'static str| studio.execute(move |i| {
            i.server.controller.backend_mut().feature(op, &json!({"id":"x"})).map_err(|e| e.to_string())
        }).unwrap();
        run(start);
        assert_eq!(held(3600), one, "{start}");
        show(&second);
        assert_eq!(held(3600), both, "{start}");
        show(&first);
        assert_eq!(held(3600), both, "{start}");
        run(stop);
        assert!(held(3600).is_empty(), "{stop}");
    }

    // The switch: saved, checked, and at once.
    let show_both = || {
        api.request("preview", json!({"live":true})).unwrap();
        for scene in [&second, &first] {
            show(scene);
            held(0);
        }
        assert_eq!(held(0), both);
    };
    show_both();
    let mut settings = api.request("settings", json!({})).unwrap();
    settings["camerasReady"] = json!("yes");
    assert!(api.request("settings", settings.clone()).is_err());
    settings["camerasReady"] = json!(false);
    api.request("settings", settings.clone()).unwrap();
    assert!(held(0).is_empty());
    // It is still off after a restart.
    let again = Phase6::new(studio.clone(), dir.path().into());
    assert!(held(0).is_empty());
    settings["camerasReady"] = json!(true);
    again.request("settings", settings).unwrap();
    assert_eq!(held(0), one);
    show_both();

    // Removing a camera ends its hold with the removal, not a look later.
    let (gone, second) = (b.clone(), second.clone());
    let left = studio.execute(move |i| {
        let item = i.server.controller.scenes().iter().flat_map(|s| &s.items)
            .find(|x| x.source.id == gone).unwrap().id.clone();
        i.server.controller.remove_layer(&second, &item).map_err(|e| e.to_string())?;
        Ok(i.server.controller.backend().awake())
    }).unwrap();
    assert_eq!(left.as_slice(), std::slice::from_ref(&a));
    assert_eq!(held(0), [a]);
    studio.shutdown().unwrap();
}
/// Runs the program to its end, both ways, and reads what the engine was asked
/// last. The record outlives the engine.
#[test]
fn closing_the_program_lets_every_camera_go() {
    for by_button in [true, false] {
        let studio = StudioState::mock().unwrap();
        let scene = studio.create_scene("Desk".into()).unwrap()["id"].as_str().unwrap().to_owned();
        let source = studio.add_source(scene.clone(), "Left".into(), "camera".into(), Some(
            json!({"video_device_id":"1","active":true,"deactivate_when_not_showing":true}))).unwrap()["source"]["id"]
            .as_str().unwrap().to_owned();
        let camera = source.clone();
        let kept = studio.execute(move |i| {
            i.server.controller.select_scene(&scene).map_err(|e| e.to_string())?;
            let Backend::Mock(m) = i.server.controller.backend_mut() else { unreachable!() };
            m.pictures.insert(camera);
            let kept = m.kept.clone();
            i.awake.switch(true);
            i.awake.seen = Some(Instant::now());
            i.awake.looked = None;
            i.tick_awake();
            Ok(kept)
        }).unwrap();
        assert_eq!(kept.lock().unwrap().last(), Some(&vec![source]));
        if by_button {
            studio.shutdown().unwrap();
        } else {
            drop(studio);
        }
        let end = Instant::now() + Duration::from_secs(5);
        while kept.lock().unwrap().last().is_some_and(|k| !k.is_empty()) {
            assert!(Instant::now() < end, "still kept after the end, by button: {by_button}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
