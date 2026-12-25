//! Reversible scene removal never reloads the live collection. The owner
//! validates a one-use review, detaches one off-air scene, and holds only
//! its authoring data. No native camera or scene handles enter undo history.
use crate::*;
use std::collections::{BTreeSet, VecDeque};
use uuid::Uuid;

const MAX_UNDO: usize = 24;
const BUDGET: usize = 16 * 1024 * 1024;
const CHANGED: &str = "The scene changed. Review it again before removing it.";

#[derive(Default)]
pub(crate) struct SceneHistory {
    review: Option<(String, Value)>,
    entries: VecDeque<Recovery>,
    bytes: usize,
}

struct Recovery {
    key: String,
    position: usize,
    scene: SceneInfo,
    private: BTreeSet<String>,
    items: BTreeMap<String, SceneItemState>,
    audio: BTreeMap<String, AudioMixerPatch>,
    enabled: BTreeMap<String, bool>,
    original: Option<Original>,
    cost: usize,
}

struct Original {
    definitions: Vec<(usize, Value)>,
    order: Option<(usize, Value)>,
}
impl Original {
    fn take(raw: &Value, names: &BTreeSet<&str>, title: &str) -> Result<Self> {
        let definitions: Vec<_> = raw["sources"]
            .as_array()
            .ok_or_else(|| Error::Invalid(CHANGED.into()))?
            .iter()
            .enumerate()
            .filter(|(_, v)| v["name"].as_str().is_some_and(|n| names.contains(n)))
            .map(|(at, row)| (at, row.clone()))
            .collect();
        if definitions.len() != names.len()
            || !definitions
                .iter()
                .any(|(_, s)| s["name"] == title && s["id"] == "scene")
        {
            return Err(Error::Invalid(
                "Check the imported scene definitions before removing this scene.".into(),
            ));
        }
        let order = raw["scene_order"]
            .as_array()
            .and_then(|v| v.iter().enumerate().find(|(_, s)| s["name"] == title))
            .map(|(at, row)| (at, row.clone()));
        Ok(Self { definitions, order })
    }
    fn remove(&self, raw: &mut Value) {
        if let Some(defs) = raw["sources"].as_array_mut() {
            for (at, _) in self.definitions.iter().rev() {
                defs.remove(*at);
            }
        }
        if let Some((at, _)) = &self.order {
            if let Some(order) = raw["scene_order"].as_array_mut() {
                order.remove(*at);
            }
        }
    }
    fn insert(&self, raw: &mut Value) {
        if let Some(defs) = raw["sources"].as_array_mut() {
            for (at, row) in &self.definitions {
                defs.insert((*at).min(defs.len()), row.clone());
            }
        }
        if let Some((at, row)) = &self.order {
            if let Some(order) = raw["scene_order"].as_array_mut() {
                order.insert((*at).min(order.len()), row.clone());
            }
        }
    }
}

