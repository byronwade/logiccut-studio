use crate::*;
use std::collections::BTreeMap;

/// One camera of the project: the Studio source and the device behind it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AwakeCamera {
    pub source: String,
    pub device: String,
}

type KeyHandler = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// Hears of every pressed key, with the action it stands for. A key can be
/// pressed on any thread.
#[derive(Clone, Default)]
pub struct Keys(Option<KeyHandler>);
impl Keys {
    pub fn new(pressed: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self(Some(std::sync::Arc::new(pressed)))
    }
    pub fn press(&self, action: &str) {
        if let Some(pressed) = &self.0 {
            pressed(action);
        }
    }
}
impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys")
    }
}

pub trait StudioBackend {
    /// Keep exactly these cameras open while no scene shows them. All of them
    /// are let go before the program shows one of the `make_way` scenes.
    fn keep_awake(&mut self, _cameras: &[AwakeCamera], _make_way: &[String]) {}
    /// The sources that are held now. Removing a source or opening another
    /// project ends a hold without being asked.
    fn awake(&self) -> Vec<String> {
        vec![]
    }
    /// One more try to open a camera, with the settings it has.
    fn wake_again(&mut self, _source_id: &str) {}
    fn has_picture(&self, _source_id: &str) -> bool {
        false
    }
    /// A recording, a stream, a destination or the replay buffer runs.
    fn output_running(&self) -> bool {
        false
    }
    /// Phase 3 native dispatch. Implementors must not acknowledge an unexecuted operation.
    fn feature(&mut self, op: &str, _args: &serde_json::Value) -> Result<serde_json::Value> {
        Err(Error::Native(format!(
            "{op} is unavailable on this backend"
        )))
    }
    fn capabilities(&self) -> serde_json::Value {
        serde_json::json!({"source_types":[],"filter_types":[],"transition_types":[],"encoder_types":[],"output_types":[],"service_types":[],"available":false})
    }

    /// Only the transitions of `capabilities`. Asked for with every status.
    fn transition_types(&self) -> serde_json::Value {
        self.capabilities()["transition_types"].take()
    }
    /// A place that is streamed to uses the picture and its encoders, also while it ends.
    fn places_busy(&self) -> bool {
        false
    }
    /// Set once, before the first key is bound.
    fn on_hotkey(&mut self, _keys: Keys) {}

