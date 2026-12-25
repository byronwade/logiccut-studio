use super::*;
use std::sync::mpsc::Receiver;

struct Fixture {
    _dir: tempfile::TempDir,
    session: Arc<Session>,
    events: Receiver<Value>,
    stream: TcpStream,
    code: Value,
}
impl Fixture {
    fn setup(mode: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let c = Connection::default();
        let (tx, rx) = mpsc::channel();
        let status = c
            .start(
                temp.path(),
                &json!({"mode":mode,"minutes":5}),
                Arc::new(move |v| tx.send(v).is_ok()),
            )
            .unwrap();
        assert_eq!(status["status"], "waiting");
        assert!(c
            .start(
                temp.path(),
                &json!({"mode":"edit","minutes":15}),
                Arc::new(|_| true)
            )
            .is_err());
        let mut stream = wire::connect(temp.path()).unwrap();
        wire::send(
            &mut stream,
            &json!({"protocol":"studio/1","client":"Client"}),
            1024,
        )
        .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(4)).unwrap()["kind"],
            "pair"
        );
        let hello = wire::read(&mut stream, MAX_REPLY).unwrap();
        let listing = &hello["data"];
        assert_eq!(listing["status"], "approval");
        assert_eq!(listing["mode"], mode);
        assert_eq!(listing["labels"], false);
        assert_eq!(listing["pairingCode"].as_str().unwrap().len(), 6);
        assert!(listing.get("session").is_none());
        assert!(listing.get("client").is_none());
        let session = c.active().unwrap();
        assert!(session.approve(&json!({"code":"invalid"})).is_err());
        Self {
            _dir: temp,
            session,
            events: rx,
            stream,
            code: listing["pairingCode"].clone(),
        }
    }
    fn send(&mut self, name: &str, args: Value) {
        wire::send(
            &mut self.stream,
            &json!({"name":name,"arguments":args}),
            MAX_REQUEST,
        )
        .unwrap();
    }
    fn recv(&mut self) -> Value {
        wire::read(&mut self.stream, MAX_REPLY).unwrap()
    }
    fn approve(&self) {
        let approved = self.session.approve(&json!({"code":self.code})).unwrap();
        assert_eq!(approved["status"], "connected");
        assert!(self.session.approve(&json!({"code":self.code})).is_err());
    }
    fn event(&self) -> Value {
        self.events.recv_timeout(Duration::from_secs(4)).unwrap()
    }
    fn request(&self) -> Value {
        let msg = self.event();
        assert_eq!(msg["kind"], "request");
        assert!(msg["args"].is_null());
        self.session.request("read", &msg, None).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.session.stop();
        for _ in 0..25 {
            if !self._dir.path().join(".connected-apps").exists() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
fn revision() -> Value {
    json!("r0123456789abcdef")
}

#[test]
fn only_the_approved_worker_receives_the_requested_summary() {
    let mut f = Fixture::setup("inspect");
    f.send("studio_inspect", json!({}));
    assert!(f.recv()["error"].is_string());
    f.approve();
    f.send("studio_inspect", json!({"limit":5}));
    let q = f.request();
    assert_eq!(q["review"], false);
    assert_eq!(q["args"], json!({"limit":5}));
    let mut p = json!({"request":q["request"],"data":{"revision":revision()}});
    assert!(f.session.request("complete", &p, None).is_err());
    f.session.request("claim", &p, None).unwrap();
    assert!(f.session.request("claim", &p, None).is_err());
    p["request"] = json!("wrong");
    assert!(f.session.request("complete", &p, None).is_err());
    p["request"] = q["request"].clone();
    f.session.request("complete", &p, None).unwrap();
    assert!(f.session.request("complete", &p, None).is_err());
    assert_eq!(f.recv(), success(json!({"revision":revision()})));
    f.send(
        "studio_scene",
        json!({"op":"create","name":"Guest","revision":revision()}),
    );
    assert_eq!(f.recv()["error"], DENIED);
    f.send("studio_disconnect", json!({}));
    assert_eq!(f.recv()["data"]["status"], "closed");
    assert_eq!(f.event()["kind"], "closed");
    assert!(!f.session.active());
}
#[test]
fn review_claim_is_bound_to_one_request_and_reject_is_safe() {
    let mut f = Fixture::setup("review");
    f.approve();
    let op = json!({"revision":revision(),"scene":"s1","layer":"l1","dx":20});
    f.send("studio_layer", op.clone());
    let q = f.request();
    assert_eq!(q["review"], true);
    assert_eq!(q["write"], true);
    assert!(f.session.request("claim", &q, None).is_err());
    let decision = json!({"request":q["request"],"approved":true});
    f.session.request("claim", &decision, None).unwrap();
    let reject = json!({"request":q["request"],"reason":"C:/private/key.txt"});
    f.session.request("reject", &reject, None).unwrap();
    let response = f.recv().to_string();
    assert!(!response.contains("key.txt"));
    f.send("studio_layer", op);
    let second = f.request();
    assert_ne!(second["request"], q["request"]);
    assert!(f.session.request("claim", &decision, None).is_err());
    f.session.stop();
    assert!(f.session.request("claim", &second, None).is_err());
}
#[test]
fn disconnect_revokes_a_pending_review() {
    let mut f = Fixture::setup("edit");
    f.approve();
    f.send("studio_shot",json!({"op":"render","revision":revision(),"scene":"s1","subject":"objects","objects":[{"shape":"box"}]}));
    let q = f.request();
    assert_eq!(q["review"], true);
    f.stream.shutdown(Shutdown::Both).unwrap();
    assert_eq!(f.event()["kind"], "closed");
    assert!(!f.session.active());
    let late = json!({"request":q["request"],"approved":true});
    assert!(f.session.request("claim", &late, None).is_err());
}
#[test]
fn expired_grants_and_invalid_durations_never_open() {
    for opts in [
        json!({"minutes":61,"mode":"edit"}),
        json!({"minutes":5,"mode":"root"}),
        json!({}),
    ] {
        assert!(Session::create(&opts, Arc::new(|_| true)).is_err());
    }
    let mut f = Session::create(&json!({"minutes":5,"mode":"edit"}), Arc::new(|_| true)).unwrap();
    Arc::get_mut(&mut f).unwrap().until = Instant::now();
    assert!(!f.active());
    assert!(f.summary(false).is_err());
    assert_eq!(Mode::Edit.review(Access::Write), Ok(false));
    assert_eq!(Mode::Edit.review(Access::Review), Ok(true));
    assert_eq!(Mode::Inspect.review(Access::Write), Err(DENIED));
}
#[test]
fn multicamera_cuts_need_a_track_time_and_review() {
    let v = json!({"op":"camera","track":"t2","at":4.2,"revision":revision()});
    assert_eq!(catalog::validate("studio_movie", &v), Ok(Access::Review));
    for patch in [
        json!({"op":"seek"}),
        json!({"track":"a2"}),
        json!({"track":"camera 1"}),
        json!({"clip":"c1"}),
        json!({"at":-1}),
        json!({"asset":"a1"}),
        json!({"active":true}),
        json!({"device_id":"input"}),
        json!({"scene":"s1"}),
    ] {
        let mut a = v.clone();
        a.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(catalog::validate("studio_movie", &a).is_err());
    }
    let mut no_time = v;
    no_time.as_object_mut().unwrap().remove("at");
    assert!(catalog::validate("studio_movie", &no_time).is_err());
}
#[test]
fn library_placement_uses_only_an_authorized_reference_and_needs_review() {
    let v = json!({"op":"place","asset":"a1","at":1.5,"revision":revision()});
    assert_eq!(catalog::validate("studio_movie", &v), Ok(Access::Review));
    for patch in [
        json!({"op":"seek"}),
        json!({"asset":"raw-id"}),
        json!({"asset":"file:///music.mp3"}),
        json!({"clip":"c1"}),
        json!({"text":"Not an asset"}),
        json!({"path":"movie.mkv"}),
        json!({"at":-1.}),
        json!({"at":604801.}),
    ] {
        let mut args = v.clone();
        args.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(catalog::validate("studio_movie", &args).is_err(), "{args}");
    }
}
#[test]
fn actor_edits_are_bounded_partial_patches_and_never_render() {
    let base = json!({"op":"update","scene":"s1","performance":"p1","move":"m1",
        "revision":revision(),"change":{"gesture":{"side":"L"}}});
    assert_eq!(
        catalog::validate("studio_direct", &base),
        Ok(Access::Review)
    );
    let add = json!({"op":"insert","scene":"s1","performance":"p1","revision":revision(),
        "change":{"action":"walk","start":3,"end":20,"gesture":{"action":"wave","offset":5,"length":13}}});
    assert_eq!(catalog::validate("studio_direct", &add), Ok(Access::Review));
    for patch in [
        json!({"op":"play"}),
        json!({"op":"revise"}),
        json!({"op":"insert"}),
        json!({"change":{"name":"New actor"}}),
        json!({"change":{"name":null}}),
        json!({"change":{"gesture":{"offset":-1}}}),
        json!({"change":{"gesture":{}}}),
        json!({"change":{"file":"take.mov"}}),
        json!({"change":{"from":[0,0,0,5]}}),
        json!({"change":{"start":24,"end":2}}),
        json!({"change":{"strength":5}}),
        json!({"change":{"gesture":{"phaseIn":0.91,"phaseOut":0.89}}}),
        json!({"performance":"actual-id"}),
        json!({"scene":"../../shot"}),
        json!({"render":true}),
        json!({"move":"actor"}),
        json!({"op":"remove"}),
    ] {
        let mut args = base.clone();
        args.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(catalog::validate("studio_direct", &args).is_err(), "{args}");
    }
    assert_eq!(
        catalog::validate("studio_performance", &json!({"scene":"s1","layer":"l1"})),
        Ok(Access::Read)
    );
    assert!(catalog::validate("studio_performance", &json!({"id":"b1"})).is_err());
    assert!(catalog::validate("studio_performance", &json!({"scene":"s1"})).is_err());
}
#[test]
fn motion_drafts_require_review_and_never_expose_playback_controls() {
    let base = json!({"scene":"s1","layer":"l1","revision":revision(),"op":"replace",
        "fps":24,"keys":[{"frame":0},{"frame":36,"ease":"linear","width":80,"x":-200}]});
    assert_eq!(
        catalog::validate("studio_motion", &base),
        Ok(Access::Review)
    );
    for patch in [
        json!({"keys":[{"frame":2},{"frame":1}]}),
        json!({"keys":[{"frame":2},{"frame":2}]}),
        json!({"keys":[{"frame":14401}]}),
        json!({"keys":[{"frame":0,"visible":true}]}),
        json!({"keys":[{"frame":0,"ease":"script"}]}),
        json!({"keys":[{"frame":0,"width":0}]}),
        json!({"op":"remove"}),
        json!({"op":"play","approved":true}),
        json!({"session":"spoofed"}),
    ] {
        let mut args = base.clone();
        args.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(catalog::validate("studio_motion", &args).is_err());
    }
    assert!(catalog::validate("studio_inspect", &json!({"layer":"l1"})).is_err());
    let remove = json!({"scene":"s1","layer":"l1","revision":revision(),"op":"remove"});
    assert_eq!(
        catalog::validate("studio_motion", &remove),
        Ok(Access::Review)
    );
}
#[test]
fn schema_covers_each_action_and_rejects_unlisted_arguments() {
    let list = catalog::list();
    let entries = list["tools"].as_array().unwrap();
    let good = [
        ("studio_connect", json!({})),
        ("studio_inspect", json!({"limit":4})),
        ("studio_performance", json!({})),
        (
            "studio_direct",
            json!({"scene":"s2","performance":"p2","move":"m3","op":"remove","revision":revision()}),
        ),
        (
            "studio_motion",
            json!({"scene":"s1","layer":"l1","revision":revision(),"op":"replace","keys":[{"frame":0,"x":-300},{"frame":30,"x":480}]}),
        ),
        (
            "studio_scene",
            json!({"op":"create","name":"Stage B","revision":revision()}),
        ),
        (
            "studio_compose",
            json!({"scene":"s2","revision":revision(),"layers":[{"template":"shape","text":"On location","fill":"#00ffcc"},{"template":"chat","messages":3}]}),
        ),
        (
            "studio_layer",
            json!({"scene":"s1","layer":"l2","revision":revision(),"text":"A","ink":"#123456","crop":{"left":4}}),
        ),
        (
            "studio_grade",
            json!({"scene":"s2","layer":"l4","revision":revision(),"exposure":0.25}),
        ),
        (
            "studio_shot",
            json!({"op":"render","revision":revision(),"scene":"s1","subject":"objects","objects":[{"shape":"box","rotation":[0,0,15]}],"track":[{"frame":1,"target":[0,0,1.3]}]}),
        ),
        (
            "studio_model",
            json!({"revision":revision(),"asset":"g1","placement":"j2","position":[0.2,1,0]}),
        ),
        (
            "studio_movie",
            json!({"op":"speed","revision":revision(),"clip":"c1","value":1.5}),
        ),
        ("studio_undo", json!({"revision":revision()})),
        ("studio_disconnect", json!({})),
    ];
    assert_eq!(entries.len(), good.len());
    for (name, mut args) in good {
        assert!(
            catalog::validate(name, &args).is_ok(),
            "unusable schema for {name}"
        );
        args["extra"] = json!("unexpected");
        assert!(catalog::validate(name, &args).is_err());
    }
    for (name, args) in [
        ("obs_start_streaming", json!({})),
        (
            "studio_scene",
            json!({"op":"cut","name":"Stage","revision":revision()}),
        ),
        (
            "studio_shot",
            json!({"op":"render","scene":"s1","revision":revision(),"objects":[{"shape":"box","file":"asset"}]}),
        ),
        (
            "studio_shot",
            json!({"op":"render","scene":"s1","revision":revision(),"keys":[{"bone":"extra","angle":0,"frame":1}]}),
        ),
        (
            "studio_shot",
            json!({"op":"cancel","scene":"s1","revision":revision()}),
        ),
        (
            "studio_compose",
            json!({"revision":revision(),"scene":"s1","layers":[{"template":"custom","markup":"<p>"}]}),
        ),
        (
            "studio_compose",
            json!({"revision":revision(),"scene":"s1","layers":[{"template":"plain","text":"abc\u{202e}def"}]}),
        ),
        (
            "studio_layer",
            json!({"revision":revision(),"scene":"s1","layer":"l1","crop":{"left":4,"x":1}}),
        ),
        (
            "studio_layer",
            json!({"revision":revision(),"scene":"s1","layer":"l1","visible":"true"}),
        ),
        (
            "studio_movie",
            json!({"revision":revision(),"op":"trim","clip":"c1","start":8,"end":3}),
        ),
        (
            "studio_movie",
            json!({"revision":revision(),"op":"speed","clip":"c1","value":9}),
        ),
        (
            "studio_movie",
            json!({"revision":revision(),"op":"export","path":"file"}),
        ),
        ("studio_inspect", json!({"scene":"C:/work/hidden"})),
        ("studio_undo", json!({})),
    ] {
        assert!(
            catalog::validate(name, &args).is_err(),
            "accepted {name} with {args}"
        );
    }
}

#[test]
fn animation_controls_limit_frames_and_allow_hand_and_expression_keys() {
    let mut shot = json!({
       "scene":"s1","revision":revision(),"op":"render","subject":"rig3d","width":3840,"seconds":6,
       "quality":"high","exr":true,"depth":true,
       "keys":[{"frame":144,"bone":"hand.L","angle":18,"axis":"z"}],
       "reach":[{"frame":26,"side":"L","x":0.6,"z":1.4,"mix":0.7}],
       "face":[{"frame":12,"blink":0.4,"smile":0.3}]
    });
    assert_eq!(catalog::validate("studio_shot", &shot), Ok(Access::Review));
    shot["seconds"] = json!(7);
    assert!(catalog::validate("studio_shot", &shot).is_err());
    shot["seconds"] = json!(6);
    shot["keys"][0]["frame"] = json!(145);
    assert!(catalog::validate("studio_shot", &shot).is_err());
    shot["keys"][0]["frame"] = json!(1);
    shot["reach"][0]["side"] = json!("other");
    assert!(catalog::validate("studio_shot", &shot).is_err());
}

#[test]
fn gesture_must_fit_its_parent_event() {
    let mut shot = json!({"op":"render","scene":"s1","revision":revision(),"subject":"rig2d",
        "sequence":[{"id":"start","action":"walk","start":5,"end":44,"phaseFrames":48,
        "gesture":{"action":"wave","offset":10,"length":30,"phaseIn":0.2,"phaseOut":0.9,"phaseFrames":54}}]});
    assert_eq!(catalog::validate("studio_shot", &shot), Ok(Access::Review));
    for (key, value) in [
        ("offset", json!(11)),
        ("length", json!(31)),
        ("phaseOut", json!(0.1)),
        ("phaseFrames", json!(451)),
        ("action", json!("run")),
    ] {
        let mut other = shot.clone();
        other["sequence"][0]["gesture"][key] = value;
        assert!(catalog::validate("studio_shot", &other).is_err());
    }
    shot["sequence"][0]["phaseFrames"] = json!(0);
    assert!(catalog::validate("studio_shot", &shot).is_err());
}
#[test]
fn hierarchy_and_cast_require_local_unique_names_and_closed_rig_fields() {
    let sample = json!({"op":"draft","scene":"s1","revision":revision(),"subject":"objects","seconds":1,"fps":12,
       "objects":[{"id":"platform","shape":"plane"},{"id":"post","parent":"platform","shape":"cylinder"}],
       "actors":[{"id":"a","subject":"rig2d","scale":0.75,"position":[-1,0,0],"sequence":[{"id":"jump","action":"jump","start":1,"end":12}]},
          {"id":"b","subject":"rig3d","face":[{"frame":4,"blink":1}]}]});
    assert_eq!(
        catalog::validate("studio_shot", &sample),
        Ok(Access::Review)
    );
    let mut cast = sample.clone();
    cast["objects"] = json!([]);
    assert_eq!(catalog::validate("studio_shot", &cast), Ok(Access::Review));
    for (path, value) in [
        ("/objects/1/parent", json!("post")),
        ("/objects/1/shape", json!("mesh")),
        ("/actors/1/id", json!("a")),
        ("/actors/0/id", json!("post")),
        ("/actors/0/sequence/0/end", json!(13)),
        ("/actors/1/face/0/frame", json!(24)),
        ("/actors/0/scale", json!(0)),
        ("/actors/0/id", json!("../cat")),
        ("/actors", json!(vec![sample["actors"][0].clone(); 9])),
    ] {
        let mut bad = sample.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(catalog::validate("studio_shot", &bad).is_err(), "{path}");
    }
    for (path, key, value) in [
        ("/objects/1", "asset", json!("a1")),
        ("/objects/0", "parent", json!("post")),
        ("/actors/1", "voice", json!(true)),
        ("/actors/1", "path", json!("sample.wav")),
    ] {
        let mut bad = sample.clone();
        bad.pointer_mut(path).unwrap()[key] = value;
        assert!(catalog::validate("studio_shot", &bad).is_err(), "{key}");
    }
}
#[test]
fn model_and_actor_pose_tracks_are_complete_bounded_and_sorted() {
    let read = json!({"asset":"g2","placement":"j3","offset":1,"limit":2});
    assert_eq!(catalog::validate("studio_inspect", &read), Ok(Access::Read));
    for args in [
        json!({"asset":"g2"}),
        json!({"placement":"j3"}),
        json!({"asset":"g2","placement":"j3","scene":"s1"}),
        json!({"asset":"a2","placement":"j3"}),
    ] {
        assert!(catalog::validate("studio_inspect", &args).is_err());
    }
    let key = json!({"frame":1,"position":[0,1,2],"rotation":[0,0,-720],"size":[0.05,1,2],"curve":"linear"});
    let mut end = key.clone();
    end["frame"] = json!(12);
    end["curve"] = json!("hold");
    let actor = json!({"frame":8,"position":[-2,0,0],"rotation":[0,0,36000],"scale":1.4});
    let shot = json!({"op":"draft","subject":"objects","fps":12,"seconds":1,"scene":"s1","revision":revision(),
      "objects":[{"shape":"mesh","asset":"g2","poses":[key,end]}],"actors":[{"id":"lead","poses":[actor]}]});
    assert_eq!(catalog::validate("studio_shot", &shot), Ok(Access::Review));
    for (path, bad) in [
        ("/objects/0/poses/1/frame", json!(1)),
        ("/objects/0/poses/1/frame", json!(13)),
        ("/objects/0/poses/1/size", json!([0.001, 1, 1])),
        ("/objects/0/poses/0", actor.clone()),
        ("/actors/0/poses/0", key.clone()),
        ("/actors/0/poses/0/scale", json!(5)),
        ("/actors/0/poses/0/rotation", json!([0, 0, 36001])),
        ("/actors/0/poses/0/position", json!([1, 2])),
        ("/actors/0/poses/0/frame", json!(13)),
    ] {
        let mut invalid = shot.clone();
        *invalid.pointer_mut(path).unwrap() = bad;
        assert!(
            catalog::validate("studio_shot", &invalid).is_err(),
            "{path}"
        );
    }
    let mut args = json!({"asset":"g2","placement":"j3","revision":revision(),"poses":[key,end]});
    assert_eq!(catalog::validate("studio_model", &args), Ok(Access::Review));
    args["poses"] = json!([]);
    assert_eq!(catalog::validate("studio_model", &args), Ok(Access::Review));
    let mut track = Vec::new();
    for frame in 1..=121 {
        let mut row = key.clone();
        row["frame"] = json!(frame);
        track.push(row);
    }
    args["poses"] = json!(track);
    assert!(catalog::validate("studio_model", &args).is_err());
    args["poses"].as_array_mut().unwrap().pop();
    assert_eq!(catalog::validate("studio_model", &args), Ok(Access::Review));
    args["poses"][1]["frame"] = json!(1);
    assert!(catalog::validate("studio_model", &args).is_err());
    args["poses"] = json!([key]);
    args["poses"][0]["file"] = json!("texture.png");
    assert!(catalog::validate("studio_model", &args).is_err());
}
#[test]
fn model_edits_require_scoped_references_and_checked_placement() {
    let args = json!({"revision":revision(),"asset":"g2","placement":"j3","rotation":[1,2,3],"color":"#abcDEF"});
    assert_eq!(catalog::validate("studio_model", &args), Ok(Access::Review));
    for (key, value) in [
        ("asset", json!("e703527e-b13f-4839-970f-44c44166d7d4")),
        ("asset", json!("a1")),
        ("placement", json!("g3")),
        ("position", json!([10, 10, -11])),
        ("rotation", json!([0, 0])),
        ("size", json!([0, 1, 1])),
        ("spin", json!([6, 0, 0])),
        ("roughness", json!(-0.5)),
        ("texture", json!("photo.png")),
        ("path", json!("private.obj")),
        ("name", json!("renamed")),
    ] {
        let mut invalid = args.clone();
        invalid[key] = value;
        assert!(
            catalog::validate("studio_model", &invalid).is_err(),
            "{key}"
        );
    }
    let empty = json!({"revision":revision(),"asset":"g1","placement":"j2"});
    assert!(catalog::validate("studio_model", &empty).is_err());
    let mut shot = json!({"op":"draft","scene":"s1","revision":revision(),"subject":"objects","objects":[{"shape":"mesh","asset":"g1"}]});
    assert_eq!(catalog::validate("studio_shot", &shot), Ok(Access::Review));
    shot["objects"][0]["shape"] = json!("box");
    assert!(catalog::validate("studio_shot", &shot).is_err());
    let mut open = json!({"op":"open","scene":"s1","layer":"l2","id":"b3","revision":revision()});
    assert_eq!(catalog::validate("studio_shot", &open), Ok(Access::Review));
    open["width"] = json!(960);
    assert!(catalog::validate("studio_shot", &open).is_err());
    open.as_object_mut().unwrap().remove("layer");
    assert!(catalog::validate("studio_shot", &open).is_err());
}
#[test]
fn motion_sequence_enforces_unique_ids_sorted_inclusive_frames_and_rig_only() {
    let mut v = json!({"op":"render","scene":"s1","revision":revision(),"seconds":2,"fps":24,
      "subject":"rig2d","sequence":[{"id":"rise","action":"jump","start":1,"end":16},
      {"id":"signal","action":"wave","start":17,"end":48,"side":"L","ease":"smooth","blend":3}]});
    assert_eq!(catalog::validate("studio_shot", &v), Ok(Access::Review));
    for (k, val) in [
        ("start", json!(16)),
        ("id", json!("rise")),
        ("end", json!(49)),
        ("gaze", json!("lens")),
        ("action", json!("code")),
    ] {
        let mut x = v.clone();
        x["sequence"][1][k] = val;
        assert!(catalog::validate("studio_shot", &x).is_err());
    }
    v["subject"] = json!("orbit");
    assert!(catalog::validate("studio_shot", &v).is_err());
}
