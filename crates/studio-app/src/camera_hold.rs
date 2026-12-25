//! A camera never turns on at startup unless the person asked for it.
//!
//! Reopening the last project keeps its camera sources in place and holds
//! them off. "Reconnect my last camera" lets one through: the exact device
//! they used last. A missing device is never replaced by another one.
use super::*;

pub(super) const HELD: &str = "studio_held";
const DSHOW: &str = "dshow_input";
const PHONE: &str = "droidcam_obs";

fn switch(kind: &str) -> Option<&'static str> {
    match kind {
        DSHOW => Some("active"),
        PHONE => Some("activated"),
        _ => None,
    }
}
pub(super) fn is_on(kind: &str, settings: &Value) -> bool {
    match kind {
        PHONE => settings["activated"] == true,
        _ => settings["active"] != false,
    }
}
fn phone_uses_usb(settings: &Value) -> bool {
    matches!(settings["cur_dev_type"].as_u64(), Some(2 | 3))
}

/// The device behind a camera source, never its display name.
pub(super) fn identity(kind: &str, settings: &Value) -> Option<Value> {
    let text = |key: &str| settings[key].as_str().filter(|s| !s.is_empty());
    let id = match kind {
        DSHOW => text("video_device_id")?.to_owned(),
        PHONE if phone_uses_usb(settings) => format!("usb:{}", text("cur_dev_id")?),
        PHONE => format!("{}:{}", text("wifi_ip")?, settings["app_port"].as_u64()?),
        _ => return None,
    };
    Some(json!({"kind":kind,"id":id}))
}

/// Windows can open a similarly named camera when the saved one is missing, so
/// the exact device must be listed. A USB phone can't be confirmed without
/// contacting it, so it always waits.
fn may_reconnect(kind: &str, settings: &Value, last: &Value, listed: &Value) -> bool {
    identity(kind, settings).is_some_and(|id| {
        id["kind"] == last["kind"] && id["id"] == last["id"]
    }) && if kind == DSHOW {
        is_listed(listed, &settings["video_device_id"])
    } else {
        !phone_uses_usb(settings)
    }
}
fn is_listed(cameras: &Value, device: &Value) -> bool {
    device.is_string()
        && cameras
            .as_array()
            .is_some_and(|list| list.iter().any(|c| c["device_id"] == *device))
}

