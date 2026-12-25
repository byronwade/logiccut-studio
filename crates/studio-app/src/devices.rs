//! Device discovery and isolated audition stay on the capture owner thread.
//! Only an explicit route action changes a scene or its audio mix.
use super::*;
use preview_server::{CameraFeed, ScenePreview};
use std::time::Duration;

pub(super) struct CameraWall {
    pub(super) view: ScenePreview,
    pub(super) owner: String,
    pub(super) last_used: Instant,
}
impl CameraWall {
    pub fn expired(&self) -> bool {
        self.last_used.elapsed() > Duration::from_secs(12)
    }
}

fn string_field<'a>(args: &'a Value, key: &str) -> StudioResult<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Choose a valid {key}"))
}
fn listed(list: &Value, device: &str) -> StudioResult<String> {
    list.as_array()
        .and_then(|items| items.iter().find(|v| v["device_id"] == device))
        .and_then(|v| v["name"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "Device disconnected. Refresh the list and choose another input.".into())
}
fn is_camera(kind: &SourceKind) -> bool {
    matches!(kind, SourceKind::CameraDshow | SourceKind::DroidCam)
}
fn feed_list(cameras: &Value, scenes: &[SceneInfo], args: &Value) -> StudioResult<Vec<CameraFeed>> {
    let ids = args["devices"]
        .as_array()
        .filter(|v| (1..=9).contains(&v.len()))
        .ok_or("Select one to nine cameras")?;
    let mut feeds = Vec::new();
    for id in ids {
        let device = id
            .as_str()
            .filter(|d| !d.is_empty())
            .ok_or("Select a camera")?;
        let existing = scenes
            .iter()
            .flat_map(|s| &s.items)
            .find(|item| match item.source.kind {
                SourceKind::CameraDshow => item.source.settings["video_device_id"] == device,
                SourceKind::DroidCam => {
                    device == "droidcam_obs" && item.source.settings["activated"] != false
                }
                _ => false,
            })
            // A held source has no picture. Audition the camera on its own.
            .filter(|item| item.source.settings[camera_hold::HELD] != true)
            .map(|i| i.source.name.clone());
        if device == "monitor_capture"
            || (device == "droidcam_obs" && existing.is_none())
            || feeds.iter().any(|f: &CameraFeed| f.device == device)
        {
            return Err("Choose each connected camera once".into());
        }
        listed(cameras, device)?;
        feeds.push(CameraFeed {
            device: device.to_string(),
            existing,
        });
    }
    Ok(feeds)
}

impl Inner {
    fn start_wall(&mut self, args: &Value) -> StudioResult<Value> {
        let owner = string_field(args, "owner")?.to_owned();
        if self
            .camera_wall
            .as_ref()
            .is_some_and(|w| w.owner != owner && !w.expired())
        {
            return Err("Camera multiview is open in another window.".into());
        }
        let feeds = feed_list(
            &self.camera_inventory["connected_cameras"],
            &self.server.controller.list_scenes(),
            args,
        )?;
        let Backend::Native(b) = self.server.controller.backend() else {
            return Err("Camera previews need live capture.".into());
        };
        let lib = b.library();
        self.camera_wall.take();
        let view = ScenePreview::start_grid(lib, &feeds)?;
        let status = view.grid_status();
        self.camera_wall = Some(CameraWall {
            view,
            owner,
            last_used: Instant::now(),
        });
        Ok(status)
    }
    // Name changes and a hot-plug never redirect an action to another device.
    fn route_device(&mut self, args: &Value) -> StudioResult<Value> {
        let device = string_field(args, "device_id")?;
        let scene = self.scene(string_field(args, "scene")?)?;
        let is_program = self
            .server
            .controller
            .list_scenes()
            .get(self.active)
            .is_some_and(|s| s.id == scene.id);
        let switch = match string_field(args, "mode")? {
            "switch" => true,
            "add" => false,
            _ => return Err("Choose Add or Switch".into()),
        };
        let (kind, title, settings, key) = match string_field(args, "kind")? {
            "camera" => {
                if matches!(device, "droidcam_obs" | "monitor_capture") {
                    return Err("Choose a connected camera".into());
                }
                let name = listed(&self.camera_inventory["connected_cameras"], device)?;
                (
                    SourceKind::CameraDshow,
                    name,
                    json!({"video_device_id":device,"res_type":0,
                    "deactivate_when_not_showing":true,"studio_index":0}),
                    "video_device_id",
                )
            }
            "microphone" => {
                let mics = self
                    .server
                    .controller
                    .backend_mut()
                    .feature("phase4_list_microphones", &json!({}))
                    .map_err(|e| e.to_string())?;
                (
                    SourceKind::AudioInput,
                    listed(&mics["microphones"], device)?,
                    json!({"device_id":device}),
                    "device_id",
                )
            }
            "display" => {
                let name = listed(&self.camera_inventory["display_monitors"], device)?;
                (
                    SourceKind::DisplayCapture,
                    name,
                    json!({"monitor_id":device,"method":2,"capture_cursor":true,"force_sdr":false}),
                    "monitor_id",
                )
            }
            _ => return Err("Unknown device type".into()),
        };
        let mic = kind == SourceKind::AudioInput;
        let matches = |i: &&SceneItem| i.source.kind == kind && i.source.settings[key] == device;
        let existing = scene.items.iter().find(matches);
        let all = self.server.controller.list_scenes();
        let linked = all.iter().flat_map(|s| &s.items).find(matches);
        // Release private preview handles before opening an exclusive driver.
        if !mic && linked.is_none() {
            self.camera_wall.take();
        }
        // Choosing a camera that was held at startup turns it on.
        if !mic {
            if let Some(i) = existing.or(linked) {
                self.release_held(&i.source.id)?;
            }
        }
        let controller = &mut self.server.controller;
        let item = if let Some(i) = existing {
            i.clone()
        } else if let Some(i) = linked {
            controller
                .link_source(&scene.id, &i.source.id)
                .map_err(|e| e.to_string())?
        } else {
            let name = distinct_name(&all, &title);
            let item = controller
                .add_source(&scene.id, &name, kind.clone(), settings)
                .map_err(|e| e.to_string())?;
            if mic {
                controller
                    .set_audio_mixer(
                        &item.source.id,
                        AudioMixerPatch {
                            tracks: Some(vec![1, 3]),
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
            } else {
                phase4::fit_camera(controller, &scene.id, &item, true)?;
                // A camera switch should leave titles and logo layers on top.
                if switch {
                    if let Some(base) = scene
                        .items
                        .iter()
                        .find(|i| is_camera(&i.source.kind) && i.transform.visible)
                    {
                        controller
                            .set_scene_item_state(
                                &scene.id,
                                &item.source.id,
                                SceneItemState {
                                    order_position: Some(base.transform.order),
                                    ..Default::default()
                                },
                            )
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            item
        };
        if switch || !mic {
            for old in controller
                .list_scenes()
                .iter()
                .find(|s| s.id == scene.id)
                .unwrap()
                .items
                .clone()
            {
                let target = old.source.id == item.source.id;
                if !target && !switch {
                    continue;
                }
                if mic {
                    if old.source.kind == SourceKind::AudioInput && old.source.audio.muted == target
                    {
                        controller
                            .set_audio_mixer(
                                &old.source.id,
                                AudioMixerPatch {
                                    muted: Some(!target),
                                    ..Default::default()
                                },
                            )
                            .map_err(|e| e.to_string())?;
                    }
                } else if (target || is_camera(&old.source.kind)) && old.transform.visible != target
                {
                    controller
                        .set_scene_item_state(
                            &scene.id,
                            &old.source.id,
                            SceneItemState {
                                visible: Some(target),
                                ..Default::default()
                            },
                        )
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        if !mic && is_program {
            self.active_camera = json!({"device_id":device,"name":title,"kind":kind.obs_id(),
                "source_id":item.source.id,"preserve_placement":linked.is_some()});
            if let Some(server) = &self.preview_server {
                server.reset_camera();
            }
        }
        Ok(json!({"id":item.source.id,"name":item.source.name,"scene":scene.name}))
    }

    fn device_action(&mut self, op: &str, args: Value) -> StudioResult<Value> {
        let backend = |i: &mut Self, name: &str, data: &Value| {
            i.server
                .controller
                .backend_mut()
                .feature(name, data)
                .map_err(|e| e.to_string())
        };
        match op {
            "phone_discovery" => {
                if self.runtime.obs_mode!="native"{return Err("USB discovery needs a live session.".into());}
                let item=self.server.controller.list_scenes().into_iter().flat_map(|s|s.items).find(|i|i.source.kind==SourceKind::DroidCam);
                let data=backend(self,"phase4_refresh_droidcam",&json!({"source_id":item.map(|i|i.source.id)}))?;
                self.camera_inventory["droidcam_devices"]=data["droidcam_devices"].clone();
                Ok(data)
            },
            "phone_disconnect"=>{
                let scene=self.server.controller.list_scenes().get(self.active).cloned().ok_or("Select a scene")?;
                let item=scene.items.iter().find(|i|i.source.kind==SourceKind::DroidCam).ok_or("No phone camera in this scene")?;
                self.camera_wall.take();
                self.server.controller.update_source_settings(&scene.id,&item.source.id,json!({"activated":false,camera_hold::HELD:false}),false)
                    .map_err(|e|e.to_string())?;
                self.camera_defaults["droidcam"]["activated"]=json!(false);
                self.droidcam_reachable=false;
                backend(self,"phase4_activate_droidcam",&json!({"source_id":item.source.id,"activate":false}))
            },
            "device_inventory" => {
                if self.runtime.obs_mode != "native" {
                    return Ok(
                        json!({"connected_cameras":[],"microphones":[],"display_monitors":[]}),
                    );
                }
                // Never invoke phone refresh callbacks from automatic discovery.
                self.camera_inventory =
                    backend(self, "phase4_list_cameras", &json!({"refresh":false}))?;
                let mut info = self.camera_inventory.clone();
                let audio = backend(self, "phase4_list_microphones", &json!({}));
                match audio {
                    Ok(v) => info["microphones"] = v["microphones"].clone(),
                    Err(_) => info["microphone_error"] = json!("Could not list microphones."),
                }
                Ok(info)
            }
            "camera_options" => backend(self, "phase4_camera_options", &args),
            "window_list" => backend(self, "phase4_windows", &args),
            "mic_test" => backend(self, "phase4_test_microphone", &args),
            "camera_wall" => self.start_wall(&args),
            "camera_wall_heartbeat" | "camera_wall_stop" => {
                let owner = string_field(&args, "owner")?;
                if let Some(wall) = &mut self.camera_wall {
                    if wall.owner == owner {
                        if op == "camera_wall_stop" {
                            self.camera_wall.take();
                        } else {
                            wall.last_used = Instant::now();
                            return Ok(wall.view.grid_status());
                        }
                    }
                }
                Ok(Value::Null)
            }
            "device_route" => self.route_device(&args),
            "camera_connect" => self
                .release_held(string_field(&args, "source_id")?)
                .map(|on| json!({"connected":on})),
            "recording_marker" => self
                .server
                .controller
                .add_marker(string_field(&args, "label")?)
                .map(|m| json!(m))
                .map_err(|e| e.to_string()),
            "source_link" => self
                .server
                .controller
                .link_source(
                    string_field(&args, "scene")?,
                    string_field(&args, "source_id")?,
                )
                .map(|i| json!(i))
                .map_err(|e| e.to_string()),
            "source_remove" => {
                let item = self
                    .server
                    .controller
                    .remove_layer(
                        string_field(&args, "scene")?,
                        string_field(&args, "item_id")?,
                    )
                    .map_err(|e| e.to_string())?;
                if self.active_camera["source_id"] == item.source.id {
                    self.active_camera = json!({});
                }
                Ok(json!({"removed":true}))
            }
            _ => Err("Unknown device action".into()),
        }
    }
}

pub(super) fn distinct_name(scenes: &[SceneInfo], title: &str) -> String {
    let title = title.chars().take(110).collect::<String>();
    let mut name = title.clone();
    let mut n = 2;
    while scenes
        .iter()
        .any(|s| s.name == name || s.items.iter().any(|i| i.source.name == name))
    {
        name = format!("{title} {n}");
        n += 1;
    }
    name
}

impl StudioState {
    pub(super) fn device_action(&self, op: &str, args: Value) -> StudioResult<Value> {
        let op = op.to_string();
        self.execute(move |i| i.device_action(&op, args))
    }
}
