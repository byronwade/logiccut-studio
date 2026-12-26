//! The OBS controller, MCP server and native session live on one owner thread.
//! Tauri shares only an Arc<Mutex<Sender>>; no unsafe Send for native handles.
use chrono::Utc;
use libobs_sys::{ObsLibrary, ObsRuntimePaths};
use logiccut_mcp::{
    DispatchRequest, LogicCutRunner, McpServer, MockLogicCutRunner, ProcessLogicCutRunner,
};
use obs_bridge::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub mod memory;
mod process_job;
pub mod security;
pub mod storage;
pub mod startup;
pub mod library;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, Weak},
    time::Instant,
};
pub type StudioResult<T> = std::result::Result<T, String>;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeStatus {
    pub obs_version: String,
    pub obs_dll_version: Option<String>,
    pub obs_mode: String,
    pub droidcam_detected: bool,
    pub core_plugins: Vec<PathBuf>,
    pub obs_running: bool,
    pub fallback_reason: Option<String>,
    pub logiccut_path: Option<PathBuf>,
    pub logiccut_available: bool,
}
/// Read-only inventory; never controls obs64.exe or opens its devices.
pub fn obs_process_running() -> bool {
    phase4::process_running("obs64.exe")
}
fn allowed_logiccut_path(p: &std::path::Path) -> bool {
    let text = p.to_string_lossy().replace('/', "\\").to_lowercase();
    p.is_absolute()
        && text.starts_with("c:\\")
        // The processing folder is someone's working copy. Its tools run
        // through the job worker, which writes only to the Studio library.
        && !logiccut_bridge::folder().is_some_and(|folder| p.starts_with(folder))
}
pub fn discover_runtime(headless: bool) -> RuntimeStatus {
    let paths = ObsRuntimePaths::discover();
    let (version, _error) = match ObsLibrary::load_default() {
        Ok(lib) => (Some(lib.version_string()), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let running = obs_process_running();
    let mut r = RuntimeStatus {
        obs_version: "33.0.3".into(),
        obs_dll_version: version.clone(),
        obs_mode: "mock_fallback".into(),
        droidcam_detected: paths
            .as_ref()
            .is_ok_and(|p| p.droidcam_dll.is_file() && p.droidcam_data.is_dir()),
        core_plugins: paths
            .as_ref()
            .ok()
            .and_then(|p| p.core_plugins().ok())
            .unwrap_or_default(),
        obs_running: running,
        fallback_reason: None,
        logiccut_path: std::env::var_os("LOGICCUT_SCRIPT").map(PathBuf::from),
        logiccut_available: false,
    };
    r.logiccut_available = r
        .logiccut_path
        .as_ref()
        .is_some_and(|p| allowed_logiccut_path(p) && p.is_file());
    r.fallback_reason = if headless
        || cfg!(test)
        || std::env::var("LOGICCUT_MOCK_OBS").as_deref() == Ok("1")
    {
        Some("Headless/test or explicitly requested mock mode; capture devices untouched".into())
    } else {
        None
    };
    r
}
enum Backend {
    Mock(Box<MockBackend>),
    Native(Box<LibObsBackend>),
}
macro_rules! forward {($name:ident($($arg:ident:$ty:ty),*)->$ret:ty)=>{
 fn $name(&mut self,$($arg:$ty),*)->$ret{match self{Self::Mock(b)=>b.$name($($arg),*),Self::Native(b)=>b.$name($($arg),*)}}
}}
impl StudioBackend for Backend {
    forward!(feature(op:&str,args:&Value)->obs_bridge::Result<Value>);
    forward!(on_hotkey(keys:obs_bridge::Keys)->());
    forward!(keep_awake(cameras:&[obs_bridge::AwakeCamera],make_way:&[String])->());
    forward!(wake_again(source:&str)->());
    fn awake(&self) -> Vec<String> {
        match self {
            Self::Mock(b) => b.awake(),
            Self::Native(b) => b.awake(),
        }
    }
    fn has_picture(&self, source_id: &str) -> bool {
        match self {
            Self::Mock(b) => b.has_picture(source_id),
            Self::Native(b) => b.has_picture(source_id),
        }
    }
    fn output_running(&self) -> bool {
        match self {
            Self::Mock(b) => b.output_running(),
            Self::Native(b) => b.output_running(),
        }
    }
    fn transition_types(&self) -> Value {
        match self {
            Self::Mock(b) => b.transition_types(),
            Self::Native(b) => b.transition_types(),
        }
    }
    fn capabilities(&self) -> Value {
        match self {
            Self::Mock(b) => b.capabilities(),
            Self::Native(b) => b.capabilities(),
        }
    }

    fn recording_interruption(&self) -> Option<obs_bridge::RecordingInterruption> {
        match self {
            Self::Mock(b) => b.recording_interruption(),
            Self::Native(b) => b.recording_interruption(),
        }
    }
    fn recorded_size(&self) -> Option<[u32; 2]> {
        match self {
            Self::Mock(b) => b.recorded_size(),
            Self::Native(b) => b.recorded_size(),
        }
    }
    fn source_meter(&self, source_id: &str) -> Value {
        match self {
            Self::Mock(b) => b.source_meter(source_id),
            Self::Native(b) => b.source_meter(source_id),
        }
    }
    fn source_peak_db(&self, source_id: &str) -> Option<f32> {
        match self {
            Self::Mock(b) => b.source_peak_db(source_id),
            Self::Native(b) => b.source_peak_db(source_id),
        }
    }
    fn name(&self) -> &str {
        match self {
            Self::Mock(b) => b.name(),
            Self::Native(b) => b.name(),
        }
    }
    fn obs_version(&self) -> String {
        match self {
            Self::Mock(b) => b.obs_version(),
            Self::Native(b) => b.obs_version(),
        }
    }
    forward!(create_scene(scene:&SceneInfo)->obs_bridge::Result<()>);
    forward!(select_scene(scene:&str)->obs_bridge::Result<()>);
    forward!(add_source(scene:&str,item:&SceneItem)->obs_bridge::Result<()>);
    forward!(set_transform(item:&str,transform:&TransformSpec)->obs_bridge::Result<()>);
    forward!(add_filter(source:&str,filter:&FilterSpec)->obs_bridge::Result<()>);
    forward!(update_filter(source:&str,filter:&FilterSpec,enabled:bool)->obs_bridge::Result<()>);
    forward!(set_audio_tracks(source:&str,config:&AudioTrackConfig)->obs_bridge::Result<()>);
    forward!(start_recording(config:&RecordingConfig)->obs_bridge::Result<()>);
    forward!(stop_recording()->obs_bridge::Result<()>);
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub target: String,
    pub status: String,
    pub duration_ms: u64,
    pub input: Value,
    pub output: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StudioBootstrap {
    #[serde(flatten)]
    pub live: Value,
    #[serde(flatten)]
    pub runtime: RuntimeStatus,
    pub active_scene: String,
    pub active_scene_index: usize,
    pub scenes: Vec<SceneInfo>,
    pub sources: Vec<SourceInfo>,
    pub audio_tracks: Value,
    pub recording: Option<RecordingStatus>,
    pub handoffs: Value,
    pub studio: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PromptResult {
    pub assistant_reply: String,
    pub tool_calls: Vec<ToolCall>,
    pub state: StudioBootstrap,
}
struct AsyncRunner {
    jobs: Arc<Mutex<Value>>,
    script: Option<PathBuf>,
}
impl LogicCutRunner for AsyncRunner {
    fn run(&mut self, request: DispatchRequest) -> StudioResult<Value> {
        let script=self.script.clone().filter(|p|allowed_logiccut_path(p)&&p.is_file()).ok_or("Set LOGICCUT_SCRIPT to an authorized existing lc.py outside protected production trees")?;
        let id = uuid::Uuid::new_v4().to_string();
        let receipt = json!({"job_id":id,"status":"queued","request":request});
        self.jobs.lock().map_err(|e| e.to_string())?[&id] = receipt.clone();
        let jobs = self.jobs.clone();
        let python = std::env::var_os("LOGICCUT_PYTHON").unwrap_or_else(|| "python".into());
        std::thread::spawn(move || {
            let result = ProcessLogicCutRunner::new(PathBuf::from(python), script).run(request);
            if let Ok(mut j) = jobs.lock() {
                j[&id]["status"] = json!(if result.is_ok() { "complete" } else { "failed" });
                j[&id]["result"] = match result {
                    Ok(v) => v,
                    Err(e) => json!({"error":e}),
                };
            }
        });
        Ok(receipt)
    }
}
struct BoxRunner(Box<dyn LogicCutRunner + Send>);
impl LogicCutRunner for BoxRunner {
    fn run(&mut self, r: DispatchRequest) -> StudioResult<Value> {
        self.0.run(r)
    }
}
pub mod accounts;
pub mod ai_chat;
mod assistant;
mod benchmark;
pub mod control_server;
pub mod logiccut_bridge;
pub mod programs;
pub mod phase6;
pub mod scale;
pub mod way_out;
pub use phase6::{studio_phase6, Phase6};
mod phase4;
pub use benchmark::benchmark_live;
pub use process_job::stop_launching;
mod devices;
mod camera_awake;
mod camera_hold;
mod app_audio;
pub mod soundboard;
mod scene_designer;
mod scene_history;
mod layer_motion;
pub mod channels;
pub mod lighting;
pub mod studio_mcp;
pub mod creative;
pub mod isolation;
pub mod linked_media;
mod take_time;
mod movie;
pub use movie::{studio_movie,claim_write,WriteLease};
mod tool_jobs;
pub use tool_jobs::{studio_tool,Desk as ToolDesk};
pub mod resources;
mod productions;
pub use productions::studio_production;
pub use scene_designer::{studio_graphic_frame,studio_share_frame};
mod preview_server;
mod level_server;
pub use phase4::*;

struct Inner {
    level_server: Option<level_server::LevelServer>,
    made_sound: Option<(level_server::MadeSound, Arc<obs_bridge::SoundLevels>)>,
    camera_wall: Option<devices::CameraWall>,
    design_view: Option<devices::CameraWall>,
    board_view: Option<devices::CameraWall>,
    awake: camera_awake::Awake,
    layer_motion: obs_bridge::layer_motion::Player,
    scene_preview: Option<preview_server::ScenePreview>,
    preview_server: Option<preview_server::ProgramPreview>,
    /// The view that was just replaced. It is closed when its viewers are gone,
    /// after every scene change that came in meanwhile.
    retired: Option<preview_server::Retired>,
    /// The dots the page shows the program and the next scene on.
    monitor_place: Option<[u32; 2]>,
    next_place: Option<[u32; 2]>,
    /// When a collaborator last asked for the program picture.
    guest_asked: Option<Instant>,
    camera_inventory: Value,
    camera_defaults: Value,
    active_camera: Value,
    droidcam_reachable: bool,
    obs64_running: bool,
    droidcam_probe: Option<phase4::DroidcamProbe>,
    shutting_down: bool,
    server: McpServer<Backend, BoxRunner>,
    runtime: RuntimeStatus,
    active: usize,
    jobs: Arc<Mutex<Value>>,
    events: Option<Arc<dyn Fn(ToolCall) + Send + Sync>>,
    /// Hears what is on air and what is next, whoever changed it.
    on_air: Option<Arc<dyn Fn(Value) + Send + Sync>>,
    told: Option<(Option<String>, Option<String>, bool)>,
}
impl Inner {
    /// Only with the stand-in engine: what is in the scenes speaks, and so does a microphone under test.
    fn follow_made_sound(&self) {
        let (Some((made, levels)), Backend::Mock(mock)) =
            (&self.made_sound, self.server.controller.backend())
        else {
            return;
        };
        let mut now: Vec<(String, f32, bool)> = vec![];
        let scenes = self.server.controller.list_scenes();
        for source in scenes.iter().flat_map(|s| &s.items).map(|i| &i.source) {
            if matches!(
                source.kind,
                SourceKind::AudioInput
                    | SourceKind::AudioOutput
                    | SourceKind::ApplicationAudio
                    | SourceKind::Media
            ) && now.iter().all(|(id, ..)| *id != source.id)
            {
                let audio = &source.audio;
                let off = audio.muted || audio.tracks.is_empty();
                now.push((source.id.clone(), audio.linear_volume(), off));
            }
        }
        let test = "phase4_test_microphone:";
        if mock.operations.iter().rev().find(|op| op.starts_with(test))
            .is_some_and(|op| op.contains("device_id"))
        {
            now.push((obs_bridge::MIC_TEST.into(), 1., false));
        }
        made.follow(levels, &now);
    }
    fn snapshot(&self) -> StudioBootstrap {
        let scenes = self.server.controller.list_scenes();
        StudioBootstrap {
            live: self.live_status(),
            runtime: self.runtime.clone(),
            active_scene: scenes
                .get(self.active)
                .map(|s| s.name.clone())
                .unwrap_or_default(),
            active_scene_index: self.active,
            sources: scenes
                .get(self.active)
                .into_iter()
                .flat_map(|s| &s.items)
                .map(|i| i.source.clone())
                .collect(),
            scenes,
            audio_tracks: json!([{"track":1,"name":"Program"},{"track":2,"name":"Apps"},{"track":3,"name":"Microphones"},{"track":4,"name":"Calls"},{"track":5,"name":"Music"},{"track":6,"name":"Spare"}]),
            recording: self.server.controller.recording_status(),
            studio: json!({"status":self.server.controller.feature_status(),"audio_sources":self.server.controller.list_audio_sources(),"transitions":self.server.controller.list_transitions(),"profiles":self.server.controller.list_profiles(),"capabilities":self.server.controller.list_capabilities()}),
            handoffs: self.jobs.lock().map(|v| v.clone()).unwrap_or(json!({})),
        }
    }
    fn scene(&self, name: &str) -> StudioResult<SceneInfo> {
        self.server
            .controller
            .list_scenes()
            .into_iter()
            .find(|s| s.name == name || s.id == name)
            .ok_or_else(|| format!("Scene not found: {name}"))
    }
    fn item(&self, scene: &str, source: &str) -> StudioResult<SceneItem> {
        self.scene(scene)?
            .items
            .into_iter()
            .find(|i| i.source.name == source || i.source.id == source || i.id == source)
            .ok_or_else(|| format!("Source not found: {source}"))
    }
    fn tool(&mut self, name: &str, target: &str, input: Value) -> ToolCall {
        let active=self.preview_server.is_some();
        self.tool_with_preview(name,target,input,active,|owner|{
            if let Backend::Native(b)=owner.server.controller.backend(){
                let ready=preview_server::ProgramPreview::start(b.library(),owner.live_status(),owner.monitor_target())?;
                owner.preview_server=Some(ready);
            }
            Ok(())
        })
    }

    fn tool_with_preview(
        &mut self,
        name:&str,
        target:&str,
        input:Value,
        had_preview:bool,
        reconnect:impl FnOnce(&mut Inner)->StudioResult<()>,
    )->ToolCall {
        let start = Instant::now();
        let id = uuid::Uuid::new_v4().to_string();
        if let Some(sink) = &self.events {
            sink(ToolCall {
                id: id.clone(),
                name: name.into(),
                target: target.into(),
                status: "running".into(),
                duration_ms: 0,
                input: redact(input.clone()),
                output: Value::Null,
            });
        }
        let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":input}});
        if matches!(
            name,
            "obs_manage_filter" | "obs_add_filter" | "obs_update_source_settings"
        ) {
            if let Some(preview) = &self.preview_server {
                preview.hold_frame();
            }
            if let Some(preview) = &self.scene_preview {
                preview.hold_frame();
            }
        }
        // obs_reset_video invalidates video_t. Disconnect/join first and attach
        // a new preview to the new video output after the mutation (or failure).
        let restart_preview = had_preview
            && matches!(
                name,
                "obs_configure_video" | "obs_start_recording" | "obs_import_scene_collection"
            );
        if restart_preview {
            self.camera_wall.take();
            self.design_view.take();
            self.board_view.take();
            self.scene_preview.take();
            self.retired.take();
            self.preview_server.take();
        }
        let response: Value = self
            .server
            .handle_request(&request.to_string())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({"error":{"message":"MCP returned no valid response"}}));
        if restart_preview {
            // Output and project commands already finished. A missing monitor
            // is reported independently by the status poll with Retry preview.
            let _ = reconnect(self);
        }
        let failed = response.get("error").is_some() || response["result"]["isError"] == true;
        let card = ToolCall {
            id,
            name: name.into(),
            target: target.into(),
            status: if failed { "failed" } else { "complete" }.into(),
            duration_ms: start.elapsed().as_millis() as u64,
            input: redact(input),
            output: if response.get("error").is_some() {
                response["error"].clone()
            } else {
                let mut data = response["result"]["structuredContent"]["data"].clone();
                // Someone else's copy keeps what the person set, like a saved project.
                if name == "obs_export_scene_collection" {
                    camera_hold::unhold(&mut data);
                }
                data
            },
        };
        if let Some(sink) = &self.events {
            sink(card.clone());
        }
        card
    }
    fn call(&mut self, name: &str, target: &str, input: Value) -> StudioResult<Value> {
        let c = self.tool(name, target, input);
        if c.status == "failed" {
            Err(c.output.to_string())
        } else {
            Ok(c.output)
        }
    }
    fn select(&mut self, name: &str) -> StudioResult<Value> {
        let scenes = self.server.controller.scenes();
        let index = scenes
            .iter()
            .position(|s| s.name == name || s.id == name)
            .ok_or_else(|| format!("Scene not found: {name}"))?;
        let (id, name) = (scenes[index].id.clone(), scenes[index].name.clone());
        self.call("obs_select_scene", &name, json!({"scene_id":id}))?;
        self.active = index;
        self.follow_program();
        Ok(json!({"active_scene":name,"active_scene_index":index}))
    }
    fn press_key(&mut self, action: &str) {
        let _ = self.call("obs_trigger_hotkey", "Keyboard", json!({"action":action}));
        self.settle_program(false);
    }
    /// The scene on air decides what counts as active, whoever changed it.
    fn settle_program(&mut self, again: bool) {
        let controller = &self.server.controller;
        let Some(index) = controller
            .program_id()
            .and_then(|id| controller.scenes().iter().position(|s| s.id == id))
        else {
            return;
        };
        if again || self.active != index {
            self.active = index;
            self.follow_program();
        }
    }
    /// The monitor shows what is on air. With a cut the engine puts another
    /// scene there, and the monitor has to be told. So does the page when a
    /// connected app or a key made the change.
    fn follow_output(&mut self) {
        if let Some(preview) = &mut self.preview_server {
            let _ = preview.sync_output();
        }
        let Some(sink) = &self.on_air else { return };
        let controller = &self.server.controller;
        let program = controller.program_id();
        let (studio, next) = controller.cue_status();
        if self.told.as_ref().is_some_and(|(p, n, s)| p.as_deref() == program && n.as_deref() == next && *s == studio) {
            return;
        }
        let name = controller.scenes().iter().find(|s| Some(s.id.as_str()) == program).map(|s| &s.name);
        sink(json!({"program":name,"preview":next,"studio_mode":studio}));
        self.told = Some((program.map(str::to_owned), next.map(str::to_owned), studio));
    }
    fn filter(
        &mut self,
        scene: &str,
        source: &str,
        name: &str,
        kind: &str,
        mut settings: Value,
    ) -> StudioResult<Value> {
        let item = self.item(scene, source)?;
        let enabled = settings
            .as_object_mut()
            .and_then(|o| o.remove("_enabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let kind = filter_kind(kind)?;
        if item.source.filters.iter().any(|f| f.name == name) {
            return self.call("obs_update_filter", source, json!({"source_id":item.source.id,"filter":{"name":name,"kind":kind,"settings":settings},"enabled":enabled}));
        }
        if !enabled {
            return Ok(json!(item.source));
        }
        self.call(
            "obs_add_filter",
            source,
            json!({"source_id":item.source.id,"name":name,"kind":kind,"settings":settings}),
        )
    }
    fn recording_config(
        &self,
        output: Option<String>,
        encoder: Option<String>,
        container: Option<String>,
        tracks: Option<Vec<u8>>,
    ) -> StudioResult<RecordingConfig> {
        let (video, defaults) = self.server.controller.recording_defaults();
        let container = container.unwrap_or_else(|| defaults.container.clone());
        let ext = if container == "mkv" {
            "mkv"
        } else if container == "mov" {
            "mov"
        } else {
            "mp4"
        };
        let path = output.map(PathBuf::from).unwrap_or_else(|| {
            let directory = if self.runtime.obs_mode=="native" {
                application_root().ok().map(|root|artifact_dir(&root).join("recordings"))
            } else { None };
            directory.unwrap_or_else(||std::env::temp_dir().join("logiccut-studio-test-recordings"))
                .join(format!("take-{}.{}", uuid::Uuid::new_v4(), ext))
        });
        let config:RecordingConfig=serde_json::from_value(json!({"output_path":path,"encoder":encoder.unwrap_or_else(||match defaults.encoder_id.as_str(){"jim_nvenc"=>"nvenc_h264","amd_amf_h264"=>"amf_h264","amd_amf_hevc"=>"amf_hevc",_=>"x264"}.into()),"container":container,"audio_tracks":tracks.unwrap_or_else(||(1..=6).collect()),"fps":(video.fps_num/video.fps_den).max(1),"resolution":[video.output_width,video.output_height]})).map_err(|e|e.to_string())?;
        config.validate().map_err(|e| e.to_string())?;
        if let Some(parent) = config.output_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        Ok(config)
    }
    fn dispatch_input(&self, command: &str, payload: Value) -> StudioResult<Value> {
        if !payload.is_object() {
            return Err("payload must be an object".into());
        }
        let mut input = payload;
        input["command"] = json!(command);
        let _: DispatchRequest =
            serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
        Ok(input)
    }
    /// Makes the program picture exactly as large as the page shows it, so
    /// that no dot of it is resized twice.
    fn place_monitor(&mut self, place: [u32; 2]) {
        self.monitor_place = Some(place);
        let target = self.monitor_target();
        if self.retired.is_some() || self.preview_server.as_ref().is_none_or(|p| p.fits(target)) {
            return;
        }
        let Backend::Native(backend) = self.server.controller.backend() else {
            return;
        };
        // The old picture stays until the new one is there.
        if let Ok(next) = preview_server::ProgramPreview::start(
            backend.library(),
            self.live_status(),
            target,
        ) {
            self.retired = self.preview_server.replace(next).map(|old| old.retire());
        }
    }
    fn monitor_target(&self) -> Option<[u32; 2]> {
        let guest = self.guest_asked.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(4));
        self.monitor_place.map(|place| if guest { preview_server::for_guest(place) } else { place })
    }
    /// `place` and `next_place` say how many dots of the user's screen the two
    /// pictures cover. Without them the pictures keep their size.
    fn place_pictures(&mut self, args: &Value) {
        if let Some(place) = preview_server::place(&args["place"]) {
            self.place_monitor(place);
        }
        if let Some(place) = preview_server::place(&args["next_place"]) {
            self.next_place = Some(place);
        }
    }
    fn preview(&mut self) -> Value {
        let transitions = self.server.controller.list_transitions();
        let mut scene_preview = Value::Null;
        if transitions["studio_mode"] == true {
            if let (Backend::Native(backend), Some(name)) = (
                self.server.controller.backend(),
                transitions["preview"].as_str(),
            ) {
                let place = self.next_place;
                let busy = self.retired.is_some();
                let result = if let Some(preview) =
                    self.scene_preview.as_mut().filter(|p| busy || p.fits(place))
                {
                    preview.select(name)
                } else {
                    preview_server::ScenePreview::start(backend.library(), name, place)
                        .map(|preview| {
                            if let Some(old) = self.scene_preview.replace(preview) {
                                self.retired = Some(old.retire());
                            }
                        })
                };
                scene_preview = match result {
                    Ok(()) => self.scene_preview.as_ref().unwrap().status(),
                    Err(error) => json!({"error":error}),
                };
            }
        } else {
            self.scene_preview.take();
        }
        let scenes = self.server.controller.scenes();
        let items = scenes
            .get(self.active)
            .map(|s| s.items.as_slice())
            .unwrap_or(&[]);
        let levels = (1..=6).map(|track| {
            let peaks = items.iter()
                .filter(|i|i.source.audio.tracks.contains(&track) && !i.source.audio.muted)
                .filter_map(|i|self.server.controller.backend().source_peak_db(&i.source.id)).collect::<Vec<_>>();
            json!({"track":track,"db":peaks.iter().copied().fold(-96.0f32,f32::max),"available":!peaks.is_empty(),"measurement":"maximum_routed_source_peak_dbfs"})
        }).collect::<Vec<_>>();
        let source_levels = items
            .iter()
            .map(|i| {
                let mut reading = self.server.controller.backend().source_meter(&i.source.id);
                reading["id"] = json!(i.source.id);
                reading["measurement"] = json!("source_peak_dbfs");
                reading["av_sync_offset_ms"] = json!(i.source.audio.sync_offset_ms);
                reading["sync_measurement"] = json!("configured compensation; not measured drift");
                reading
            })
            .collect::<Vec<_>>();
        let mut preview = json!({"timestamp_ms":Utc::now().timestamp_millis(),"scene":scenes.get(self.active).map(|s|s.name.as_str()).unwrap_or(""),"width":1920,"height":1080,"fps":30,"obs_mode":self.runtime.obs_mode,"recording":self.server.controller.recording_status(),
  "studio":{"status":self.server.controller.feature_status(),"transitions":transitions},"audio_levels_db":levels,"source_levels_db":source_levels,"layers":items,"handoffs":self.jobs.lock().map(|v|v.clone()).unwrap_or(json!({})),"telemetry_note":"Live controller layers and individual source peaks; unavailable or stale audio samples are explicitly flagged"});
        if let (Some(out), Some(live)) = (preview.as_object_mut(), self.live_status().as_object()) {
            out.extend(live.clone());
        }
        preview["scene_preview"] = scene_preview;
        preview["levels_url"] = json!(self.level_server.as_ref().map(|s| &s.url));
        preview["preview_unavailable"] = json!(self.runtime.obs_mode == "native" && self.preview_server.is_none());
        let video=&preview["studio"]["status"]["video"];
        let width=video["base_width"].as_u64().unwrap_or(1920);
        let height=video["base_height"].as_u64().unwrap_or(1080);
        // Keep exact integer rates on the original IPC contract. Fractional
        // frame rates stay fractional in both the player and video settings.
        let num=video["fps_num"].as_u64().unwrap_or(30);
        let den=video["fps_den"].as_u64().unwrap_or(1).max(1);
        let fps=if num.is_multiple_of(den){json!(num/den)}else{json!(num as f64/den as f64)};
        preview["width"]=json!(width);preview["height"]=json!(height);preview["fps"]=fps;
        if let Backend::Native(backend) = self.server.controller.backend() {
            preview["mic_test"] = backend.mic_reading();
            preview["isolation"] = backend.isolated_status();
        }
        preview
    }
}
pub fn source_kind(kind: &str) -> StudioResult<SourceKind> {
    Ok(match kind.to_lowercase().as_str() {
        "camera" | "camera_dshow" => SourceKind::CameraDshow,
        "droidcam" | "droid_cam" => SourceKind::DroidCam,
        "display" | "display_capture" => SourceKind::DisplayCapture,
        "window" | "window_capture" => SourceKind::WindowCapture,
        "browser" => SourceKind::Browser,
        "media" => SourceKind::Media,
        "image" => SourceKind::Image,
        "color" => SourceKind::Color,
        "text" => SourceKind::Text,
        "audio" | "audio_input" => SourceKind::AudioInput,
        "audio_output" => SourceKind::AudioOutput,
        _ => return Err(format!("Unsupported source kind: {kind}")),
    })
}
pub fn filter_kind(kind: &str) -> StudioResult<FilterKind> {
    Ok(match kind.to_lowercase().replace([' ', '_'], "").as_str() {
        "chroma" | "chromakey" => FilterKind::ChromaKey,
        "lut" => FilterKind::Lut,
        "colorgrade" | "colorcorrection" => FilterKind::ColorCorrection,
        "noisesuppress" => FilterKind::NoiseSuppress,
        "compressor" => FilterKind::Compressor,
        "croppad" => FilterKind::CropPad,
        _ => return Err(format!("Unsupported filter: {kind}")),
    })
}
fn seed(controller: &mut ObsController<Backend>) -> StudioResult<()> {
    let scenes: Value =
        serde_json::from_str(include_str!("seed.json")).map_err(|e| e.to_string())?;
    for s in scenes.as_array().unwrap() {
        let scene = controller
            .create_scene(s["name"].as_str().unwrap())
            .map_err(|e| e.to_string())?;
        let mut ordered = s["sources"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .collect::<Vec<_>>();
        ordered.sort_by_key(|(_, source)| source["kind"] != "color");
        for (ui_index, source) in ordered {
            let kind = source_kind(source["kind"].as_str().unwrap())?;
            let item=controller.add_source(&scene.id,source["name"].as_str().unwrap(),kind,json!({"studio_ui_id":source["id"],"studio_label":source["label"],"studio_index":ui_index,"studio_box":source["box"],"color":4280032592u32,"width":1920,"height":1080,"text":"LEAKS & LOGIC"})).map_err(|e|e.to_string())?;
            let b = source["box"].as_array().unwrap();
            controller
                .set_transform(
                    &item.id,
                    TransformSpec {
                        pos: [b[0].as_f64().unwrap() as f32, b[1].as_f64().unwrap() as f32],
                        bounds: [b[2].as_f64().unwrap() as f32, b[3].as_f64().unwrap() as f32],
                        bounds_type: BoundsType::ScaleInner,
                        visible: source["visible"].as_bool().unwrap(),
                        order: item.transform.order,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;
            for f in source["filters"].as_array().unwrap() {
                let name = f.as_str().unwrap();
                if name == "RVM" {
                    continue;
                }
                controller
                    .add_filter(
                        &item.source.id,
                        FilterSpec {
                            name: name.into(),
                            kind: filter_kind(name)?,
                            settings: if name == "Chroma Key" {
                                json!({"key_color_type":"green","similarity":400})
                            } else {
                                json!({})
                            },
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
            controller
                .set_audio_tracks(
                    &item.source.id,
                    AudioTrackConfig {
                        tracks: vec![1, 2, 3],
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;
        }
    }
    for (i, name) in [
        "Shure MV7+",
        "Desktop",
        "Full Mix",
        "Spare",
        "Spare",
        "Spare",
    ]
    .iter()
    .enumerate()
    {
        controller
            .set_track_name(i as u8 + 1, name)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
type Job = Box<dyn FnOnce(&mut Inner) + Send>;
/// An urgent job. The queue holds the only strong hand on it, so it ends with
/// the queue and nobody waits for an owner that is gone.
type Urgent = Mutex<Option<Job>>;
type Ahead = Mutex<VecDeque<Weak<Urgent>>>;
fn run_urgent(job: &Urgent, inner: &mut Inner) {
    let job = job.lock().ok().and_then(|mut j| j.take());
    if let Some(job) = job {
        job(inner);
        // Before anything else: the next job may be a long one.
        if !inner.shutting_down {
            inner.follow_output();
        }
    }
}
/// One at a time, so that a scene change pressed meanwhile is next.
fn run_ahead(ahead: &Ahead, inner: &mut Inner) {
    while !inner.shutting_down {
        let next = ahead.lock().ok().and_then(|mut q| q.pop_front());
        let Some(next) = next else { break };
        if let Some(next) = next.upgrade() {
            run_urgent(&next, inner);
        }
    }
}
/// Puts a job in front of everything that waits, behind the urgent ones that
/// came before it.
fn send_first(sender: &Mutex<mpsc::Sender<Job>>, ahead: &Ahead, job: Job) -> StudioResult<()> {
    let job = Arc::new(Mutex::new(Some(job)));
    ahead
        .lock()
        .map_err(|e| e.to_string())?
        .push_back(Arc::downgrade(&job));
    // Also wakes the owner when nothing else waits.
    sender
        .lock()
        .map_err(|e| e.to_string())?
        .send(Box::new(move |i| run_urgent(&job, i)))
        .map_err(|e| e.to_string())
}
/// The tools that change what is on air or what goes there next. They keep
/// their order among each other and pass everything that only reads.
fn switches(tool: &str, args: &Value) -> bool {
    match tool {
        "obs_select_scene"
        | "obs_set_studio_mode"
        | "obs_set_preview_scene"
        | "obs_set_transition"
        | "obs_transition_to_program" => true,
        // A key that a connected app presses.
        "obs_trigger_hotkey" => args["action"].as_str().is_some_and(|a| {
            a.starts_with("scene:") || a == "transition_to_program" || a == "toggle_studio_mode"
        }),
        _ => false,
    }
}
#[derive(Clone)]
pub struct StudioState {
    sender: Arc<Mutex<mpsc::Sender<Job>>>,
    /// Scene changes and silence. They pass everything that still waits.
    first: Arc<Ahead>,
    owner: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}
impl StudioState {
    pub fn raw_tool(&self, name: String, args: Value) -> StudioResult<Value> {
        let first = switches(&name, &args);
        self.execute_in(first, move |i| {
            let result = i.call(&name, "Studio", args)?;
            i.settle_program(name == "obs_import_scene_collection");
            Ok(result)
        })
    }
    pub fn tool_catalog(&self) -> StudioResult<Value> {
        self.execute(|i| {
            let raw = i
                .server
                .handle_request(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
                .ok_or("No tool catalog")?;
            let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            Ok(v["result"]["tools"].clone())
        })
    }
    pub fn native_gateway(&self, op: String, args: Value) -> StudioResult<Value> {
        self.execute(move |i| {
            i.server
                .controller
                .backend_mut()
                .feature(&op, &args)
                .map_err(|e| e.to_string())
        })
    }
    pub fn production() -> StudioResult<Self> {
        Self::launch(false, None)
    }
    pub fn mock() -> StudioResult<Self> {
        Self::with_runner(MockLogicCutRunner::default())
    }
    pub fn with_runner(runner: impl LogicCutRunner + Send + 'static) -> StudioResult<Self> {
        Self::launch(true, Some(Box::new(runner)))
    }
    fn launch(
        headless: bool,
        runner: Option<Box<dyn LogicCutRunner + Send>>,
    ) -> StudioResult<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        let sender = Arc::new(Mutex::new(tx));
        // Weak: a key must not keep the engine thread when the app is gone.
        let knock = Arc::downgrade(&sender);
        let first = Arc::new(Ahead::default());
        let ahead = first.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let owner = std::thread::Builder::new()
            .name("logiccut-obs-owner".into())
            .spawn(move || {
                // Verification of the GPU compositor must never seed a camera,
                // open a microphone or connect to a phone. Test compositions
                // use the same OBS renderer, restricted to offline modules.
                let graphics_only = !headless && std::env::args().any(|a|a=="--verify-ui")
                    && std::env::args().any(|a|a=="--verify-compositor");
                let mut runtime = discover_runtime(headless);
                let backend = if runtime.fallback_reason.is_none() {
                    let load = if graphics_only {LibObsBackend::load_compositor()} else {LibObsBackend::load_default()};
                    match load {
                        Ok(b) => {
                            runtime.obs_mode = "native".into();
                            Backend::Native(Box::new(b))
                        }
                        Err(e) => {
                            let _ = ready_tx
                                .send(Err(format!("Native capture initialization failed: {e}")));
                            return;
                        }
                    }
                } else {
                    Backend::Mock(Box::default())
                };
                let mut controller = ObsController::new(backend);
                if !headless {
                    if let Ok(root)=application_root() {
                        controller.set_recording_directory(artifact_dir(&root).join("recordings"));
                    }
                }
                let defaults = if graphics_only {json!({})} else {phase4::camera_defaults()};
                let setup = if graphics_only {
                    controller.create_scene("Stage").and_then(|s|controller.select_scene(&s.id)).map(|_|()).map_err(|e|e.to_string())
                } else if runtime.obs_mode == "native" {
                    phase4::seed_live(&mut controller)
                } else {
                    seed(&mut controller)
                };
                if let Err(e) = setup {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
                let jobs = Arc::new(Mutex::new(json!({})));
                let runner = runner.unwrap_or_else(|| {
                    Box::new(AsyncRunner {
                        jobs: jobs.clone(),
                        script: runtime.logiccut_path.clone(),
                    })
                });
                // The page is told of every packet of sound. Without this it asks for the level as before.
                // The stand-in engine of the tests has no sound, so some is made for it.
                let levels = match controller.backend() {
                    Backend::Native(backend) => Some(backend.sound_levels()),
                    Backend::Mock(_) => std::env::var("LOGICCUT_MOCK_OBS")
                        .is_ok_and(|v| v == "1")
                        .then(Arc::default),
                };
                let made_sound = levels
                    .clone()
                    .filter(|_| runtime.obs_mode != "native")
                    .and_then(|levels| Some((level_server::MadeSound::start(levels.clone()).ok()?, levels)));
                let level_server =
                    levels.and_then(|levels| level_server::LevelServer::start(levels).ok());
                let mut inner = Inner {
                    level_server,
                    made_sound,
                    preview_server: None,
                    retired: None,
                    monitor_place: None,
                    next_place: None,
                    guest_asked: None,
                    camera_wall: None,
                    design_view: None,
                    board_view: None,
                    awake: Default::default(),
                    layer_motion: Default::default(),
                    scene_preview: None,
                    camera_inventory: json!({}),
                    camera_defaults: defaults,
                    active_camera: json!({}),
                    droidcam_reachable: false,
                    obs64_running: runtime.obs_running,
                    droidcam_probe: None,
                    shutting_down: false,
                    server: McpServer::new(controller, BoxRunner(runner)),
                    runtime,
                    active: 0,
                    jobs,
                    events: None,
                    on_air: None,
                    told: None,
                };
                if inner.runtime.obs_mode == "native" {
                    // A local preview can be reconnected independently of
                    // capture. Expose recovery even on the first frame.
                    let _=inner.start_live_preview();
                }
                // A key stands in one line with the clicks and the connected apps.
                let lane = ahead.clone();
                inner.server.controller.backend_mut().on_hotkey(obs_bridge::Keys::new(move |action| {
                    let Some(sender) = knock.upgrade() else { return };
                    let action = action.to_owned();
                    let _ = send_first(&sender, &lane, Box::new(move |i| i.press_key(&action)));
                }));
                inner.follow_made_sound();
                let _ = ready_tx.send(Ok(()));
                let mut looked: Option<Instant> = None;
                loop {
                    // A scene change never waits for what this thread does on the side.
                    run_ahead(&ahead, &mut inner);
                    if inner.shutting_down {
                        break;
                    }
                    if inner.retired.as_ref().is_some_and(|r| r.ready()) {
                        inner.retired.take();
                        // Coalesce rapid resizes without dropping a viewer that
                        // is still closing, or delaying an intervening cut.
                        if let Some(place) = inner.monitor_place {
                            inner.place_monitor(place);
                        }
                    }
                    inner.follow_output();
                    if inner.design_view.as_ref().is_some_and(|w|w.expired()){inner.design_view.take();}
                    if inner.board_view.as_ref().is_some_and(|w|w.expired()){inner.board_view.take();}
                    if inner.camera_wall.as_ref().is_some_and(|w| w.expired()) {
                        inner.camera_wall.take();
                    }
                    // As often as in a quiet moment, and not once more for every request.
                    if looked.is_none_or(|t| t.elapsed() >= phase4::LOOK) {
                        looked = Some(Instant::now());
                        if let Backend::Native(backend) = inner.server.controller.backend_mut() {
                            backend.expire_mic_test();
                        }
                        inner.poll_droidcam();
                    }
                    inner.tick_awake();
                    let motion_wait = inner.tick_layer_motion();
                    let wait = inner.tick_isolation().map_or(motion_wait, |v| v.min(motion_wait));
                    let job = match rx.recv_timeout(wait) {
                        Ok(job) => job,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    run_ahead(&ahead, &mut inner);
                    job(&mut inner);
                    inner.follow_made_sound();
                    if inner.shutting_down {
                        break;
                    }
                    inner.follow_output();
                }
                inner.let_cameras_go();
            })
            .map_err(|e| e.to_string())?;
        ready_rx.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            sender,
            first,
            owner: Arc::new(Mutex::new(Some(owner))),
        })
    }
    fn execute<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Inner) -> StudioResult<T> + Send + 'static,
    ) -> StudioResult<T> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.sender
            .lock()
            .map_err(|e| e.to_string())?
            .send(Box::new(move |i| {
                let _ = tx.send(f(i));
            }))
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }
    /// Like `execute`, but in front of everything that waits. Only for what
    /// viewers see or hear at once: each of these checks its own expectations.
    fn execute_first<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Inner) -> StudioResult<T> + Send + 'static,
    ) -> StudioResult<T> {
        let (tx, rx) = mpsc::sync_channel(1);
        send_first(
            &self.sender,
            &self.first,
            Box::new(move |i| {
                let _ = tx.send(f(i));
            }),
        )?;
        rx.recv().map_err(|e| e.to_string())?
    }
    fn execute_in<T: Send + 'static>(
        &self,
        first: bool,
        f: impl FnOnce(&mut Inner) -> StudioResult<T> + Send + 'static,
    ) -> StudioResult<T> {
        if first {
            self.execute_first(f)
        } else {
            self.execute(f)
        }
    }
    pub fn set_tool_events(
        &self,
        sink: impl Fn(ToolCall) + Send + Sync + 'static,
    ) -> StudioResult<()> {
        self.execute(move |i| {
            i.events = Some(Arc::new(sink));
            Ok(())
        })
    }
    /// Called with the names of the scenes on air and next, at once and after
    /// every change of them.
    pub fn set_on_air(&self, sink: impl Fn(Value) + Send + Sync + 'static) -> StudioResult<()> {
        self.execute(move |i| {
            i.on_air = Some(Arc::new(sink));
            Ok(())
        })
    }
    pub fn bootstrap(&self) -> StudioResult<StudioBootstrap> {
        self.execute(|i| Ok(i.snapshot()))
    }
    pub fn list_scenes(&self) -> StudioResult<Value> {
        self.execute(|i| {
            let scenes = i.server.controller.scenes();
            let name = scenes.get(i.active).map_or("", |s| s.name.as_str());
            Ok(json!({"scenes":scenes,"active_scene":name,"active_scene_index":i.active}))
        })
    }
    pub fn create_scene(&self, name: String) -> StudioResult<Value> {
        self.execute(move |i| i.call("obs_create_scene", &name, json!({"name":name})))
    }
    pub fn select_scene(&self, name: String) -> StudioResult<Value> {
        self.execute_first(move |i| i.select(&name))
    }
    pub fn add_source(
        &self,
        scene: String,
        name: String,
        kind: String,
        settings: Option<Value>,
    ) -> StudioResult<Value> {
        self.execute(move|i|{let s=i.scene(&scene)?;let kind=source_kind(&kind)?;i.call("obs_add_source",&name,json!({"scene_id":s.id,"name":name,"kind":kind,"settings":settings.unwrap_or(json!({}))}))})
    }
    pub fn set_transform(
        &self,
        scene: String,
        source: String,
        transform: Value,
    ) -> StudioResult<Value> {
        self.execute(move |i| {
            let item = i.item(&scene, &source)?;
            if !transform.is_object() {
                return Err("transform must be an object".into());
            }
            let mut merged = json!(item.transform);
            for (k, v) in transform.as_object().unwrap() {
                merged[k] = v.clone()
            }
            i.call(
                "obs_set_transform",
                &source,
                json!({"item_id":item.id,"transform":merged}),
            )
        })
    }
    pub fn add_filter(
        &self,
        scene: String,
        source: String,
        name: String,
        kind: String,
        settings: Option<Value>,
    ) -> StudioResult<Value> {
        self.execute(move |i| {
            i.filter(&scene, &source, &name, &kind, settings.unwrap_or(json!({})))
        })
    }
    pub fn set_audio_tracks(
        &self,
        source: String,
        tracks: Vec<u8>,
        volume_db: Option<f32>,
        muted: Option<bool>,
    ) -> StudioResult<Value> {
        self.execute(move |i| {
            let s = i
                .server
                .controller
                .list_scenes()
                .into_iter()
                .flat_map(|s| s.items)
                .find(|s| s.source.id == source || s.source.name == source)
                .ok_or("Audio source not found")?
                .source;
            let mut config = s.audio;
            config.tracks = tracks;
            if let Some(v) = volume_db {
                config.volume_db = v
            }
            if let Some(v) = muted {
                config.muted = v
            }
            i.call(
                "obs_set_audio_tracks",
                &source,
                json!({"source_id":s.id,"config":config}),
            )
        })
    }
    pub fn feature(&self, name: String, args: Value) -> StudioResult<Value> {
        let first = switches(&name, &args);
        self.execute_in(first, move |i| {
            let result = i.call(&name, "Studio", args)?;
            if i.server.controller.program_id().is_none() {
                i.active = 0;
            }
            i.settle_program(false);
            Ok(result)
        })
    }
    pub fn export_scene_collection(&self) -> StudioResult<Value> {
        self.execute(|i| i.call("obs_export_scene_collection", "Studio", json!({})))
    }
    pub fn start_recording(
        &self,
        output_path: Option<String>,
        encoder: Option<String>,
        container: Option<String>,
        tracks: Option<Vec<u8>>,
    ) -> StudioResult<Value> {
        self.execute(move |i| {
            let config = i.recording_config(output_path, encoder, container, tracks)?;
            i.call("obs_start_recording", "Take", json!({"config":config}))
        })
    }
    pub fn stop_recording(&self, auto_handoff: Option<bool>) -> StudioResult<Value> {
        self.execute(move|i|{let status=i.call("obs_stop_recording","Take + studio manifest",json!({}))?;if auto_handoff.unwrap_or(false){let handoff=i.tool("logiccut_dispatch","LogicCut",json!({"command":"intake","recording":status["config"]["output_path"],"manifest":status["manifest_path"]}));return Ok(json!({"recording":status,"handoff":handoff}))}Ok(status)})
    }
    pub fn handoff_to_logiccut(&self, command: String, payload: Value) -> StudioResult<Value> {
        self.execute(move |i| {
            let input = i.dispatch_input(&command, payload)?;
            i.call("logiccut_dispatch", "LogicCut", input)
        })
    }
    pub fn live_preview_frame(&self) -> StudioResult<Value> {
        self.execute(|i| {
            i.refresh_reachability(false);
            Ok(i.preview())
        })
    }
    pub fn run_ai_prompt(&self, prompt: String) -> StudioResult<PromptResult> {
        self.execute(move |i| i.prompt(prompt))
    }
}
mod feature_prompts;
mod prompts;

mod headless;
pub use headless::*;

/// All persistent user content goes into a library outside the install tree.
pub fn artifact_dir(root: &std::path::Path) -> std::path::PathBuf {
    library::directory(root)
}

pub fn application_root() -> StudioResult<std::path::PathBuf> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(directory) = executable.parent() {
        if directory.join("obs-runtime/bin/64bit/obs.dll").is_file() {
            return Ok(directory.to_path_buf());
        }
    }
    if let Some(source) = library::source_folder().filter(|p| p.join("studio-ui").is_dir()) {
        return source.canonicalize().map_err(|e| e.to_string());
    }
    std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| "Application directory unavailable".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_restart_is_independent_from_an_accepted_recording(){
        let media=tempfile::tempdir().unwrap();
        let path=media.path().join("one.mkv");
        let s=StudioState::mock().unwrap();
        let (start,duplicate,stop,n)=s.execute(move|i|{
           let request=json!({"config":i.recording_config(Some(path.to_string_lossy().into_owned()),Some("x264".into()),Some("mkv".into()),None)?});
           let mut calls=0;
           let start=i.tool_with_preview("obs_start_recording","Take",request.clone(),true,|owner|{
              calls+=1;
              assert!(owner.server.controller.recording_status().is_some_and(|r|r.active));
              Err("simulated preview reconnect failure".into())
           });
           let duplicate=i.tool_with_preview("obs_start_recording","Take",request,true,|_|{
              calls+=1;
              Err("simulated reconnect failure on duplicate".into())
           });
           let stop=i.tool("obs_stop_recording","Take",json!({}));
           Ok((start,duplicate,stop,calls))
        }).unwrap();
        assert_eq!(n,2);
        assert_eq!(start.status,"complete");
        assert_eq!(start.output["active"],true);
        assert_eq!(duplicate.status,"failed");
        assert_eq!(stop.status,"complete");
        assert_eq!(stop.output["active"],false);
    }
    #[test]
    fn production_runner_is_nonblocking_and_records_completion_and_exact_argv() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("lc.py");
        std::fs::write(
            &script,
            "import sys,json,time\ntime.sleep(0.3)\nprint(json.dumps(sys.argv))\n",
        )
        .unwrap();
        let jobs = Arc::new(Mutex::new(json!({})));
        let mut runner = AsyncRunner {
            jobs: jobs.clone(),
            script: Some(script.clone()),
        };
        let start = Instant::now();
        let request:DispatchRequest=serde_json::from_value(json!({"command":"editing_craft","recording":"C:\\Temp\\take.mkv","manifest":"C:\\Temp\\take.studio.json","args":["--preset","studio ; literal"]})).unwrap();
        let receipt = runner.run(request).unwrap();
        assert!(
            start.elapsed().as_millis() < 250,
            "Dispatch waited for the process"
        );
        assert_eq!(receipt["status"], "queued");
        let id = receipt["job_id"].as_str().unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let state = jobs.lock().unwrap()[id].clone();
            if state["status"] != "queued" {
                assert_eq!(state["status"], "complete", "{state}");
                let argv: Value =
                    serde_json::from_str(state["result"]["stdout"].as_str().unwrap().trim())
                        .unwrap();
                assert_eq!(
                    argv,
                    json!([
                        script,
                        "editing_craft",
                        "C:\\Temp\\take.mkv",
                        "--studio-manifest",
                        "C:\\Temp\\take.studio.json",
                        "--preset",
                        "studio ; literal"
                    ])
                );
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    #[test]
    fn unavailable_production_runner_is_an_explicit_error() {
        let mut runner = AsyncRunner {
            jobs: Arc::new(Mutex::new(json!({}))),
            script: None,
        };
        let r = serde_json::from_value(json!({"command":"intake"})).unwrap();
        assert!(runner.run(r).is_err());
    }
}

#[cfg(test)]
#[path = "../feature_snapshot.rs"]
mod feature_snapshot;