    /// Most recent measured source peak in dBFS, None when unavailable/stale.
    fn source_peak_db(&self, _source_id: &str) -> Option<f32> {
        None
    }
    fn source_meter(&self, source_id: &str) -> serde_json::Value {
        let peak = self.source_peak_db(source_id);
        serde_json::json!({"db":peak,"available":peak.is_some(),"smooth_db":peak,"peak_hold_db":peak,"clipping":false,"device_state":"unavailable"})
    }
    fn name(&self) -> &str;
    fn obs_version(&self) -> String;
    fn create_scene(&mut self, scene: &SceneInfo) -> Result<()>;
    fn select_scene(&mut self, _scene_id: &str) -> Result<()> {
        Ok(())
    }
    fn update_filter(
        &mut self,
        _source_id: &str,
        _filter: &FilterSpec,
        _enabled: bool,
    ) -> Result<()> {
        Ok(())
    }
    fn add_source(&mut self, scene_id: &str, item: &SceneItem) -> Result<()>;
    fn set_transform(&mut self, item_id: &str, transform: &TransformSpec) -> Result<()>;
    fn add_filter(&mut self, source_id: &str, filter: &FilterSpec) -> Result<()>;
    fn set_audio_tracks(&mut self, source_id: &str, config: &AudioTrackConfig) -> Result<()>;
    fn start_recording(&mut self, config: &RecordingConfig) -> Result<()>;
    /// Observe asynchronous capture failures without waiting for an operator action.
    fn recording_interruption(&self) -> Option<RecordingInterruption> {
        None
    }
    /// The size of the running recording when it is not the chosen one.
    fn recorded_size(&self) -> Option<[u32; 2]> {
        None
    }
    fn stop_recording(&mut self) -> Result<()>;
}
/// Complete in-memory execution. Does not fabricate a media recording on disk.
#[derive(Default, Debug)]
pub struct MockBackend {
    pub scenes: BTreeMap<String, SceneInfo>,
    pub recording: Option<RecordingConfig>,
    pub operations: Vec<String>,
    pub keys: Keys,
    pub awake: Vec<AwakeCamera>,
    pub make_way: Vec<String>,
    /// Every request to keep cameras open. Outlives the backend, for tests.
    pub kept: std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    /// Sources that have a picture, for tests.
    pub pictures: std::collections::BTreeSet<String>,
    outputs: std::collections::BTreeSet<String>,
    /// The places it streams to, each with a part to play.
    pub places: places::StandInPlaces,
}
impl MockBackend {
    fn item_mut(&mut self, id: &str) -> Result<&mut SceneItem> {
        self.scenes
            .values_mut()
            .flat_map(|s| s.items.iter_mut())
            .find(|i| i.id == id || i.source.id == id)
            .ok_or_else(|| Error::NotFound(id.into()))
    }
}
impl StudioBackend for MockBackend {
    fn keep_awake(&mut self, cameras: &[AwakeCamera], make_way: &[String]) {
        self.awake = cameras.to_vec();
        self.kept.lock().unwrap().push(self.awake());
        self.make_way = make_way.to_vec();
    }
    fn awake(&self) -> Vec<String> {
        self.awake.iter().map(|c| c.source.clone()).collect()
    }
    fn wake_again(&mut self, source_id: &str) {
        self.operations.push(format!("wake_again:{source_id}"));
    }
    fn has_picture(&self, source_id: &str) -> bool {
        self.pictures.contains(source_id)
    }
    fn output_running(&self) -> bool {
        self.recording.is_some() || !self.outputs.is_empty() || self.places.busy()
    }
    fn places_busy(&self) -> bool {
        self.places.busy()
    }
    fn on_hotkey(&mut self, keys: Keys) {
        self.keys = keys;
    }
    fn capabilities(&self) -> serde_json::Value {
        serde_json::json!({"source_types":SOURCES,"filter_types":FILTERS,"transition_types":TRANSITIONS,"encoder_types":ENCODERS,"output_types":["rtmp_output","whip_output","ffmpeg_mpegts_muxer","virtualcam_output","replay_buffer"],"service_types":["rtmp_custom","whip_custom"],"available":false,"simulated":true})
    }
    fn feature(&mut self, op: &str, args: &serde_json::Value) -> Result<serde_json::Value> {
        if op == "import_scene_collection" {
            let scenes: Vec<SceneInfo> = serde_json::from_value(args["scenes"].clone())?;
            let mut next = BTreeMap::new();
            for scene in scenes {
                if scene.id.is_empty() || next.insert(scene.id.clone(), scene).is_some() {
                    return Err(Error::Invalid("A scene needs a unique identifier.".into()));
                }
            }
            if next.is_empty() {
                return Err(Error::Invalid("A project needs at least one scene.".into()));
            }
            self.scenes = next;
            self.awake.clear();
            self.operations.push(op.to_string());
            return Ok(serde_json::Value::Null);
        }
        if op == "release_scene" {
            let id=args["id"].as_str().ok_or_else(|| Error::Invalid("Missing scene".into()))?;
            self.scenes.remove(id).ok_or_else(||Error::NotFound("Scene".into()))?;
            self.operations.push(op.to_string());
            return Ok(serde_json::json!(true));
        }
        match op {
            "start_stream" | "start_replay_buffer" => {
                self.outputs.insert(op.replacen("start", "stop", 1));
            }
            _ => {
                self.outputs.remove(op);
            }
        }
        if op == "remove_layer" {
            if args["shared"] == false {
                self.awake.retain(|c| args["source_id"] != c.source);
            }
            for scene in self.scenes.values_mut() {
                scene.items.retain(|i| args["item_id"] != i.id);
            }
        }
        // Asked for all the time, so it is no operation worth a line.
        if op == "line_state" {
            return Ok(self.places.line_state());
        }
        if op == "phase6_destination_states" {
            return Ok(self.places.states());
        }
        self.operations
            .push(format!("{op}:{}", redact(args.clone())));
        match op {
            "line_connect" => {
                self.places.line_end(args["id"].as_str().unwrap_or_default());
                self.places.start(args)
            }
            "line_end" => Ok(self.places.line_end(args["id"].as_str().unwrap_or_default())),
            "phase6_start_destination" => self.places.start(args),
            "phase6_stop_destination" => {
                self.places.stop(args["id"].as_str().unwrap_or_default())
            }
            _ => Ok(serde_json::Value::Null),
        }
    }

