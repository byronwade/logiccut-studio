//! One feature gateway for native IPC and the capability-protected loopback API.
use crate::{ai_chat::{self, Code, Problem}, logiccut_bridge, scale::ChannelStore, StudioResult, StudioState};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
#[path = "phase7.rs"]
mod phase7;
#[path = "settings_store.rs"]
mod settings_store;

pub fn defaults() -> Value {
    json!({"shortcuts":{"projects":"Ctrl+O","save_version":"Ctrl+S","palette":"Ctrl+K","ai":"Ctrl+Shift+A","ai_alt":"Ctrl+/","record":"Ctrl+Shift+R","stream":"Ctrl+Shift+S","mute":"Ctrl+M","studio":"Ctrl+Shift+T","transition":"Space","help":"?","sidebar":"Ctrl+\\","new_chat":"Ctrl+N","left_drawer":"[","right_drawer":"]","theme":"Ctrl+Alt+T","scene_text":"T","scene_shape":"R","scene_insert":"/","scene_all":"Shift+1","scene_active":"Shift+2","cinema":"F","room_inputs":"7","room_design":"1","room_edit":"2","room_live":"3","room_color":"4","room_audio":"5","room_deliver":"6"},"layout":{"left":264,"right":320,"mixer":210,"left_open":true,"right_open":false,"bottom_open":true},"appearance":{"theme":"dark","room":"design","accent":"amber","density":"comfortable","preset":"Director","cinema":false}})
}
struct Data {
    stores: settings_store::Guards,
    settings: Value,
    scale: ChannelStore,
    destinations: BTreeMap<String, Value>,
    keys: BTreeMap<String, String>,
    active: Vec<String>,
    started_ms: Option<u64>,
    jobs: Value,
    events: Vec<Value>,
    mapping: Value,
    proposal: Value,
}
#[derive(Clone)]
pub struct Phase6 {
    pub(crate) project_session: Arc<Mutex<crate::productions::ProjectSession>>,
    pub studio: StudioState,
    pub root: PathBuf,
    data: Arc<Mutex<Data>>,
    pub(crate) output_lock: Arc<Mutex<()>>,
    ai_busy: Arc<std::sync::atomic::AtomicBool>,
    ai_active: Arc<Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>>,
    ai_closing: Arc<std::sync::atomic::AtomicBool>,
    progress: Arc<Mutex<Option<ai_chat::Progress>>>,
}
impl Phase6 {
    pub fn new(studio: StudioState, root: PathBuf) -> Self {
        // canonicalize() returns extended-length drive paths on Windows. The
        // recording boundary deliberately accepts ordinary C: paths only.
        let root = if cfg!(windows) {
            let text = root.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        } else {
            root
        };
        let base=crate::artifact_dir(&root);
        let skipped:Vec<String>=serde_json::from_value(crate::library::report()["skipped"].clone()).unwrap_or_default();
        let (stores,mut settings,destinations,keys)=settings_store::Guards::load(&base,&skipped);
        // Migrate old operator settings without discarding custom bindings.
        if settings.get("appearance").is_none() {
            settings["appearance"] = defaults()["appearance"].clone();
        }
        if settings["shortcuts"].get("scene_text").is_none()
            && settings["shortcuts"]["theme"] == "T"
            && !settings["shortcuts"].as_object().unwrap().values().any(|v|
                v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("Ctrl+Alt+T")))
        {
            settings["shortcuts"]["theme"] = json!("Ctrl+Alt+T");
        }
        for (key, value) in defaults()["shortcuts"].as_object().unwrap() {
            if settings["shortcuts"].get(key).is_none()
                && !settings["shortcuts"]
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|v| v.as_str().unwrap_or_default().eq_ignore_ascii_case(value.as_str().unwrap_or_default()))
            {
                settings["shortcuts"][key] = value.clone();
            }
        }
        migrate_setup(&mut settings, std::env::var_os(logiccut_bridge::FOLDER_VARIABLE).map(PathBuf::from));
        // A folder that has moved stays in the settings, but nothing runs from it.
        logiccut_bridge::use_folder(settings["processingFolder"].as_str()
            .and_then(|p| logiccut_bridge::check_folder(std::path::Path::new(p)).ok()));
        Self {
            studio,
            root,
            project_session:Default::default(),
            output_lock: Arc::new(Mutex::new(())),
            data: Arc::new(Mutex::new(Data {
                stores,
                settings,
                scale: ChannelStore::default(),
                destinations,
                keys,
                active: vec![],
                started_ms: None,
                jobs: json!({}),
                events: vec![],
                mapping: json!([]),
                proposal: Value::Null,
            })),
            ai_busy: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ai_active: Arc::new(Mutex::new(None)),
            ai_closing: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
        }
    }
    /// The folder Studio runs its processing tools from. Only the native file
    /// picker calls this. It is not an operation that a page can request.
    pub fn choose_processing(&self, folder: &std::path::Path) -> StudioResult<Value> {
        let folder = logiccut_bridge::check_folder(folder)?;
        {
            let mut d = self.data.lock().map_err(|_| "Settings are unavailable.")?;
            let mut settings = d.settings.clone();
            settings["processingFolder"] = json!(folder);
            valid_settings(&settings)?;
            d.stores.preferences.store(&settings)?;
            d.settings = settings;
        }
        logiccut_bridge::use_folder(Some(folder));
        Ok(logiccut_bridge::inspect())
    }
    pub fn cancel_ai(&self) -> bool {
        let active = self.ai_active.lock().unwrap();
        if let Some(cancel) = active.as_ref() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            true
        } else {
            false
        }
    }
    pub fn shutdown_ai(&self) {
        self.ai_closing
            .store(true, std::sync::atomic::Ordering::Release);
        self.cancel_ai();
    }
    pub fn set_ai_progress(&self, progress: ai_chat::Progress) {
        *self.progress.lock().unwrap() = Some(progress);
    }
    pub fn request(&self, op: &str, args: Value) -> StudioResult<Value> {
        crate::security::validate_paths(&args, &self.root)?;
        // A separate settings window may be saving a destination at the same
        // time as a countdown. Validate and start one reviewed set atomically.
        let _output = if matches!(op,"destination_start"|"destination_stop"|"destination_remove"|"destination_save") {
            Some(self.output_lock.lock().map_err(|_| "Output controls unavailable")?)
        } else { None };
        match op {
            "storage_status" => Ok(self.storage_status()),
            "bootstrap" => Ok(
                json!({"storage":self.storage_status(),"studio":self.studio.bootstrap()?,"settings":self.data.lock().unwrap().settings,"subscription":ai_chat::subscription(&ai_chat::auth_path()),"destinations":self.destinations(),"logiccut":logiccut_bridge::inspect(),"catalog":self.studio.tool_catalog()?}),
            ),
            "preview" => self.studio.live_preview_frame(),
            "layer_motion"=>self.studio.layer_motion(args),
            "direct"|"design_board"|"design_view"|"design_geometry"|"design_move"|"design_close"|"scene_link"|"graphic_add"|"design_duplicate"=>self.studio.design_action(op,args),
            "app_audio_list" | "app_audio_add" | "app_audio_mix" | "silence_capture" => self.studio.app_audio(op,args),
            "device_inventory" | "phone_discovery" | "phone_disconnect"
            | "device_route"
            | "camera_connect"
            | "mic_test"
            | "camera_options"
            | "window_list"
            | "camera_wall"
            | "camera_wall_heartbeat"
            | "camera_wall_stop"
            | "source_link"
            | "source_remove"
            | "recording_marker" => self.studio.device_action(op, args),
            "last_replay" => {
                let folder=crate::artifact_dir(&self.root).join("recordings");
                let mut info=self.studio.execute(|i| i.server.controller.last_replay().map_err(|e|e.to_string()))?;
                if let Some(file)=info["path"].as_str().filter(|p|!p.is_empty()){
                    let path=std::path::Path::new(file);
                    if path.parent()!=Some(folder.as_path()){return Ok(json!({}));}
                    let ready=path.metadata().is_ok_and(|m|m.is_file()&&m.len()>0);
                    info["ready"]=json!(ready);
                }
                Ok(info)
            }
            "memory_profile" => Ok(crate::memory::profile()),
            "native_state" => self
                .studio
                .native_gateway("phase8_native_state".into(), args),
            "microphones" => self
                .studio
                .native_gateway("phase4_list_microphones".into(), json!({})),
            "connect_microphone" => {
                let device = args["device_id"]
                    .as_str()
                    .ok_or("Microphone device id required")?;
                let name = args["name"].as_str().ok_or("Microphone name required")?;
                let scene = self.studio.bootstrap()?.active_scene;
                let source = self.studio.add_source(
                    scene,
                    name.into(),
                    "audio_input".into(),
                    Some(json!({"device_id":device})),
                )?;
                self.studio
                    .set_audio_tracks(name.into(), vec![1, 3], Some(0.0), Some(false))?;
                Ok(source)
            }
            "settings" => {
                if args.is_null() || args == json!({}) {
                    return Ok(self.data.lock().unwrap().settings.clone());
                }
                let mut args=args;
                valid_settings(&args)?;
                let mut d=self.data.lock().map_err(|_|"Settings are unavailable.")?;
                // Saving preferences never changes the processing folder.
                match d.settings.get("processingFolder") {
                    Some(folder)=>args["processingFolder"]=folder.clone(),
                    None=>{args.as_object_mut().map(|a|a.remove("processingFolder"));}
                }
                d.stores.preferences.store(&args)?;
                d.settings=args.clone();
                Ok(args)
            }
            "subscription" => Ok(ai_chat::subscription(&ai_chat::auth_path())),
            "subscription_probe" => ai_chat::account_probe(),
            "auth" => {
                let action = args["action"].as_str().ok_or("Missing auth action")?;
                match action {
                    "login" => ai_chat::login_start(true),
                    "login_start" => ai_chat::login_start(false),
                    "cancel_login" => {
                        ai_chat::cancel_login();
                        Ok(json!({"cancelled":true}))
                    }
                    "logout" => ai_chat::logout(),
                    _ => Err("Unknown auth action".into()),
                }
            }
            "tool" => self.tool(
                args["tool"].as_str().ok_or("Missing tool")?,
                args.get("arguments").cloned().unwrap_or(json!({})),
            ),
            "ai_events" => Ok(json!(self.data.lock().unwrap().events)),
            "chat" => self.chat(args),
            "cancel_ai" => Ok(json!({"cancelled":self.cancel_ai()})),
            "scale_seed" => {
                if self.studio.bootstrap()?.runtime.obs_mode == "native" {
                    return Err("Scale fixtures are available only in mock/test mode".into());
                }
                self.data.lock().unwrap().scale.seed(120);
                Ok(json!({"cameras":120,"microphones":120,"synthetic":true}))
            }
            "scale_window" => Ok(self.data.lock().unwrap().scale.window(
                args["kind"].as_str().unwrap_or(""),
                args["query"].as_str().unwrap_or(""),
                args["offset"].as_u64().unwrap_or(0) as usize,
                args["limit"].as_u64().unwrap_or(24) as usize,
                args["since"].as_u64().unwrap_or(0),
            )),
            "scale_bulk" => {
                let ids: Vec<String> =
                    serde_json::from_value(args["ids"].clone()).map_err(|e| e.to_string())?;
                self.data.lock().unwrap().scale.bulk(&ids, &args["patch"])
            }
            "destinations" => Ok(self.destinations()),
            "destination_save" => self.save_destination(args),
            "destination_remove" => {
                let id = args["id"].as_str().ok_or("Missing destination")?;
                {
                    let mut d = self.data.lock().unwrap();
                    if d.active.contains(&id.to_owned()) {
                        return Err("Stop this destination before removing it".into());
                    }
                    let mut destinations=d.destinations.clone();
                    let mut keys=d.keys.clone();
                    destinations.remove(id);
                    keys.remove(id);
                    d.stores.write_destinations(&destinations,&keys)?;
                    d.destinations=destinations;
                    d.keys=keys;
                }
                Ok(self.destinations())
            }
            "destination_start" => self.start_destinations(args.get("expected")),
            "destination_stop" => {
                let active = self.data.lock().unwrap().active.clone();
                let mut errors = vec![];
                for id in active {
                    match self
                        .studio
                        .native_gateway("phase6_stop_destination".into(), json!({"id":id}))
                    {
                        Ok(_) => self.data.lock().unwrap().active.retain(|s| s != &id),
                        Err(e) => errors.push(e),
                    }
                }
                if errors.is_empty() {
                    Ok(self.destinations())
                } else {
                    Err(errors.join("; "))
                }
            }
            "destination_test" => {
                let destinations = self.data.lock().unwrap().destinations.clone();
                let mut result = vec![];
                for (id, d) in destinations {
                    let url = d["server_url"].as_str().unwrap_or("");
                    let rest = url.split("://").nth(1).unwrap_or("");
                    let host = rest.split('/').next().unwrap_or("");
                    let address = if host.contains(':') {
                        host.to_owned()
                    } else {
                        format!(
                            "{host}:{}",
                            if url.starts_with("rtmps:") { 443 } else { 1935 }
                        )
                    };
                    use std::net::ToSocketAddrs;
                    let mut connect_ms = None;
                    let ok = address.to_socket_addrs().ok().is_some_and(|mut a| {
                        a.any(|a| {
                            let start = std::time::Instant::now();
                            let connected=std::net::TcpStream::connect_timeout(
                                &a,
                                std::time::Duration::from_millis(400),
                            )
                            .is_ok();
                            if connected { connect_ms=Some(start.elapsed().as_millis() as u64); }
                            connected
                        })
                    });
                    result.push(json!({"id":id,"connect_ms":connect_ms,"reachable":ok,"test":"TCP reachability only; no media or key sent"}));
                }
                Ok(json!(result))
            }
            "logiccut_inspect" => Ok(logiccut_bridge::inspect()),
            "logiccut_mapping" => {
                let mapping = args["mapping"]
                    .as_array()
                    .ok_or("mapping must be an array")?;
                if mapping.len() > 240 {
                    return Err("Maximum 240 ingest mappings".into());
                }
                self.data.lock().unwrap().mapping = json!(mapping);
                Ok(json!({"mapping":mapping}))
            }
            "logiccut_run" => self.queue_job(args),
            "logiccut_jobs" => Ok(self.data.lock().unwrap().jobs.clone()),
            "grade" | "retry_edit" | "recordings" | "recording_recover" | "proposal" | "proposal_review" | "proposal_dismiss"
            | "proposal_apply" | "export" => self.phase7(op, args),
            _ => Err(format!("Unknown Studio operation: {op}")),
        }
    }
    fn storage_status(&self) -> Value {
        let mut health=self.data.lock().unwrap().stores.status();
        health["migration"]=crate::library::report();
        health
    }
    fn destinations(&self) -> Value {
        let d = self.data.lock().unwrap();
        json!({"unavailable":d.stores.vault.notice(),"targets":d.destinations.values().collect::<Vec<_>>(),"active":d.active,"started_ms":if d.active.is_empty(){None}else{d.started_ms}})
    }
    fn save_destination(&self, mut args: Value) -> StudioResult<Value> {
        let name = args["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Name is required")?
            .to_owned();
        let url = args["server_url"]
            .as_str()
            .ok_or("RTMP URL required")?
            .to_owned();
        let authority = url
            .split("://")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .unwrap_or("");
        if !(url.starts_with("rtmp://") || url.starts_with("rtmps://"))
            || authority.is_empty()
            || authority.contains('@')
            || url.contains('?')
            || url.contains('#')
        {
            return Err(
                "Use an RTMP/RTMPS URL without embedded credentials, query, or fragment".into(),
            );
        }
        let id = args["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let key = args
            .as_object_mut()
            .unwrap()
            .remove("stream_key")
            .and_then(|v| v.as_str().map(str::to_owned));
        {
            let mut d = self.data.lock().unwrap();

            if d.active.contains(&id) {
                return Err("Stop this destination before editing it".into());
            }
            if d.destinations.len() >= 8 && !d.destinations.contains_key(&id) {
                return Err("Maximum 8 simultaneous destinations".into());
            }
            if d.keys.contains_key(&id) && d.destinations.get(&id).is_some_and(|d| d["server_url"] != url)
                && !key.as_ref().is_some_and(|k| !k.is_empty()) {
                return Err("Enter a new stream key when changing the server".into());
            }
            d.stores.vault.writable()?;
            let mut destinations=d.destinations.clone();
            let mut keys=d.keys.clone();
            let mut key_id=d.destinations.get(&id).map(|v|v["key_id"].clone()).unwrap_or(Value::Null);
            if let Some(key) = key.filter(|s| !s.is_empty()) {
                key_id=json!(uuid::Uuid::new_v4().to_string());
                keys.insert(id.clone(), protect(&key)?);
            }
            let key_present = keys.contains_key(&id);
            destinations.insert(id.clone(),json!({"id":id,"name":name,"server_url":url,"revision":uuid::Uuid::new_v4().to_string(),"enabled":args["enabled"].as_bool().unwrap_or(true),"key_present":key_present,"key_id":key_id,"stream_key":"********"}));
            d.stores.write_destinations(&destinations,&keys)?;
            d.destinations=destinations;
            d.keys=keys;
        }
        Ok(self.destinations())
    }
    fn start_destinations(&self, expected: Option<&Value>) -> StudioResult<Value> {
        let configs = {
            let d = self.data.lock().unwrap();
            d.stores.vault.loaded()?;
            let review = expected.ok_or("Review your destinations before going live.")?;
            let now: Vec<_> = d.destinations.iter().filter(|(_, v)| v["enabled"] == true)
                .map(|(id,v)|json!({"id":id,"revision":v["revision"].as_str().unwrap_or_default()})).collect();
            if !d.active.is_empty() || *review != json!(now) {
                return Err("Destinations changed. Please review them before going live.".into());
            }
            d.destinations
                .iter()
                .filter(|(id, v)| v["enabled"] == true && !d.active.contains(id))
                .map(|(id, v)| {
                    let key = d.keys.get(id).ok_or("A stream key is required")?;
                    Ok((id.clone(), v.clone(), unprotect(key)?))
                })
                .collect::<StudioResult<Vec<_>>>()?
        };
        if configs.is_empty() {
            return Err("Add and enable a streaming destination first".into());
        }
        let mut started = vec![];
        for (id, d, key) in configs {
            let result = self.studio.native_gateway(
                "phase6_start_destination".into(),
                json!({"id":id,"server_url":d["server_url"],"stream_key":key}),
            );
            if let Err(e) = result {
                for id in &started {
                    if self
                        .studio
                        .native_gateway("phase6_stop_destination".into(), json!({"id":id}))
                        .is_ok()
                    {
                        self.data.lock().unwrap().active.retain(|s| s != id)
                    }
                }
                return Err(e);
            }
            let mut data = self.data.lock().unwrap();
            if data.active.is_empty() { data.started_ms = Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64); }
            data.active.push(id.clone());
            started.push(id);
        }
        Ok(self.destinations())
    }
    fn queue_job(&self, args: Value) -> StudioResult<Value> {
        let lease=crate::movie::claim_write()?;
        let preset = args["preset"].as_str().ok_or("Missing preset")?.to_owned();
        if !["crispvoice", "speaker-switch", "silence-trim", "export"].contains(&preset.as_str()) {
            return Err("Unknown LogicCut preset".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let config = args.get("config").cloned().unwrap_or(json!({}));
        if !config["file"].is_string() && !config["mapping"].is_array() {
            return Err("Choose a file, or the camera and mic files, first".into());
        }
        // Covers reviewed proposals, exports, direct files and every camera/mic pair.
        self.studio
            .execute(|i| Ok(i.server.controller.recording_gate()))?
            .in_directory(crate::artifact_dir(&self.root).join("recordings"))
            .check(&config)
            .map_err(|e| e.to_string())?;
        {
            let mut d = self.data.lock().unwrap();
            if d.jobs.as_object().unwrap().len() >= 100 {
                let old: Vec<_> = d
                    .jobs
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(_, j)| j["status"] == "done" || j["status"] == "error")
                    .take(50)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in old {
                    d.jobs.as_object_mut().unwrap().remove(&id);
                }
            }
            if d.jobs
                .as_object()
                .unwrap()
                .values()
                .filter(|j| j["status"] == "running" || j["status"] == "queued")
                .count()
                >= 2
            {
                return Err("Two edits or exports are already running. Wait for one to finish.".into());
            }
            d.jobs[&id] = json!({"id":id,"preset":preset,"status":"queued"});
        }
        let this = self.clone();
        let job_id = id.clone();
        std::thread::spawn(move || {
            let _lease=lease;
            this.data.lock().unwrap().jobs[&job_id]["status"] = json!("running");
            let result = logiccut_bridge::run(&this.root, &job_id, &preset, config);
            let mut d = this.data.lock().unwrap();
            let j = &mut d.jobs[&job_id];
            j["status"] = json!(if result.is_ok() { "done" } else { "error" });
            j["result"] = match result {
                Ok(v) => v,
                Err(e) => json!({"error":obs_bridge::redact_text(&e)}),
            };
        });
        Ok(json!({"id":id,"status":"queued"}))
    }
    pub fn tool(&self, name: &str, args: Value) -> StudioResult<Value> {
        crate::security::validate_paths(&args, &self.root)?;
        let mut args = args;
        if matches!(
            name,
            "obs_set_audio_mixer"
                | "obs_set_scene_item_state"
                | "obs_configure_encoder"
                | "obs_configure_video"
                | "obs_configure_stream"
        ) {
            for key in ["patch", "state", "config"] {
                if let Some(Value::Object(values)) =
                    args.as_object_mut().and_then(|a| a.remove(key))
                {
                    args.as_object_mut().unwrap().extend(values);
                }
            }
        }
        match name {
            "studio_propose_edit" => self.phase7("proposal", args),
            "studio_apply_edit" => self.phase7("proposal_apply", args),
            "studio_grade" => self.phase7("grade", args),
            "obs_list_scenes" => self.studio.list_scenes(),
            "obs_select_scene" => {
                let name = args["name"]
                    .as_str()
                    .or(args["scene_id"].as_str())
                    .ok_or("Scene name or identifier required")?;
                let boot = self.studio.bootstrap()?;
                let scene = boot
                    .scenes
                    .iter()
                    .find(|s| s.name == name || s.id == name)
                    .ok_or("Scene unavailable")?;
                self.studio.select_scene(scene.name.clone())
            }
            "obs_create_scene" => self
                .studio
                .create_scene(args["name"].as_str().ok_or("Scene name required")?.into()),
            "obs_configure_replay_buffer" => {
                let seconds=args["max_seconds"].as_u64().and_then(|n|u32::try_from(n).ok()).ok_or("Choose the number of seconds to keep.")?;
                let megabytes=args["max_mb"].as_u64().and_then(|n|u32::try_from(n).ok()).ok_or("Choose a replay memory limit.")?;
                let directory=crate::artifact_dir(&self.root).join("recordings");
                self.studio.execute(move|i| i.server.controller.configure_replay_to(seconds,megabytes,Some(directory)).map_err(|e|e.to_string()))
            }
            "obs_save_replay" => self.studio.execute(|i|i.server.controller.save_replay(None).map_err(|e|e.to_string())),
            "obs_start_recording" => {
                let folder=crate::artifact_dir(&self.root).join("recordings");
                self.studio.execute(move|i|{
                    let container=i.server.controller.studio_container().to_owned();
                    let ext=match container.as_str(){"mkv"=>"mkv","mov"=>"mov",_=>"mp4"};
                    let path=folder.join(format!("{}.{}",uuid::Uuid::new_v4(),ext));
                    let config=i.recording_config(Some(path.to_string_lossy().into_owned()),None,Some(container),None)?;
                    i.call("obs_start_recording","Take",json!({"config":config}))
                })
            }
            "obs_stop_recording" => self.studio.stop_recording(Some(false)),
            "obs_list_cameras" => self
                .studio
                .list_cameras(args["refresh"].as_bool().unwrap_or(false)),
            "obs_select_camera" => self.studio.select_camera(
                args["device_id"]
                    .as_str()
                    .ok_or("Device id required")?
                    .into(),
                args["name"].as_str().unwrap_or("Camera").into(),
            ),
            "obs_connect_droidcam" => self.studio.connect_droidcam(
                args["wifi_ip"]
                    .as_str()
                    .ok_or("Phone address required")?
                    .into(),
                args["wifi_port"]
                    .as_u64()
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|v| *v > 0)
                    .ok_or("Valid port required")?,
                args["mode"].as_str().unwrap_or("wifi").into(),
                args["activate"].as_bool().unwrap_or(true),
                args["usb_device"].as_str().map(str::to_owned),
            ),
            "logiccut_inspect" | "logiccut_run" | "logiccut_jobs" | "logiccut_mapping" => {
                self.request(name, args)
            }
            "obs_list_microphones" => self.request("microphones", args),
            "obs_connect_microphone" => self.request("connect_microphone", args),
            "studio_start_destinations" => self.request("destination_start", args),
            "studio_stop_destinations" => self.request("destination_stop", args),
            _ if name.starts_with("obs_") => self.studio.raw_tool(name.into(), args),
            _ => Err("Tool is not in the Studio catalog".into()),
        }
    }
    fn chat(&self, args: Value) -> StudioResult<Value> {
        let progress = self
            .progress
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Arc::new(|_| {}));
        // A command answers with the sentence only. The event has the rest.
        self.chat_stream(args, progress.clone()).map_err(|e| {
            progress(e.event());
            e.text
        })
    }
    /// A message the person sent from the main window. Only this one may use
    /// their own key: it can cost them money.
    pub(crate) fn window_chat(&self, args: Value) -> StudioResult<Value> {
        crate::security::validate_paths(&args, &self.root)?;
        let progress = self.progress.lock().unwrap().clone();
        let progress = progress.unwrap_or_else(|| Arc::new(|_| {}));
        // A command answers with the sentence only. The event has the rest.
        self.chat_turn(args, progress.clone()).map_err(|e| {
            progress(e.event());
            e.text
        })
    }
    pub fn chat_stream(
        &self,
        args: Value,
        progress: ai_chat::Progress,
    ) -> std::result::Result<Value, Problem> {
        if ai_chat::own::named(&args["model"]) {
            return Err(Problem::says(ai_chat::own::MAIN_ONLY));
        }
        self.chat_turn(args, progress)
    }
    fn chat_turn(
        &self,
        args: Value,
        progress: ai_chat::Progress,
    ) -> std::result::Result<Value, Problem> {
        use std::sync::atomic::Ordering;
        if self.ai_closing.load(Ordering::Acquire) {
            return Err(Problem::says("Studio is closing"));
        }
        if self.ai_busy.swap(true, Ordering::AcqRel) {
            return Err(Problem::says("An AI turn is already running"));
        }
        struct Reset {
            busy: Arc<std::sync::atomic::AtomicBool>,
            active: Arc<Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>>,
        }
        impl Drop for Reset {
            fn drop(&mut self) {
                self.active.lock().unwrap().take();
                self.busy.store(false, Ordering::Release);
            }
        }
        let _reset = Reset {
            busy: self.ai_busy.clone(),
            active: self.ai_active.clone(),
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        *self.ai_active.lock().unwrap() = Some(cancel.clone());
        if self.ai_closing.load(Ordering::Acquire) {
            cancel.store(true, Ordering::Release);
        }
        let prompt = args["prompt"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 16_000)
            .ok_or_else(|| Problem::says("Enter a prompt under 16000 characters"))?;
        progress(json!({"type":"progress","stage":"accepted"}));
        if cancel.load(Ordering::Acquire) {
            return Err(Problem::cancelled());
        }
        let plan = if let Some(plan) = direct_plan(prompt) {
            plan
        } else if args["context"]["protocol"]=="studio-actions/v1" {
            let context=&args["context"];
            let placement=context["workspace"]=="model-motion";
            let set=context["workspace"]=="set-builder";
            let direction=context["workspace"]=="animation"&&context["performance"].is_object();
            if context.to_string().len()>280_000||context["previous_exchanges"].as_array().is_some_and(|v|v.len()>12){
                return Err(Problem::new(Code::TooLong,"This conversation is too large. Open a new chat and select a layer."));
            }
            if ai_chat::own::named(&args["model"]) {
                use crate::assistant as a;
                let catalog=if placement {a::placement_catalog()} else if set {a::set_catalog()} else if direction {a::direction_catalog()} else {a::catalog()};
                let turn=ai_chat::own::turn(&args,prompt,catalog,progress.clone(),cancel.clone());
                // Stop and the notice are not errors. The rest are Studio's own sentences.
                let (plan,used,company)=turn.map_err(|e|if cancel.load(Ordering::Acquire){Problem::cancelled()}else if e==ASSISTANT_NOTICE{Problem::pause(e)}else{Problem::says(e)})?;
                if cancel.load(Ordering::Acquire){return Err(Problem::cancelled());}
                let read=if placement {a::read_placement(&plan,&context["placement"])} else if set {a::read_set(&plan)} else if direction {a::read_direction(&plan)} else {a::read_plan(&plan)};
                let mut result=read.map_err(Problem::says)?;
                result["engine"]=json!(company);
                result["model_used"]=used;
                return Ok(result);
            }
            // Local requests above never leave this computer. This one would.
            let told={
                let d=self.data.lock().map_err(|_|Problem::says("Settings are unavailable."))?;
                notice_read(&d.settings,&args)
            };
            if !told&&ai_chat::connected(){return Err(Problem::pause(ASSISTANT_NOTICE));}
            let (plan,used)=ai_chat::plan_turn_stream_cancellable(
                ai_chat::Ask{model:args["model"].as_str(),effort:args["effort"].as_str()},prompt,
                if placement {crate::assistant::placement_catalog()} else if set {crate::assistant::set_catalog()} else if direction {crate::assistant::direction_catalog()} else {crate::assistant::catalog()}, context.clone(), progress.clone(), cancel.clone()
            )?;
            if cancel.load(Ordering::Acquire){return Err(Problem::cancelled());}
            let read=if placement {crate::assistant::read_placement(&plan,&context["placement"])} else if set {crate::assistant::read_set(&plan)} else if direction {crate::assistant::read_direction(&plan)} else {crate::assistant::read_plan(&plan)};
            let mut result=read.map_err(Problem::says)?;
            result["model_used"]=used;
            return Ok(result);
        } else {
            return Err(Problem::says("Reload Studio, then send this message again."));
        };
        let calls = plan["calls"].as_array().ok_or(Code::Other)?;
        if calls.len() > 8 {
            return Err(Problem::says("Maximum 8 tools per turn"));
        }
        let mut cards = vec![];
        for call in calls {
            if cancel.load(Ordering::Acquire) {
                return Err(Problem::cancelled());
            }
            let tool = call["tool"].as_str().ok_or(Code::Other)?;
            let input: Value =
                serde_json::from_str(call["arguments_json"].as_str().unwrap_or("{}"))
                    .map_err(|_| Code::Other)?;
            let id = uuid::Uuid::new_v4().to_string();
            let running = json!({"id":id,"tool":tool,"arguments":obs_bridge::redact(input.clone()),"status":"running"});
            {
                let mut d = self.data.lock().unwrap();
                if d.events.len() >= 100 {
                    d.events.drain(..50);
                }
                d.events.push(running.clone());
            }
            progress(json!({"type":"tool_progress","card":running}));
            let start = std::time::Instant::now();
            // Publication always goes through the reviewed destinations
            // and the visible cancellable countdown in the main window.
            let result = if matches!(tool, "studio_start_destinations"|"studio_stop_destinations"|"obs_start_stream"|"obs_start_streaming"|"obs_configure_stream"|"obs_stop_stream"|"obs_stop_streaming"|"obs_start_virtual_cam"|"obs_start_virtual_camera")||broadcast_hotkey(tool,&input) {
                Err("Use the broadcast controls to review and confirm this output.".into())
            }else{self.assistant_tool(&args,tool,input)};
            let mut card = running;
            card["status"] = json!(if result.is_ok() { "done" } else { "error" });
            card["result"] = match result {
                Ok(v) => obs_bridge::redact(v),
                Err(e) => json!({"error":obs_bridge::redact_text(&e)}),
            };
            card["duration_ms"] = json!(start.elapsed().as_millis());
            {
                let mut d = self.data.lock().unwrap();
                if let Some(v) = d.events.iter_mut().find(|v| v["id"] == id) {
                    *v = card.clone();
                }
            }
            progress(json!({"type":"tool_progress","card":card}));
            cards.push(card);
        }
        Ok(
            json!({"reply":crate::assistant::answer(&plan),"cards":cards,"engine":if direct_plan(prompt).is_some(){"Studio local tools"}else{"ChatGPT subscription"}}),
        )
    }
}
/// The page shows the full notice when it sees this reply.
pub const ASSISTANT_NOTICE: &str = "Read what the assistant sends before your first message.";
/// Raise this when the assistant starts to send something new.
pub(crate) const NOTICE_VERSION: u64 = 1;
fn notice_read(settings: &Value, args: &Value) -> bool {
    args["acknowledged"] == true || settings["assistantNotice"].as_u64().unwrap_or(0) >= NOTICE_VERSION
}
/// A saved shortcut can start or stop a broadcast as well.
fn broadcast_hotkey(tool: &str, input: &Value) -> bool {
    tool == "obs_trigger_hotkey"
        && input["action"].as_str().is_some_and(|a| {
            let a = a.to_ascii_lowercase();
            a.contains("stream") || a.contains("virtual_cam")
        })
}
/// Carry an earlier setup over once. A phone that was connected before gives
/// its address, and a scripted setup can name its processing folder.
fn migrate_setup(settings: &mut Value, folder: Option<PathBuf>) {
    let last = &settings["lastCamera"];
    if last["kind"] == "droidcam_obs" && settings["appearance"]["phoneHost"].is_null() {
        if let Some((host, _)) = last["id"].as_str().and_then(|id| id.rsplit_once(':')) {
            if host.parse::<std::net::IpAddr>().is_ok() {
                settings["appearance"]["phoneHost"] = json!(host);
            }
        }
    }
    if settings.get("processingFolder").is_none() {
        if let Some(folder) = folder.and_then(|p| logiccut_bridge::check_folder(&p).ok()) {
            settings["processingFolder"] = json!(folder);
        }
    }
}
pub fn direct_plan(prompt: &str) -> Option<Value> {
    let text = prompt.trim();
    let p = text.to_lowercase();
    let (tool, args) = if let Some(s) = text.strip_prefix('/') {
        let (name, raw) = s.split_once(' ').unwrap_or((s, "{}"));
        (name.to_owned(), serde_json::from_str(raw).ok()?)
    } else if ["list scenes", "show scenes", "inspect studio"].contains(&p.as_str()) {
        ("obs_list_scenes".into(), json!({}))
    } else if p == "list cameras" {
        ("obs_list_cameras".into(), json!({}))
    } else if p == "inspect logiccut" {
        ("logiccut_inspect".into(), json!({}))
    } else if let Some(name) = text.strip_prefix("switch scene ") {
        ("obs_select_scene".into(), json!({"name":name}))
    } else if p == "start recording" {
        ("obs_start_recording".into(), json!({}))
    } else if p == "stop recording" {
        ("obs_stop_recording".into(), json!({}))
    } else if p == "enable studio mode" || p == "disable studio mode" {
        (
            "obs_set_studio_mode".into(),
            json!({"enabled":p.starts_with("enable")}),
        )
    } else if p == "transition" {
        ("obs_transition_to_program".into(), json!({}))
    } else {
        return None;
    };
    Some(
        json!({"reply":"Studio tool results","calls":[{"tool":tool,"arguments_json":args.to_string()}]}),
    )
}
impl Phase6 {
    /// The camera that may turn on at startup, if the person asked for that.
    pub(crate) fn camera_to_reconnect(&self) -> Value {
        self.data
            .lock()
            .ok()
            .filter(|d| d.settings["reconnectCamera"] == true)
            .map_or(Value::Null, |d| d.settings["lastCamera"].clone())
    }
}
fn valid_settings(v: &Value) -> StudioResult<()> {
    let shortcuts = v["shortcuts"]
        .as_object()
        .ok_or("Shortcuts must be an object")?;
    let mut seen = std::collections::HashSet::new();
    for (k, value) in shortcuts {
        let s = value.as_str().ok_or("Shortcut must be text")?;
        if s.is_empty() || s.len() > 50 || !seen.insert(s.to_lowercase()) {
            return Err(format!("Invalid or duplicate shortcut: {k}"));
        }
    }
    if !v["layout"].is_object() {
        return Err("Layout must be an object".into());
    }
    for field in ["left","right","mixer"] {
        if v["layout"].get(field).is_some_and(|a|!a.is_number()){return Err("Invalid panel size.".into());}
    }
    for field in ["left_open","right_open","bottom_open"]{
        if v["layout"].get(field).is_some_and(|a|!a.is_boolean()){return Err("Invalid panel state.".into());}
    }
    if v.get("lastProduction").is_some_and(|id|!id.is_null()&&!id.as_str().is_some_and(|id|uuid::Uuid::parse_str(id).is_ok())){
        return Err("Invalid project reference.".into());
    }
    if v.get("reconnectCamera").is_some_and(|on|!on.is_boolean())
        || v.get("lastCamera").is_some_and(|c|!c.is_null()&&!["kind","id"].iter().all(|k|c[k].as_str().is_some_and(|s|s.len()<=1024))) {
        return Err("Invalid camera preference.".into());
    }
    if v.get("processingFolder").is_some_and(|p|!p.as_str().is_some_and(|p|p.len()<=1024)) {
        return Err("Invalid processing folder.".into());
    }
    if v.get("assistantNotice").is_some_and(|n|!n.is_u64()) {
        return Err("Invalid assistant preference.".into());
    }
    if let Some(appearance) = v.get("appearance") {
        if !["dark", "obsidian", "light"].contains(&appearance["theme"].as_str().unwrap_or(""))
            || !["inputs", "edit", "live", "color", "audio", "deliver", "plugins","design"]
                .contains(&appearance["room"].as_str().unwrap_or(""))
        {
            return Err("Invalid theme or room".into());
        }
    }
    if let Some(appearance) = v.get("appearance") {
        for (key, allowed) in [
            ("accent", &["amber", "cobalt", "emerald", "steel"][..]),
            ("density", &["compact", "comfortable", "spacious"][..]),
            (
                "preset",
                &[
                    "Minimal Canvas",
                    "Director",
                    "Live Switcher",
                    "Audio & Color",
                    "AI-First",
                    "Custom",
                ][..],
            ),
        ] {
            if let Some(value) = appearance.get(key) {
                if !value.as_str().is_some_and(|s| allowed.contains(&s)) {
                    return Err(format!("Invalid appearance setting: {key}"));
                }
            }
        }
    }
    Ok(())
}
#[cfg(windows)]
fn crypt(text: &[u8], encrypt: bool) -> StudioResult<Vec<u8>> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            out: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            out: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(p: *mut c_void) -> *mut c_void;
    }
    unsafe {
        let input = Blob {
            len: text.len() as u32,
            data: text.as_ptr() as *mut u8,
        };
        let mut out = Blob {
            len: 0,
            data: std::ptr::null_mut(),
        };
        let nil = std::ptr::null_mut();
        let ok = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                nil,
                nil,
                1,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                nil,
                nil,
                1,
                &mut out,
            )
        };
        if ok == 0 {
            return Err("Windows stream key vault unavailable".into());
        }
        let v = std::slice::from_raw_parts(out.data, out.len as usize).to_vec();
        LocalFree(out.data.cast());
        Ok(v)
    }
}
pub(crate) fn protect(s: &str) -> StudioResult<String> {
    use base64::Engine;
    #[cfg(windows)]
    return Ok(base64::engine::general_purpose::STANDARD.encode(crypt(s.as_bytes(), true)?));
    #[cfg(not(windows))]
    {
        let _ = s;
        Err("Windows vault required".into())
    }
}
pub(crate) fn unprotect(s: &str) -> StudioResult<String> {
    use base64::Engine;
    #[cfg(windows)]
    return String::from_utf8(crypt(
        &base64::engine::general_purpose::STANDARD
            .decode(s)
            .map_err(|_| "Invalid vault entry")?,
        false,
    )?)
    .map_err(|_| "Invalid vault text".into());
    #[cfg(not(windows))]
    {
        let _ = s;
        Err("Windows vault required".into())
    }
}
#[tauri::command]
pub async fn studio_phase6(
    window: tauri::Window,
    state: tauri::State<'_, Phase6>,
    op: String,
    args: Option<Value>,
    project: Option<String>,
) -> StudioResult<Value> {
    let state = state.inner().clone();
    let detached = window.label() != "main";
    tauri::async_runtime::spawn_blocking(move || {
        state
            .from_window(&op, args.unwrap_or(json!({})), project, detached)
            .map(obs_bridge::redact)
            .map_err(|e| obs_bridge::redact_text(&e))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_turn_releases_busy_state_and_closing_rejects_new_turns() {
        let dir = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), dir.path().into());
        let cancel = gateway.clone();
        let result = gateway.chat_stream(
            json!({"prompt":"list scenes"}),
            Arc::new(move |_| {
                cancel.cancel_ai();
            }),
        );
        let stopped = result.unwrap_err().event();
        assert_eq!(stopped, json!({"type":"error","error":"AI turn cancelled"}));
        assert!(gateway
            .request("chat", json!({"prompt":"list scenes"}))
            .is_ok());
        gateway.shutdown_ai();
        assert!(gateway
            .request("chat", json!({"prompt":"list scenes"}))
            .unwrap_err()
            .contains("closing"));
        studio.shutdown().unwrap();
    }
    #[test]
    fn the_app_window_gets_the_code_of_a_problem() {
        let dir = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), dir.path().into());
        let events = Arc::new(Mutex::new(vec![]));
        let sink = events.clone();
        gateway.set_ai_progress(Arc::new(move |e| sink.lock().unwrap().push(e)));
        let args = json!({"prompt":"please help","acknowledged":true,"context":{"protocol":"studio-actions/v1"}});
        // The command itself can only answer with the sentence.
        assert_eq!(gateway.request("chat", args).unwrap_err(), "Sign in to ChatGPT first");
        let last = events.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last, json!({"type":"error","code":"signed_out","error":"Sign in to ChatGPT first"}));
        studio.shutdown().unwrap();
    }
    #[test]
    fn shortcuts_persist_and_reject_duplicates() {
        let d = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let s = Phase6::new(studio.clone(), d.path().into());
        let mut v = defaults();
        v["shortcuts"]["ai"] = json!("Alt+A");
        s.request("settings", v.clone()).unwrap();
        let next = Phase6::new(studio.clone(), d.path().into());
        assert_eq!(next.request("settings", Value::Null).unwrap(), v);
        v["shortcuts"]["record"] = json!("Alt+A");
        assert!(s.request("settings", v).is_err());
        studio.shutdown().unwrap();
    }
    #[test]
    fn only_the_picker_changes_the_processing_folder() {
        let d = tempfile::tempdir().unwrap();
        let tools = tempfile::tempdir().unwrap();
        std::fs::create_dir(tools.path().join("logiccut")).unwrap();
        for file in ["lc.py", "logiccut/__init__.py"] {
            std::fs::write(tools.path().join(file), "").unwrap();
        }
        let studio = StudioState::mock().unwrap();
        let s = Phase6::new(studio.clone(), d.path().into());
        let mut v = defaults();
        v["processingFolder"] = json!(tools.path());
        let saved = s.request("settings", v.clone()).unwrap();
        assert!(saved.get("processingFolder").is_none());
        assert!(logiccut_bridge::folder().is_none());
        assert!(s.request("choose_processing", json!({"folder":tools.path()})).is_err());
        let error = logiccut_bridge::run(d.path(), &uuid::Uuid::new_v4().to_string(), "silence-trim", json!({"mapping":[]})).unwrap_err();
        assert!(error.contains("Settings"), "{error}");
        assert!(s.choose_processing(d.path()).is_err());
        s.choose_processing(tools.path()).unwrap();
        // A page with an older copy of the settings can't clear or replace it.
        for value in [Value::Null, json!("C:\\Elsewhere")] {
            let mut stale = defaults();
            if value.is_string() { stale["processingFolder"] = value; }
            assert_eq!(s.request("settings", stale).unwrap()["processingFolder"], json!(tools.path()));
        }
        let next = Phase6::new(studio.clone(), d.path().into());
        assert_eq!(next.request("settings", Value::Null).unwrap()["processingFolder"], json!(tools.path()));
        assert_eq!(logiccut_bridge::folder().unwrap(), tools.path());
        std::fs::remove_file(tools.path().join("lc.py")).unwrap();
        Phase6::new(studio.clone(), d.path().into());
        assert!(logiccut_bridge::folder().is_none());
        studio.shutdown().unwrap();
    }
    #[test]
    fn the_model_waits_until_the_notice_is_read() {
        let mut settings = defaults();
        assert!(!notice_read(&settings, &json!({"prompt":"hi"})));
        assert!(!notice_read(&settings, &json!({"acknowledged":"true"})));
        assert!(notice_read(&settings, &json!({"acknowledged":true})));
        settings["assistantNotice"] = json!(NOTICE_VERSION);
        valid_settings(&settings).unwrap();
        assert!(notice_read(&settings, &json!({})));
        settings["assistantNotice"] = json!("yes");
        assert!(valid_settings(&settings).is_err());
    }
    #[test]
    fn an_earlier_setup_carries_over_once() {
        let mut old = defaults();
        old["lastCamera"] = json!({"kind":"droidcam_obs","id":"192.0.2.10:4747"});
        migrate_setup(&mut old, None);
        assert_eq!(old["appearance"]["phoneHost"], "192.0.2.10");
        assert!(old.get("processingFolder").is_none());
        valid_settings(&old).unwrap();
        old["appearance"]["phoneHost"] = json!("");
        migrate_setup(&mut old, Some("C:\\Missing".into()));
        assert_eq!(old["appearance"]["phoneHost"], "", "A cleared address stays cleared");
        assert!(old.get("processingFolder").is_none());
        for camera in [json!({"kind":"droidcam_obs","id":"usb:abc"}), json!({"kind":"dshow_input","id":"Cam:1"})] {
            let mut other = defaults();
            other["lastCamera"] = camera;
            let before = other.clone();
            migrate_setup(&mut other, None);
            assert_eq!(other, before);
        }
    }
    #[test]
    fn chat_can_not_reach_a_broadcast_through_a_shortcut() {
        let d = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let s = Phase6::new(studio.clone(), d.path().into());
        for action in ["start_stream", "stop_stream", "start_virtual_cam", "STOP_VIRTUAL_CAM"] {
            let v = s.request("chat", json!({"prompt":format!("/obs_trigger_hotkey {{\"action\":\"{action}\"}}")})).unwrap();
            assert!(v["cards"][0]["result"]["error"].as_str().unwrap().contains("broadcast controls"), "{v}");
        }
        assert!(!broadcast_hotkey("obs_trigger_hotkey", &json!({"action":"scene:Main"})));
        studio.shutdown().unwrap();
    }
    #[test]
    fn live_chat_tool_executes_and_unknown_tool_is_error() {
        let d = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let s = Phase6::new(studio.clone(), d.path().into());
        let v = s.request("chat", json!({"prompt":"list scenes"})).unwrap();
        assert_eq!(v["cards"][0]["status"], "done");
        assert!(s.tool("shell", json!({})).is_err());
        let v = s
            .request(
                "chat",
                json!({"prompt":"/obs_select_scene {\"name\":\"missing\"}"}),
            )
            .unwrap();
        assert_eq!(v["cards"][0]["status"], "error");
        studio.shutdown().unwrap();
    }
    #[test]
    fn stream_keys_are_masked_and_windows_vault_survives_reload() {
        let d = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let s = Phase6::new(studio.clone(), d.path().into());
        let v=s.request("destination_save",json!({"name":"Test","server_url":"rtmp://localhost/live","stream_key":"secret-phase6-key"})).unwrap();
        assert!(!v.to_string().contains("secret-phase6-key"));
        let disk =
            std::fs::read_to_string(crate::artifact_dir(d.path()).join("phase6-destinations.json")).unwrap();
        assert!(!disk.contains("secret-phase6-key"));
        let next = Phase6::new(studio.clone(), d.path().into());
        assert_eq!(next.destinations()["targets"].as_array().unwrap().len(), 1);
        assert!(s.request("destination_start", json!({})).unwrap_err().contains("Review"));
        assert!(s.request("destination_start", json!({"expected":[]})).is_err());
        s.request("destination_start", json!({"expected":[{"id":v["targets"][0]["id"],"revision":v["targets"][0]["revision"]}]})).unwrap();
        assert!(s
            .request("destination_remove", json!({"id":v["targets"][0]["id"]}))
            .is_err());
        s.request("destination_stop", json!({})).unwrap();
        studio.shutdown().unwrap();
    }
}