impl<B: StudioBackend> ObsController<B> {
    fn removable_index(&self, id: &str) -> Result<usize> {
        let index = self
            .scenes
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| Error::NotFound("This scene is no longer available.".into()))?;
        let s = &self.scenes[index];
        if self.scenes.len() <= 1 {
            return Err(Error::State("Keep at least one scene.".into()));
        }
        if self.program_id() == Some(id) {
            return Err(Error::State(
                "Switch Program to another scene first.".into(),
            ));
        }
        if self.features.studio_mode
            && self
                .features
                .preview
                .as_deref()
                .is_some_and(|n| n == id || n == s.name)
        {
            return Err(Error::State("Cue another scene in Preview first.".into()));
        }
        if let Some(raw) = &self.features.collection {
            // An imported group can be detached from every current layout
            // while still referencing a scene by name or UUID.
            for node in raw["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(raw["groups"].as_array().into_iter().flatten())
            {
                if node["name"] == s.name || !matches!(node["id"].as_str(), Some("scene" | "group"))
                {
                    continue;
                }
                if node["settings"]["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|i| i["name"] == s.name || i["source_uuid"] == s.id)
                {
                    return Err(Error::State(format!(
                        "Remove the link in “{}” first.",
                        node["name"].as_str().unwrap_or("the collection")
                    )));
                }
            }
        }
        for other in &self.scenes {
            if items_ref(&other.items).any(|i| {
                i.source.kind.obs_id() == "scene" && (i.source.id == id || i.source.name == s.name)
            }) {
                return Err(Error::State(format!(
                    "Remove the link in “{}” first.",
                    other.name
                )));
            }
        }
        if items_ref(&s.items).any(|i| {
            self.features
                .item_state
                .get(&i.id)
                .is_some_and(|v| v.locked == Some(true))
        }) {
            return Err(Error::State("Unlock this scene’s layers first.".into()));
        }
        if s.items
            .iter()
            .any(|i| !i.children.is_empty() || i.source.kind.obs_id() == "group")
        {
            return Err(Error::State(
                "Ungroup imported OBS groups before removing this scene.".into(),
            ));
        }
        Ok(index)
    }

    // Include the lock and alignment state, mixer and filter switches. These
    // don't live in SceneInfo, but are part of what the operator reviewed.
    fn reviewed(&self, scene: &SceneInfo) -> Value {
        let meta = scene
            .items
            .iter()
            .map(|i| {
                let fx = i
                    .source
                    .filters
                    .iter()
                    .map(|f| {
                        self.features
                            .filter_enabled
                            .get(&format!("{}:{}", i.source.id, f.name))
                    })
                    .collect::<Vec<_>>();
                json!([
                    self.features.item_state.get(&i.id),
                    self.features.audio_state.get(&i.source.id),
                    fx
                ])
            })
            .collect::<Vec<_>>();
        json!({"scene":scene,"meta":meta})
    }
    pub fn review_scene_removal(&mut self, id: &str) -> Result<Value> {
        self.scene_history.review = None;
        let index = self.removable_index(id)?;
        let scene = &self.scenes[index];
        let data = self.reviewed(scene);
        if serde_json::to_vec(&data)?.len() > BUDGET / 2 {
            return Err(Error::State(
                "This scene exceeds the undo buffer. Remove some layers first.".into(),
            ));
        }
        let key = Uuid::new_v4().to_string();
        let result = json!({"scene":data["scene"],"meta":data["meta"],"key":key});
        self.scene_history.review = Some((key, data));
        Ok(result)
    }
    pub fn removed_scenes(&self) -> Value {
        Value::Array(self.scene_history.entries.iter().rev().map(|v|
            json!({"key":v.key,"scene":v.scene.id,"name":v.scene.name,"layers":v.scene.items.len()})
        ).collect())
    }
    pub fn remove_reviewed_scene(&mut self, id: &str, key: &str) -> Result<Value> {
        let (ticket, earlier) = self
            .scene_history
            .review
            .take()
            .ok_or_else(|| Error::State(CHANGED.into()))?;
        let index = self.removable_index(id)?;
        let scene = &self.scenes[index];
        if ticket != key || earlier != self.reviewed(scene) {
            return Err(Error::State(CHANGED.into()));
        }
        let used: BTreeSet<_> = self
            .scenes
            .iter()
            .filter(|s| s.id != id)
            .flat_map(|s| items_ref(&s.items))
            .map(|i| &i.source.id)
            .chain(self.features.detached_sources.keys())
            .collect();
        let mut private = BTreeSet::new();
        let mut names = BTreeSet::from([scene.name.as_str()]);
        let (mut items, mut audio, mut enabled) =
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for i in &scene.items {
            if let Some(meta) = self.features.item_state.get(&i.id) {
                items.insert(i.id.clone(), meta.clone());
            }
            let src = &i.source;
            if src.kind.obs_id() == "scene" || used.contains(&src.id) {
                continue;
            }
            private.insert(src.id.clone());
            names.insert(src.name.as_str());
            if let Some(mix) = self.features.audio_state.get(&src.id) {
                audio.insert(src.id.clone(), mix.clone());
            }
            for f in &src.filters {
                let label = format!("{}:{}", src.id, f.name);
                if let Some(on) = self.features.filter_enabled.get(&label) {
                    enabled.insert(label, *on);
                }
            }
        }
        let original = self
            .features
            .collection
            .as_ref()
            .map(|v| Original::take(v, &names, &scene.name))
            .transpose()?;
        let cost = serde_json::to_vec(&earlier)?.len()
            + original
                .as_ref()
                .map(|v| serde_json::to_vec(&v.definitions))
                .transpose()?
                .map_or(0, |b| b.len());
        if cost > BUDGET {
            return Err(Error::State("This scene exceeds the undo buffer.".into()));
        }
        let payload = json!({"id":id,"items":scene.items.iter().map(|i|&i.id).collect::<Vec<_>>(),"private":private});
        self.backend.feature("release_scene", &payload)?;
        let scene = self.scenes.remove(index);
        let program = self
            .scenes
            .iter()
            .find(|s| Some(&s.id) == self.active_scene.as_ref())
            .map(|s| s.name.clone());
        if self
            .features
            .preview
            .as_deref()
            .is_some_and(|n| n == id || n == scene.name)
        {
            self.features.preview = program.clone();
        }
        if let (Some(raw), Some(source)) = (&mut self.features.collection, &original) {
            source.remove(raw);
            if raw["current_scene"] == scene.name {
                raw["current_scene"] = json!(program);
            }
        }
        for k in items.keys() {
            self.features.item_state.remove(k);
        }
        for k in audio.keys() {
            self.features.audio_state.remove(k);
        }
        for k in enabled.keys() {
            self.features.filter_enabled.remove(k);
        }
        let restore = Uuid::new_v4().to_string();
        let result =
            json!({"key":restore,"scene":scene.id,"name":scene.name,"layers":scene.items.len()});
        let h = &mut self.scene_history;
        while h.entries.len() >= MAX_UNDO || h.bytes + cost > BUDGET {
            if let Some(entry) = h.entries.pop_front() {
                h.bytes = h.bytes.saturating_sub(entry.cost);
            } else {
                break;
            }
        }
        h.bytes += cost;
        h.entries.push_back(Recovery {
            key: restore,
            scene,
            position: index,
            private,
            items,
            audio,
            enabled,
            original,
            cost,
        });
        Ok(result)
    }

    pub fn restore_removed_scene(&mut self, key: &str) -> Result<SceneInfo> {
        let n=self.scene_history.entries.iter().position(|r|r.key==key)
          .ok_or_else(||Error::State("This scene is no longer in Undo. Open the saved project version to recover it.".into()))?;
        let record = &self.scene_history.entries[n];
        let mut next = record.scene.clone();
        if record.original.is_some() != self.features.collection.is_some() {
            return Err(Error::State(
                "The collection changed. Open the saved project version to recover this scene."
                    .into(),
            ));
        }
        let mut needed = BTreeSet::from([next.name.as_str()]);
        needed.extend(
            next.items
                .iter()
                .filter(|i| record.private.contains(&i.source.id))
                .map(|i| i.source.name.as_str()),
        );
        let mut unavailable: BTreeSet<_> = self.scenes.iter().map(|s| s.name.as_str()).collect();
        unavailable.extend(
            self.scenes
                .iter()
                .flat_map(|s| items_ref(&s.items))
                .map(|i| i.source.name.as_str()),
        );
        unavailable.extend(
            self.features
                .detached_sources
                .values()
                .map(|s| s.name.as_str()),
        );
        if !needed.is_disjoint(&unavailable) || self.scenes.iter().any(|s| s.id == next.id) {
            return Err(Error::State(
                "A scene or source has reused this name. Rename the new one before restoring."
                    .into(),
            ));
        }
        if let Some(raw) = &self.features.collection {
            if raw["sources"].as_array().is_none_or(|defs| {
                defs.iter()
                    .any(|v| v["name"].as_str().is_some_and(|n| needed.contains(n)))
            }) {
                return Err(Error::State(
                    "An imported definition conflicts with this scene.".into(),
                ));
            }
        }
        let live = self
            .scenes
            .iter()
            .flat_map(|s| items_ref(&s.items))
            .collect::<Vec<_>>();
        let mut sources: BTreeMap<_, _> = self.features.detached_sources.iter().collect();
        for item in &live {
            sources.insert(&item.source.id, &item.source);
        }
        let live_items: BTreeSet<_> = live.iter().map(|i| &i.id).collect();
        for item in &mut next.items {
            if live_items.contains(&item.id) {
                return Err(Error::State(
                    "A layer in this scene is already in use.".into(),
                ));
            }
            let src = &mut item.source;
            if src.kind.obs_id() == "scene" {
                if !self.scenes.iter().any(|s| {
                    s.name == src.name
                        && (s.id == src.id
                            || (record.original.is_some()
                                && src.id == format!("import-source-{}", s.name)))
                }) {
                    return Err(Error::State(format!("Restore “{}” first.", src.name)));
                }
            } else if record.private.contains(&src.id) {
                if sources.contains_key(&src.id) {
                    return Err(Error::State(CHANGED.into()));
                }
            } else {
                let current = sources.get(&src.id).ok_or_else(|| {
                    Error::State(format!(
                        "Restore the scene that provides “{}” first.",
                        src.name
                    ))
                })?;
                if current.name != src.name || current.kind != src.kind {
                    return Err(Error::State(CHANGED.into()));
                }
                // A reused source might have changed color, gain or filters since
                // removal. Restore the placement without reverting any shared edits.
                *src = (**current).clone();
            }
        }
        self.backend.create_scene(&SceneInfo {
            id: next.id.clone(),
            name: next.name.clone(),
            items: vec![],
        })?;
        let build = (|| -> Result<()> {
            let mut sorted: Vec<_> = next.items.iter().collect();
            sorted.sort_by_key(|i| i.transform.order);
            let mut added = BTreeSet::new();
            for i in sorted {
                // Recreate native filters once, after all references have
                // been established. The serialized source carries its filters
                // and some backends copy that data when adding an item.
                let mut layer = i.clone();
                if record.private.contains(&i.source.id) {
                    layer.source.filters.clear();
                }
                self.backend.add_source(&next.id, &layer)?;
                if let Some(meta) = record.items.get(&i.id) {
                    self.backend.feature(
                        "set_scene_item_state",
                        &json!({"item_id":i.id,"state":meta,"transform":i.transform}),
                    )?;
                }
                let src = &i.source;
                if !record.private.contains(&src.id) || !added.insert(&src.id) {
                    continue;
                }
                if let Some(mix) = record.audio.get(&src.id) {
                    // A per-layer undo never switches the global output device.
                    let mut patch = mix.clone();
                    patch.monitoring_device = None;
                    self.backend.feature(
                        "set_audio_mixer",
                        &json!({"source_id":src.id,"audio":src.audio,"patch":patch}),
                    )?;
                }
                for f in &src.filters {
                    self.backend.add_filter(&src.id, f)?;
                    if record.enabled.get(&format!("{}:{}", src.id, f.name)) == Some(&false) {
                        self.backend.feature("manage_filter",&json!({"action":"update","source_id":src.id,"filter":f,"enabled":false}))?;
                    }
                }
            }
            Ok(())
        })();
        if let Err(failure) = build {
            self.backend.feature("release_scene",&json!({"id":next.id,"private":record.private,"items":next.items.iter().map(|i|&i.id).collect::<Vec<_>>()}))?;
            return Err(failure);
        }
        let record = self
            .scene_history
            .entries
            .remove(n)
            .expect("reviewed inactive scene");
        self.scene_history.bytes = self.scene_history.bytes.saturating_sub(record.cost);
        self.features.item_state.extend(record.items);
        self.features.audio_state.extend(record.audio);
        self.features.filter_enabled.extend(record.enabled);
        if let (Some(raw), Some(saved)) = (&mut self.features.collection, record.original) {
            saved.insert(raw);
        }
        self.scenes
            .insert(record.position.min(self.scenes.len()), next.clone());
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type Studio = ObsController<MockBackend>;

    fn setup() -> (Studio, String, String) {
        let mut c = ObsController::new(MockBackend::default());
        let a = c.create_scene("On air").unwrap();
        let b = c.create_scene("Draft").unwrap();
        (c, a.id, b.id)
    }
    fn review(c: &mut Studio, id: &str) -> String {
        c.review_scene_removal(id).unwrap()["key"]
            .as_str()
            .unwrap()
            .into()
    }
    fn remove(c: &mut Studio, id: &str) -> String {
        let key = review(c, id);
        c.remove_reviewed_scene(id, &key).unwrap()["key"]
            .as_str()
            .unwrap()
            .into()
    }

    #[test]
    fn protect_the_program_cued_linked_and_locked_scenes() {
        let (mut c, a, b) = setup();
        assert!(c.review_scene_removal(&a).is_err());
        c.set_studio_mode(true).unwrap();
        c.set_preview_scene("Draft").unwrap();
        assert!(c.review_scene_removal(&b).is_err());
        c.set_preview_scene("On air").unwrap();
        let item = c
            .add_source(&b, "Title", SourceKind::Text, json!({"text":"Hello"}))
            .unwrap();
        let ticket = review(&mut c, &b);
        c.set_scene_item_state(
            &b,
            &item.id,
            SceneItemState {
                locked: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(c.remove_reviewed_scene(&b, &ticket).is_err());
        assert!(c.review_scene_removal(&b).is_err());
        c.set_scene_item_state(
            &b,
            &item.id,
            SceneItemState {
                locked: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        let ticket = review(&mut c, &b);
        c.add_nested_scene(&a, &b).unwrap();
        assert!(c.remove_reviewed_scene(&b, &ticket).is_err());
        assert!(c.review_scene_removal(&b).is_err());
        assert_eq!(c.scenes.len(), 2);
        assert!(c.removed_scenes().as_array().unwrap().is_empty());
    }
    #[test]
    fn stale_reviews_and_repeated_keys_never_remove_a_changed_scene() {
        let (mut c, a, b) = setup();
        let item = c
            .add_source(&b, "Title", SourceKind::Text, json!({"text":"First"}))
            .unwrap();
        let ticket = review(&mut c, &b);
        c.update_source_settings(&b, &item.id, json!({"text":"Later"}), false)
            .unwrap();
        assert!(c.remove_reviewed_scene(&b, &ticket).is_err());
        assert!(c.remove_reviewed_scene(&b, &ticket).is_err());
        let valid = review(&mut c, &b);
        assert!(c.remove_reviewed_scene(&b, "wrong").is_err());
        assert!(c.remove_reviewed_scene(&b, &valid).is_err());
        let t = remove(&mut c, &b);
        assert_eq!(c.program_id(), Some(a.as_str()));
        assert_eq!(c.scenes.len(), 1);
        assert!(c.review_scene_removal(&a).is_err());
        let restored = c.restore_removed_scene(&t).unwrap();
        assert_eq!(restored.items[0].source.settings["text"], "Later");
        assert!(c.restore_removed_scene(&t).is_err());
        assert_eq!(c.scenes.len(), 2);
    }
    #[test]
    fn restore_private_layers_and_keep_new_edits_on_shared_inputs() {
        let (mut c, a, b) = setup();
        let shared = c
            .add_source(&a, "Shared", SourceKind::Color, json!({"color":123}))
            .unwrap();
        let link = c.link_source(&b, &shared.source.id).unwrap();
        let own = c
            .add_source(&b, "Voice", SourceKind::AudioInput, json!({}))
            .unwrap();
        c.set_audio_mixer(
            &own.source.id,
            AudioMixerPatch {
                muted: Some(true),
                tracks: Some(vec![3, 5]),
                mono: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        c.set_scene_item_state(
            &b,
            &own.id,
            SceneItemState {
                alignment: Some(1),
                visible: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        c.manage_filter(
            (&b, &own.id),
            FilterAction::Add,
            "Dynamics",
            Some("compressor_filter".into()),
            Some(false),
            Some(json!({"ratio":2})),
        )
        .unwrap();
        let t = remove(&mut c, &b);
        assert!(!c.backend.scenes.contains_key(&b));
        assert!(!c.features.item_state.contains_key(&own.id));
        assert!(!c.features.audio_state.contains_key(&own.source.id));
        c.update_source_settings(&a, &shared.id, json!({"color":321}), false)
            .unwrap();
        let revised = c.restore_removed_scene(&t).unwrap();
        assert_eq!(revised.items[0].id, link.id);
        assert_eq!(revised.items[0].source.settings["color"], 321);
        assert!(revised.items[1].source.audio.muted);
        assert_eq!(revised.items[1].source.audio.tracks, vec![3, 5]);
        assert_eq!(c.features.item_state[&own.id].alignment, Some(1));
        assert_eq!(c.features.audio_state[&own.source.id].mono, Some(true));
        assert!(!c.features.filter_enabled[&format!("{}:Dynamics", own.source.id)]);
        assert_eq!(revised.items[1].source.filters.len(), 1);
        assert_eq!(c.backend.scenes[&b].items[1].source.filters.len(), 1);
        assert_eq!(c.program_id(), Some(a.as_str()));
    }
    #[test]
    fn restore_imported_json_in_place_and_discard_history_on_another_collection() {
        let (mut c, _, b) = setup();
        c.add_source(&b, "Accent", SourceKind::Color, json!({"color":123}))
            .unwrap();
        c.create_scene("Credits").unwrap();
        let mut raw = c.export_scene_collection();
        raw["scene_order"] =
            json!([{"name":"On air"},{"name":"Draft","unknown":123},{"name":"Credits"}]);
        raw["current_program_scene"] = json!("On air");
        raw["current_scene"] = json!("On air");
        c.import_scene_collection(raw.clone()).unwrap();
        let id = c.scenes[1].id.clone();
        let key = remove(&mut c, &id);
        let partial = c.export_scene_collection();
        assert_eq!(partial["scene_order"].as_array().unwrap().len(), 2);
        assert!(partial["sources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["name"] != "Draft"));
        assert!(partial["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "Accent"));
        c.restore_removed_scene(&key).unwrap();
        assert_eq!(c.export_scene_collection(), raw);
        let stale = remove(&mut c, &id);
        c.import_scene_collection(partial).unwrap();
        assert!(c.restore_removed_scene(&stale).is_err());
        assert_eq!(c.removed_scenes(), json!([]));
    }
    #[test]
    fn name_collisions_do_not_overwrite_or_consume_the_undo_entry() {
        let (mut c, _, b) = setup();
        let key = remove(&mut c, &b);
        let replacement = c.create_scene("Draft").unwrap();
        assert!(c.restore_removed_scene(&key).is_err());
        assert_eq!(c.scenes[1].id, replacement.id);
        remove(&mut c, &replacement.id);
        assert_eq!(c.restore_removed_scene(&key).unwrap().id, b);
    }
    #[test]
    fn history_is_bounded_and_never_keeps_a_native_graph() {
        let (mut c, _, b) = setup();
        let first = remove(&mut c, &b);
        for n in 0..MAX_UNDO {
            let scene = c.create_scene(&format!("Take {n}")).unwrap();
            remove(&mut c, &scene.id);
        }
        assert_eq!(c.removed_scenes().as_array().unwrap().len(), MAX_UNDO);
        assert_eq!(c.backend.scenes.len(), 1);
        assert!(c.restore_removed_scene(&first).is_err());
        assert!(c.scene_history.bytes <= BUDGET);
    }
}