fn cameras(collection: &mut Value) -> impl Iterator<Item = (String, &'static str, &mut Value)> {
    collection["sources"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .filter_map(|source| {
            let kind = source["id"].as_str()?.to_owned();
            let key = switch(&kind)?;
            if !source["settings"].is_object() {
                source["settings"] = json!({});
            }
            Some((kind, key, &mut source["settings"]))
        })
}

/// Turn cameras off in a collection that is about to load at startup. One that
/// the person had already turned off is left alone.
pub(super) fn hold(collection: &mut Value, last: &Value, listed: &Value) {
    for (kind, key, settings) in cameras(collection) {
        if is_on(&kind, settings) && !may_reconnect(&kind, settings, last, listed) {
            settings[key] = json!(false);
            settings[HELD] = json!(true);
        }
    }
}

/// Holding is a state of this session. A saved project keeps what the person set.
pub(super) fn unhold(collection: &mut Value) {
    for (_, key, settings) in cameras(collection) {
        if settings.as_object_mut().and_then(|s| s.remove(HELD)) == Some(json!(true)) {
            settings[key] = json!(true);
        }
    }
}

impl Inner {
    /// Turn on a held camera because the person asked for it. Does nothing to a
    /// camera that isn't held.
    pub(super) fn release_held(&mut self, source: &str) -> StudioResult<bool> {
        let found = self
            .server
            .controller
            .list_scenes()
            .into_iter()
            .find_map(|scene| {
                let item = scene.items.into_iter().find(|i| i.source.id == source)?;
                Some((scene.id, item.source))
            })
            .ok_or("This camera is no longer in the project.")?;
        let (scene, source) = found;
        let Some(key) = switch(source.kind.obs_id()).filter(|_| source.settings[HELD] == true)
        else {
            return Ok(false);
        };
        let phone = source.kind == SourceKind::DroidCam;
        let native = self.runtime.obs_mode == "native";
        if native && !phone {
            self.camera_inventory = self.camera_feature("phase4_list_cameras", json!({"refresh":false}))?;
            if !is_listed(&self.camera_inventory["connected_cameras"], &source.settings["video_device_id"]) {
                return Err(format!(
                    "{} isn’t connected. Plug it in and try again, or choose another camera.",
                    source.name
                ));
            }
        }
        // Release private previews before opening an exclusive driver.
        self.camera_wall.take();
        let set = |inner: &mut Self, on: bool| {
            inner
                .server
                .controller
                .update_source_settings(&scene, &source.id, json!({key:on,HELD:!on}), false)
                .map_err(|e| e.to_string())
        };
        let started = set(self, true).and_then(|_| {
            if !native {
                return Ok(Value::Null);
            }
            let (op, args) = if phone {
                ("phase4_activate_droidcam", json!({"source_id":source.id,"activate":true}))
            } else {
                ("phase4_start_camera", json!({"source_id":source.id}))
            };
            self.camera_feature(op, args)
        });
        if let Err(e) = started {
            let _ = set(self, false);
            return Err(e);
        }
        if phone {
            self.camera_defaults["droidcam"]["activated"] = json!(true);
        }
        self.follow_program();
        if self.active_camera["source_id"] == source.id {
            if let Some(server) = &self.preview_server {
                server.reset_camera();
            }
        }
        Ok(true)
    }
    fn camera_feature(&mut self, op: &str, args: Value) -> StudioResult<Value> {
        self.server
            .controller
            .backend_mut()
            .feature(op, &args)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Value {
        json!({"sources":[
            {"id":"dshow_input","name":"Desk","settings":{"video_device_id":"Cam:a"}},
            {"id":"dshow_input","name":"Twin","settings":{"video_device_id":"Cam:b","active":true}},
            {"id":"dshow_input","name":"Off","settings":{"video_device_id":"Cam:c","active":false}},
            {"id":"droidcam_obs","name":"Phone","settings":{"wifi_ip":"10.0.0.2","app_port":4747,"activated":true}},
            {"id":"droidcam_obs","name":"Cable","settings":{"cur_dev_type":3,"cur_dev_id":"x","activated":true}},
            {"id":"text_gdiplus","name":"Title","settings":{"text":"Hi"}}]})
    }
    fn on(v: &Value) -> Vec<&str> {
        v["sources"].as_array().unwrap().iter()
            .filter(|s| match s["id"].as_str().unwrap() {
                DSHOW => s["settings"]["active"] != false,
                PHONE => s["settings"]["activated"] == true,
                _ => false,
            })
            .map(|s| s["name"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn startup_holds_every_camera_except_the_exact_last_one() {
        let listed = json!([{"device_id":"Cam:a","name":"Cam"},{"device_id":"Cam:b","name":"Cam"}]);
        let open = |last: Value, listed: &Value| {
            let mut v = project();
            hold(&mut v, &last, listed);
            v
        };
        assert!(on(&open(Value::Null, &listed)).is_empty());
        let a = json!({"kind":DSHOW,"id":"Cam:a"});
        assert_eq!(on(&open(a.clone(), &listed)), ["Desk"]);
        // The last camera is missing. Its twin has the same name and stays off.
        assert!(on(&open(a, &json!([{"device_id":"Cam:b","name":"Cam"}]))).is_empty());
        assert_eq!(on(&open(json!({"kind":PHONE,"id":"10.0.0.2:4747"}), &listed)), ["Phone"]);
        assert!(on(&open(json!({"kind":PHONE,"id":"10.0.0.3:4747"}), &listed)).is_empty());
        assert!(on(&open(json!({"kind":PHONE,"id":"usb:x"}), &listed)).is_empty());
        assert!(on(&open(json!({"kind":DSHOW,"id":"Cam:c"}), &json!([{"device_id":"Cam:c"}]))).is_empty());
    }

    #[test]
    fn saving_never_records_the_startup_hold() {
        let mut v = project();
        hold(&mut v, &Value::Null, &Value::Null);
        assert_eq!(v["sources"][0]["settings"][HELD], true);
        assert!(v["sources"][2]["settings"].get(HELD).is_none());
        unhold(&mut v);
        assert_eq!(on(&v), ["Desk", "Twin", "Phone", "Cable"]);
        assert!(!v.to_string().contains(HELD));
        let once = v.clone();
        unhold(&mut v);
        assert_eq!(v, once);
    }

    #[test]
    fn connecting_turns_on_only_the_chosen_camera() {
        let s = StudioState::mock().unwrap();
        s.execute(|i| {
            let c = &mut i.server.controller;
            let scene = c.create_scene("Cameras").map_err(|e| e.to_string())?;
            let mut ids = vec![];
            for (name, held) in [("One", true), ("Two", true), ("Mine", false)] {
                let item = c
                    .add_source(&scene.id, name, SourceKind::CameraDshow,
                        json!({"video_device_id":name,"active":false,HELD:held}))
                    .map_err(|e| e.to_string())?;
                ids.push(item.source.id);
            }
            assert!(i.release_held(&ids[0])?);
            assert!(!i.release_held(&ids[0])?);
            // Turned off by the person, so only they turn it back on.
            assert!(!i.release_held(&ids[2])?);
            assert!(i.release_held("gone").is_err());
            let scenes = i.server.controller.list_scenes();
            let items = &scenes.iter().find(|s| s.id == scene.id).unwrap().items;
            let state: Vec<_> = items.iter()
                .map(|i| (i.source.settings["active"] == true, i.source.settings[HELD] == true))
                .collect();
            assert_eq!(state, [(true, false), (false, true), (false, false)]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn the_connected_camera_is_the_active_one_and_exports_hide_the_hold() {
        let s = StudioState::mock().unwrap();
        s.execute(|i| {
            let mut ids = vec![];
            let scene = i.server.controller.create_scene("Two").map_err(|e| e.to_string())?.id;
            i.select("Two")?;
            for name in ["Low", "High"] {
                let item = i.server.controller
                    .add_source(&scene, name, SourceKind::CameraDshow,
                        json!({"video_device_id":name,"active":false,HELD:true}))
                    .map_err(|e| e.to_string())?;
                ids.push(item.source.id);
            }
            i.follow_program();
            assert_eq!(i.active_camera["device_id"], "High");
            // The tool route hides the startup hold. Undo still keeps it.
            let shared = i.call("obs_export_scene_collection", "Studio", json!({}))?;
            assert!(!shared.to_string().contains(HELD), "{shared}");
            assert!(i.server.controller.export_scene_collection().to_string().contains(HELD));
            i.release_held(&ids[0])?;
            assert_eq!(i.active_camera["device_id"], "Low");
            // Any other route that turns a camera on ends its hold as well.
            i.call("obs_update_source_settings", "High",
                json!({"scene":scene,"source":ids[1],"settings_patch":{"active":true}}))?;
            let scenes = i.server.controller.list_scenes();
            let high = scenes[i.active].items.iter().find(|s| s.source.id == ids[1]).unwrap();
            assert_eq!(high.source.settings["active"], true);
            assert!(high.source.settings[HELD] != true);
            i.follow_program();
            assert_eq!(i.active_camera["device_id"], "High");
            Ok(())
        })
        .unwrap();
    }
}
