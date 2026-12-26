//! Validated studio operations, deterministic mock execution, and an opt-in real OBS adapter.
pub mod layer_motion;
mod backend;
mod delay;
mod feature_controller;
mod features;
pub use features::*;
mod models;
mod native;
pub mod places;
mod recording;
mod scene_history;
mod sound_levels;
pub use sound_levels::*;
mod recording_handoff;
pub use recording_handoff::RecordingGate;
pub use recording::RecordingInterruption;
pub use backend::*;
use chrono::Utc;
pub use models::*;
pub use native::*;
use serde_json::{json, Value};
use std::{collections::BTreeMap, time::Instant};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid parameters: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("studio state: {0}")]
    State(String),
    #[error("Capture runtime: {0}")]
    Native(String),
    #[error("{message}")]
    RecordingPending { message: String, active: bool },
    /// A plain sentence for the person opening a recorded take.
    #[error("{0}")]
    Take(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Load(#[from] libobs_sys::LoadError),
}
pub type Result<T> = std::result::Result<T, Error>;
pub fn validate_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err(Error::Invalid(
            "name must be 1..=256 bytes without control characters".into(),
        ));
    }
    Ok(())
}
pub fn validate_settings(settings: &Value) -> Result<()> {
    if !settings.is_object() {
        return Err(Error::Invalid("settings must be a JSON object".into()));
    }
    Ok(())
}

