use super::*;

fn call(h: &LightingHub, op: &str, v: Value) -> Result<Value> {
    let epoch = h.0.lock().unwrap().epoch;
    h.command(op, &json!({"data":v,"epoch":epoch}), LiveCheck::default())
}
fn rehearsal() -> LightingHub {
    let h = LightingHub::default();
    call(&h, "demo", Value::Null).unwrap();
    let limits = json!({"floor":10,"ceiling":75,"warm":3200,"cool":6400});
    call(&h, "arm", json!({"key":limits,"fill":limits})).unwrap();
    h
}
fn scene() -> Value {
    json!({"scene":"scene-1","name":"Stage",
        "look":{"fade":650,"targets":{"key":{"level":52,"kelvin":5500},"fill":{"level":25,"kelvin":4900},
            "rim":{"level":35,"kelvin":5400}}}})
}
fn status(h: &LightingHub) -> Value {
    call(h, "status", Value::Null).unwrap()
}

#[test]
fn acknowledged_preview_restores_and_only_approved_armed_lights_follow() {
    let h = rehearsal();
    let first = status(&h)["panels"].clone();
    let cue = scene();
    assert!(call(&h, "cue", cue.clone()).is_err());
    assert_eq!(call(&h, "preview", cue.clone()).unwrap()["panels"], first);
    call(&h, "approve", cue.clone()).unwrap();
    let mut changed = cue.clone();
    changed["look"]["targets"]["key"]["level"] = json!(48);
    assert!(call(&h, "cue", changed).is_err());
    let after = call(&h, "cue", cue).unwrap();
    assert_eq!(after["panels"]["key"]["current"]["level"], 52);
    assert_eq!(after["panels"]["rim"], first["rim"]);
    assert_eq!(call(&h, "restore", Value::Null).unwrap()["panels"], first);
    assert!(!after.to_string().contains("Demo-"));
    assert_eq!(
        call(&h, "disarm", Value::Null).unwrap()["panels"],
        json!({})
    );
}
#[test]
fn targets_respect_limits_and_reject_raw_commands() {
    let h = rehearsal();
    for (key, bad) in [
        ("level", json!(90)),
        ("level", json!(0)),
        ("kelvin", json!(3100)),
        ("kelvin", json!(7100)),
        ("ip", json!("test")),
        ("on", json!(false)),
        ("level", json!(42.1)),
    ] {
        let mut c = scene();
        c["look"]["targets"]["key"][key] = bad;
        assert!(call(&h, "approve", c).is_err());
    }
    let mut c = scene();
    c["look"]["fade"] = json!(10);
    assert!(call(&h, "approve", c).is_err());
    let mut c = scene();
    c["look"]["targets"].as_object_mut().unwrap().remove("fill");
    assert!(call(&h, "approve", c).is_err());
    assert_eq!(status(&h)["approved"], json!([]));
    assert_eq!(status(&h)["panels"]["key"]["current"]["level"], 40);
}
#[test]
fn delayed_messages_cannot_rearm_or_change_a_disarmed_session() {
    let h = rehearsal();
    let first = status(&h);
    let guard = Guard::default();
    h.0.lock().unwrap().job = Some(guard.clone());
    assert!(call(&h, "approve", scene()).is_err());
    assert_eq!(call(&h, "hold", Value::Null).unwrap()["held"], true);
    assert!(check(&guard).is_err());
    h.0.lock().unwrap().job = None;
    assert!(call(&h, "approve", scene()).is_err());
    call(&h, "resume", Value::Null).unwrap();
    call(&h, "disarm", Value::Null).unwrap();
    assert!(h
        .command(
            "demo",
            &json!({"epoch":first["epoch"]}),
            LiveCheck::default()
        )
        .is_err());
    assert_eq!(status(&h)["panels"], json!({}));
}
#[test]
fn loss_of_readback_identity_power_or_manual_override_stops_group() {
    for fault in ["manual", "offline", "unconfirmed", "identity"] {
        let h = rehearsal();
        let cue = scene();
        call(&h, "approve", cue.clone()).unwrap();
        call(&h, "testFault", json!({"slot":"key","fault":fault})).unwrap();
        assert!(call(&h, "cue", cue).is_err());
        let s = status(&h);
        assert_eq!(s["held"], true);
        assert_eq!(s["approved"], json!([]));
        assert_eq!(s["panels"]["fill"]["current"]["level"], 22);
    }
}
#[test]
fn fades_are_monotonic_bounded_and_finish_at_exact_mired_values() {
    for (start, target) in [
        (
            Reading {
                level: 100,
                mired: 344,
            },
            Reading {
                level: 1,
                mired: 143,
            },
        ),
        (
            Reading {
                level: 4,
                mired: 149,
            },
            Reading {
                level: 94,
                mired: 158,
            },
        ),
    ] {
        let steps = start.steps(target);
        let mut previous = start;
        for n in 1..=steps {
            let v = start.interpolate(target, n, steps);
            assert!(previous.level.abs_diff(v.level) <= 3 && previous.mired.abs_diff(v.mired) <= 5);
            assert!(v.mired.abs_diff(target.mired) <= previous.mired.abs_diff(target.mired));
            assert!(v.level.abs_diff(target.level) <= previous.level.abs_diff(target.level));
            previous = v;
        }
        assert_eq!(previous, target);
    }
}
#[test]
fn session_expiry_revokes_permissions_without_writes() {
    let h = rehearsal();
    call(&h, "approve", scene()).unwrap();
    h.0.lock().unwrap().rig.deadline = Some(Instant::now());
    let s = status(&h);
    assert_eq!(s["armed"], false);
    assert_eq!(s["approved"], json!([]));
    assert_eq!(s["panels"], json!({}));
    assert!(call(&h, "cue", scene()).is_err());
}