    fn select_scene(&mut self, scene_id: &str) -> Result<()> {
        if !self.scenes.contains_key(scene_id) {
            return Err(Error::NotFound(scene_id.into()));
        }
        if self.make_way.iter().any(|s| s == scene_id) {
            self.awake.clear();
        }
        self.operations.push(format!("select_scene:{scene_id}"));
        Ok(())
    }
    fn update_filter(&mut self, source_id: &str, filter: &FilterSpec, enabled: bool) -> Result<()> {
        let source = &mut self.item_mut(source_id)?.source;
        source.filters.retain(|f| f.name != filter.name);
        if enabled {
            source.filters.push(filter.clone());
        }
        self.operations.push("update_filter".into());
        Ok(())
    }
    fn name(&self) -> &str {
        "mock"
    }
    fn obs_version(&self) -> String {
        "33.0.3 (mock)".into()
    }
    fn create_scene(&mut self, scene: &SceneInfo) -> Result<()> {
        self.scenes.insert(scene.id.clone(), scene.clone());
        self.operations.push("create_scene".into());
        Ok(())
    }
    fn add_source(&mut self, scene_id: &str, item: &SceneItem) -> Result<()> {
        self.scenes
            .get_mut(scene_id)
            .ok_or_else(|| Error::NotFound(scene_id.into()))?
            .items
            .push(item.clone());
        self.operations.push("add_source".into());
        Ok(())
    }
    fn set_transform(&mut self, id: &str, t: &TransformSpec) -> Result<()> {
        t.validate()?;
        let scene = self
            .scenes
            .values_mut()
            .find(|s| s.items.iter().any(|i| i.id == id))
            .ok_or_else(|| Error::NotFound(id.into()))?;
        apply_transform(&mut scene.items, id, t.clone())?;
        self.operations.push("set_transform".into());
        Ok(())
    }
    fn add_filter(&mut self, id: &str, f: &FilterSpec) -> Result<()> {
        self.item_mut(id)?.source.filters.push(f.clone());
        self.operations.push("add_filter".into());
        Ok(())
    }
    fn set_audio_tracks(&mut self, id: &str, a: &AudioTrackConfig) -> Result<()> {
        a.validate()?;
        self.item_mut(id)?.source.audio = a.clone();
        self.operations.push("set_audio_tracks".into());
        Ok(())
    }
    fn start_recording(&mut self, c: &RecordingConfig) -> Result<()> {
        c.validate()?;
        if self.recording.is_some() {
            return Err(Error::State("already recording".into()));
        }
        self.recording = Some(c.clone());
        self.operations.push("start_recording".into());
        Ok(())
    }
    fn stop_recording(&mut self) -> Result<()> {
        if self.recording.take().is_none() {
            return Err(Error::State("not recording".into()));
        }
        self.operations.push("stop_recording".into());
        Ok(())
    }
}

#[cfg(test)]
mod collection_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restored_ids_accept_layers_and_reject_stale_or_duplicate_scenes() {
        let mut host = ObsController::new(MockBackend::default());
        let old = host.create_scene("Old show").unwrap();
        let id = "00000000-0000-0000-0000-000000000001";
        host.import_scene_collection(json!({
            "sources":[{"name":"Stage","id":"scene","uuid":id,"settings":{"items":[]}}],
            "current_program_scene":"Stage","scene_order":[{"name":"Stage"}]
        }))
        .unwrap();
        assert_eq!(host.program_id(), Some(id));
        assert!(host.backend_mut().select_scene(&old.id).is_err());
        host.select_scene(id).unwrap();
        let layer = host
            .add_source(
                id,
                "Guest",
                SourceKind::Custom("logiccut_graphic".into()),
                json!({"template":"lower","title":"Welcome"}),
            )
            .unwrap();
        let mut transform = layer.transform.clone();
        transform.pos = [147.0, 95.0];
        host.set_transform(&layer.id, transform).unwrap();
        assert_eq!(
            host.backend().scenes[id].items[0].transform.pos,
            [147.0, 95.0]
        );
        let stage = host.scenes()[0].clone();
        for invalid in [json!([]), json!([{}]), json!([stage, stage])] {
            assert!(host
                .backend_mut()
                .feature("import_scene_collection", &json!({"scenes":invalid}))
                .is_err());
            assert_eq!(host.backend().scenes[id].items[0].id, layer.id);
        }
    }
}