pub struct ObsController<B: StudioBackend> {
    backend: B,
    scenes: Vec<SceneInfo>,
    next_id: u64,
    recording: Option<RecordingStatus>,
    recording_directory: Option<std::path::PathBuf>,
    clock: Option<Instant>,
    markers: Vec<RecordingMarker>,
    pending_manifest: Option<recording::PendingTake>,
    recording_parent: Option<std::path::PathBuf>,
    partial_saved: bool,
    sidecar_failed: bool,
    track_names: BTreeMap<u8, String>,
    active_scene: Option<String>,
    scene_history: scene_history::SceneHistory,
    features: FeatureState,
    /// The plugin folders as they were last read from the disk.
    plugins: std::cell::RefCell<Option<Value>>,
}
impl<B: StudioBackend> ObsController<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            scenes: vec![],
            next_id: 1,
            recording: None,
            recording_directory: None,
            clock: None,
            markers: vec![],
            pending_manifest: None,
            recording_parent: None,
            partial_saved: false,
            sidecar_failed: false,
            track_names: (1..=6).map(|i| (i, format!("Track {i}"))).collect(),
            active_scene: None,
            scene_history: Default::default(),
            features: FeatureState::default(),
            plugins: Default::default(),
        }
    }
    fn id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id += 1;
        id
    }
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }
    pub fn backend(&self) -> &B {
        &self.backend
    }
    pub fn scenes(&self)->&[SceneInfo]{&self.scenes}
    pub fn program_id(&self)->Option<&str>{self.active_scene.as_deref()}
    pub fn list_scenes(&self) -> Vec<SceneInfo> {
        self.scenes.clone()
    }
    pub fn create_scene(&mut self, name: &str) -> Result<SceneInfo> {
        validate_name(name)?;
        if self
            .scenes
            .iter()
            .any(|s| s.name == name || items_ref(&s.items).any(|i| i.source.name == name))
        {
            return Err(Error::Invalid("duplicate scene/source name".into()));
        }
        let scene = SceneInfo {
            id: self.id("scene"),
            name: name.into(),
            items: vec![],
        };
        self.backend.create_scene(&scene)?;
        if self.active_scene.is_none() {
            self.active_scene = Some(scene.id.clone());
        }
        self.scenes.push(scene.clone());
        self.sync_new_scene(&scene);
        Ok(scene)
    }
    pub fn add_source(
        &mut self,
        scene_id: &str,
        name: &str,
        kind: SourceKind,
        settings: Value,
    ) -> Result<SceneItem> {
        if kind.obs_id() == "scene" {
            return self.add_nested_scene(scene_id, settings["scene"].as_str().unwrap_or(name));
        }
        validate_name(name)?;
        validate_name(kind.obs_id())?;
        validate_settings(&settings)?;
        // A newly attached application is private. Neither the audience nor
        // the recording should receive samples until the operator opts in.
        let audio=if kind.obs_id()=="wasapi_process_output_capture" {
            AudioTrackConfig{tracks:vec![4],muted:true,..Default::default()}
        } else { AudioTrackConfig::default() };
        if !self.scenes.iter().any(|s| s.id == scene_id) {
            return Err(Error::NotFound(scene_id.into()));
        }
        if self
            .scenes
            .iter()
            .any(|s| s.name == name || items_ref(&s.items).any(|i| i.source.name == name))
        {
            return Err(Error::Invalid("duplicate scene/source name".into()));
        }
        let order = self
            .scenes
            .iter()
            .find(|s| s.id == scene_id)
            .unwrap()
            .items
            .len() as i32;
        let item = SceneItem {
            children: vec![],
            id: self.id("item"),
            source: SourceInfo {
                id: self.id("source"),
                name: name.into(),
                kind,
                settings,
                filters: vec![],
                audio,
            },
            transform: TransformSpec {
                order,
                ..Default::default()
            },
        };
        self.backend.add_source(scene_id, &item)?;
        self.scenes
            .iter_mut()
            .find(|s| s.id == scene_id)
            .unwrap()
            .items
            .push(item.clone());
        self.sync_new_source(scene_id, &item);
        Ok(item)
    }
    fn item_mut(&mut self, item_id: &str) -> Result<&mut SceneItem> {
        self.scenes
            .iter_mut()
            .find_map(|s| find_item_mut(&mut s.items, item_id))
            .ok_or_else(|| Error::NotFound(item_id.into()))
    }
    pub fn select_scene(&mut self, scene_id: &str) -> Result<()> {
        if !self.scenes.iter().any(|s| s.id == scene_id) {
            return Err(Error::NotFound(scene_id.into()));
        }
        self.backend.select_scene(scene_id)?;
        self.active_scene = Some(scene_id.into());
        self.sync_program(scene_id);
        Ok(())
    }
    pub fn update_filter(
        &mut self,
        source_id: &str,
        filter: FilterSpec,
        enabled: bool,
    ) -> Result<SourceInfo> {
        validate_settings(&filter.settings)?;
        if !self
            .source_mut(source_id)?
            .filters
            .iter()
            .any(|f| f.name == filter.name)
        {
            return Err(Error::NotFound(filter.name));
        }
        self.backend.update_filter(source_id, &filter, enabled)?;
        let source = self.source_mut(source_id)?;
        source.filters.retain(|f| f.name != filter.name);
        if enabled {
            source.filters.push(filter);
        }
        let result = source.clone();
        self.sync_filters(source_id)?;
        Ok(result)
    }
    fn source_mut(&mut self, source_id: &str) -> Result<&mut SourceInfo> {
        self.scenes
            .iter_mut()
            .find_map(|s| find_item_mut(&mut s.items, source_id))
            .map(|i| &mut i.source)
            .or_else(|| self.features.detached_sources.get_mut(source_id))
            .ok_or_else(|| Error::NotFound(source_id.into()))
    }
    pub fn set_transform(&mut self, item_id: &str, transform: TransformSpec) -> Result<SceneItem> {
        transform.validate()?;
        self.item_mut(item_id)?;
        self.backend.set_transform(item_id, &transform)?;
        let scene = self
            .scenes
            .iter_mut()
            .find(|s| items_ref(&s.items).any(|i| i.id == item_id))
            .unwrap();
        apply_transform(&mut scene.items, item_id, transform)?;
        self.sync_item_transform(item_id)?;
        Ok(self.item_mut(item_id)?.clone())
    }
    pub fn add_filter(&mut self, source_id: &str, filter: FilterSpec) -> Result<SourceInfo> {
        validate_name(&filter.name)?;
        validate_name(filter.kind.obs_id())?;
        validate_settings(&filter.settings)?;
        if self
            .source_mut(source_id)?
            .filters
            .iter()
            .any(|f| f.name == filter.name)
        {
            return Err(Error::Invalid("duplicate filter name".into()));
        }
        self.backend.add_filter(source_id, &filter)?;
        self.source_mut(source_id)?.filters.push(filter);
        self.sync_filters(source_id)?;
        Ok(self.source_mut(source_id)?.clone())
    }
    pub fn set_audio_tracks(
        &mut self,
        source_id: &str,
        config: AudioTrackConfig,
    ) -> Result<SourceInfo> {
        config.validate()?;
        self.source_mut(source_id)?;
        self.backend.set_audio_tracks(source_id, &config)?;
        for source in self
            .scenes
            .iter_mut()
            .flat_map(|s| sources_mut(&mut s.items))
            .filter(|s| s.id == source_id)
        {
            source.audio = config.clone();
        }
        if let Some(source) = self.features.detached_sources.get_mut(source_id) {
            source.audio = config;
        }
        self.sync_audio(source_id)?;
        Ok(self.source_mut(source_id)?.clone())
    }
    pub fn set_track_name(&mut self, track: u8, name: &str) -> Result<()> {
        tracks_to_mask(&[track])?;
        validate_name(name)?;
        self.track_names.insert(track, name.into());
        Ok(())
    }
    pub fn start_recording(&mut self, config: RecordingConfig) -> Result<RecordingStatus> {
        self.sync_interruption();
        if self.recording_busy() {
            return Err(Error::State(
                "A recording is active or still needs to finish. Retry Stop first.".into(),
            ));
        }
        let mut config = config;
        if self.features.encoder_configured {
            config.encoder = match self.features.encoder.encoder_id.as_str() {
                "jim_nvenc" => VideoEncoder::NvencH264,
                "amd_amf_h264" => VideoEncoder::AmfH264,
                "amd_amf_hevc" => VideoEncoder::AmfHevc,
                _ => VideoEncoder::X264,
            };
            config.container = match self.features.encoder.container.as_str() {
                "mp4" => RecordingContainer::Mp4,
                "hybrid_mp4" => RecordingContainer::HybridMp4,
                "mov" => RecordingContainer::Mov,
                _ => RecordingContainer::Mkv,
            };
        }
        if self.features.video_configured {
            config.resolution = [
                self.features.video.output_width,
                self.features.video.output_height,
            ];
            config.fps = (self.features.video.fps_num / self.features.video.fps_den).max(1);
        }
        config.validate()?;
        if self.scenes.is_empty() {
            return Err(Error::State("create a scene before recording".into()));
        }
        let parent = recording::authorized_parent(&config.output_path)?;
        self.backend.start_recording(&config)?;
        if let Some(size) = self.backend.recorded_size() {
            config.resolution = size;
        }
        self.recording_parent = Some(parent);
        let status = RecordingStatus {
            active: true,
            config,
            started_utc: Utc::now(),
            stopped_utc: None,
            duration_ms: 0,
            manifest_path: None,
            error: None,
            finalize_pending: false,
        };
        self.recording = Some(status.clone());
        self.clock = Some(Instant::now());
        self.markers.clear();
        self.partial_saved = false;
        self.sidecar_failed = false;
        Ok(status)
    }
    pub fn add_marker(&mut self, label: &str) -> Result<RecordingMarker> {
        validate_name(label)?;
        if !self.recording_active() || self.clock.is_none() {
            return Err(Error::State("no active recording".into()));
        }
        let marker = RecordingMarker {
            label: label.into(),
            offset_ms: self.clock.unwrap().elapsed().as_millis() as u64,
            utc: Utc::now(),
        };
        self.markers.push(marker.clone());
        self.save_marks();
        Ok(marker)
    }

    fn generated_scene_collection(&self) -> Value {
        let mut sources: Vec<Value> = self.scenes.iter().flat_map(|s| s.items.iter().filter(|i|i.source.kind.obs_id()!="scene").map(|i| json!({
            "name":i.source.name,"uuid":export_uuid(&i.source.id),"id":i.source.kind.obs_id(),"versioned_id":i.source.kind.obs_id(),
            "settings":i.source.settings,"mixers":tracks_to_mask(&i.source.audio.tracks).unwrap(),"volume":i.source.audio.linear_volume(),
            "muted":i.source.audio.muted,"sync":i.source.audio.sync_offset_ms * 1_000_000,
            "filters":i.source.filters.iter().map(|f| json!({"name":f.name,"id":f.kind.obs_id(),"versioned_id":f.kind.obs_id(),"settings":f.settings,"enabled":true})).collect::<Vec<_>>()
        }))).collect();
        let mut names = std::collections::BTreeSet::new();
        sources.retain(|s| names.insert(s["name"].as_str().unwrap_or("").to_owned()));
        for scene in &self.scenes {
            let mut items = scene.items.iter().collect::<Vec<_>>();
            items.sort_by_key(|i| i.transform.order);
            sources.push(json!({"name":scene.name,"uuid":export_uuid(&scene.id),"id":"scene","versioned_id":"scene","settings":{"id_counter":scene.items.len(),"items":items.iter().enumerate().map(|(n,i)| {
                let t = &i.transform;
                json!({"id":n+1,"name":i.source.name,"source_uuid":export_uuid(&i.source.id),"visible":t.visible,
                    "pos":{"x":t.pos[0],"y":t.pos[1]},"scale":{"x":t.scale[0],"y":t.scale[1]},"rot":t.rot,"align":self.features.item_state.get(&i.id).and_then(|state|state.alignment).unwrap_or(5),
                    "bounds":{"x":t.bounds[0],"y":t.bounds[1]},"bounds_type":t.bounds_type.obs_value(),"bounds_align":0,
                    "crop_left":t.crop.left,"crop_top":t.crop.top,"crop_right":t.crop.right,"crop_bottom":t.crop.bottom})
            }).collect::<Vec<_>>()}}));
        }
        let active = self
            .scenes
            .iter()
            .find(|s| Some(&s.id) == self.active_scene.as_ref())
            .map(|s| &s.name);
        json!({"name":"LogicCut Studio","current_scene":active,"current_program_scene":active,
            "scene_order":self.scenes.iter().map(|s| json!({"name":s.name})).collect::<Vec<_>>(),"sources":sources,"groups":[],"transitions":[],"quick_transitions":[]})
    }
}
fn apply_transform(
    items: &mut Vec<SceneItem>,
    item_id: &str,
    mut transform: TransformSpec,
) -> Result<()> {
    let index = if let Some(index) = items.iter().position(|i| i.id == item_id) {
        index
    } else {
        for item in items.iter_mut() {
            if items_ref(&item.children).any(|i| i.id == item_id) {
                return apply_transform(&mut item.children, item_id, transform);
            }
        }
        return Err(Error::NotFound(item_id.into()));
    };
    let target = (transform.order as usize).min(items.len() - 1);
    transform.order = target as i32;
    let mut item = items.remove(index);
    item.transform = transform;
    items.insert(target, item);
    for (index, item) in items.iter_mut().enumerate() {
        item.transform.order = index as i32;
    }
    Ok(())
}
fn export_uuid(id: &str) -> String {
    if let Ok(id) = uuid::Uuid::parse_str(id) {
        return id.to_string();
    }
    // Stable per controller ID, valid OBS UUID syntax; source/scene IDs have distinct prefixes.
    let n = id
        .rsplit('-')
        .next()
        .and_then(|s| s.parse::<u128>().ok())
        .unwrap_or(0);
    uuid::Uuid::from_u128(n).to_string()
}

fn items_ref(items: &[SceneItem]) -> Box<dyn Iterator<Item = &SceneItem> + '_> {
    Box::new(
        items
            .iter()
            .flat_map(|i| std::iter::once(i).chain(items_ref(&i.children))),
    )
}
fn find_item_mut<'a>(items: &'a mut [SceneItem], id: &str) -> Option<&'a mut SceneItem> {
    for item in items {
        if item.id == id || item.source.id == id {
            return Some(item);
        }
        if let Some(found) = find_item_mut(&mut item.children, id) {
            return Some(found);
        }
    }
    None
}

fn sources_mut(items: &mut [SceneItem]) -> Box<dyn Iterator<Item = &mut SourceInfo> + '_> {
    Box::new(
        items
            .iter_mut()
            .flat_map(|i| std::iter::once(&mut i.source).chain(sources_mut(&mut i.children))),
    )
}
