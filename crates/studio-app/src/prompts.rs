use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TakeIntent {
    Start,
    Stop,
    Handoff { stop: bool },
}

// A question, a negation, or a reference to recorded footage is never consent
// to open a recorder. Match complete commands, including the old Rec shortcut.
fn take_intent(lower: &str) -> StudioResult<Option<TakeIntent>> {
    let normalized = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = normalized.trim_end_matches(['.', '!']);
    let text = text.strip_prefix("please ").unwrap_or(text);
    let text = text.strip_suffix(" please").unwrap_or(text);
    let text = text.strip_suffix(" now").unwrap_or(text);
    let command = text.replace("multi-track", "multitrack").replace("multi track", "multitrack");
    let intent = match command.as_str() {
        "record" | "rec" | "start rec" | "start record" | "start recording" | "begin recording"
        | "start multitrack rec" | "start multitrack recording" => TakeIntent::Start,
        "stop rec" | "stop recording" | "stop multitrack rec" | "stop multitrack recording"
        | "end recording" | "finish recording" => TakeIntent::Stop,
        "send to logiccut" | "stop recording and send to logiccut" | "stop rec and send to logiccut" =>
            TakeIntent::Handoff { stop: true },
        "logiccut" | "intake" | "post-production" | "render" | "editing" | "logiccut intake"
        | "logiccut greenscreen" | "logiccut render" | "logiccut editing"
        | "send recording to logiccut" | "send the recording to logiccut"
        | "send this recording to logiccut" | "send my recording to logiccut"
        | "send to logiccut for editing" | "send to logiccut for greenscreen"
        | "send to logiccut for render" => TakeIntent::Handoff { stop: false },
        _ if command.split(|c: char| !c.is_alphanumeric()).any(|word| {
            matches!(word, "rec" | "record" | "recording" | "intake" | "logiccut" | "render" | "editing")
        }) || command.contains("post-production") => {
            return Err("Please use a clear command such as Start recording, Stop recording, or Send the recording to LogicCut.".into());
        }
        _ => return Ok(None),
    };
    Ok(Some(intent))
}

impl Inner {
    pub(super) fn prompt(&mut self, prompt: String) -> StudioResult<PromptResult> {
        let text = prompt.trim();
        if text.is_empty() {
            return Err("Prompt cannot be empty".into());
        }
        let lower = text.to_lowercase();
        let intent = if text.starts_with('{') || lower.starts_with("switch to ") {
            None
        } else {
            take_intent(&lower)?
        };
        let mut calls = Vec::new();
        if text.starts_with('{') {
            let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            let name = v["name"]
                .as_str()
                .ok_or("Structured prompt requires name and input")?;
            let input = v
                .get("input")
                .or_else(|| v.get("arguments"))
                .cloned()
                .unwrap_or(json!({}));
            calls.push(self.tool(name, "Structured studio instruction", input));
            self.sync_active(&calls);
        } else if let Some((tool, args)) = self.feature_prompt(text)? {
            calls.push(self.tool(tool, "Studio", args));
            let scenes = self.server.controller.list_scenes();
            let program = self.server.controller.list_transitions()["program"]
                .as_str()
                .map(str::to_owned);
            self.active = program
                .and_then(|name| scenes.iter().position(|s| s.name == name))
                .unwrap_or(self.active.min(scenes.len().saturating_sub(1)));
        } else if lower.starts_with("switch to ") {
            let requested = &text[10..];
            let scene = self
                .server
                .controller
                .list_scenes()
                .into_iter()
                .find(|s| s.name.eq_ignore_ascii_case(requested))
                .ok_or("Scene not found")?;
            calls.push(self.tool(
                "obs_select_scene",
                &scene.name,
                json!({"scene_id":scene.id}),
            ));
            self.sync_active(&calls);
        } else if lower.contains("export") && lower.contains("scene") {
            calls.push(self.tool("obs_export_scene_collection", "Scene collection", json!({})));
        } else if intent == Some(TakeIntent::Stop) {
            calls.push(self.tool("obs_stop_recording", "Take + studio manifest", json!({})));
        } else if intent == Some(TakeIntent::Start) {
            let config = self.recording_config(None, None, None, None)?;
            calls.push(self.tool(
                "obs_start_recording",
                "Six-track take",
                json!({"config":config}),
            ));
        } else if let Some(TakeIntent::Handoff { stop }) = intent {
            if stop && self
                .server
                .controller
                .recording_status()
                .is_some_and(|r| r.active && !r.finalize_pending && r.error.is_none())
            {
                calls.push(self.tool("obs_stop_recording", "Take + studio manifest", json!({})));
            }
            if !calls.iter().any(|c| c.status == "failed") {
                let status = self.server.controller.recording_status();
                let command = if lower.contains("greenscreen") {
                    "greenscreen"
                } else if lower.contains("render") {
                    "render"
                } else if lower.contains("editing") {
                    "editing_craft"
                } else {
                    "intake"
                };
                let mut input = json!({"command":command});
                if let Some(r) = status {
                    r.ensure_finished().map_err(|e| e.to_string())?;
                    input["recording"] = json!(r.config.output_path);
                    input["manifest"] = json!(r.manifest_path);
                }
                calls.push(self.tool("logiccut_dispatch", "LogicCut post-production", input));
            }
        } else if lower.contains("audio") || lower.contains("track") || lower.contains("route") {
            let scene = self.server.controller.list_scenes()[self.active].clone();
            let source = &scene
                .items
                .iter()
                .find(|i| i.source.kind == SourceKind::CameraDshow)
                .or_else(|| scene.items.first())
                .ok_or("Add a source before routing audio")?
                .source;
            let count = if lower.contains('6') || lower.contains("six") {
                6
            } else {
                3
            };
            let mut config = source.audio.clone();
            config.tracks = (1..=count).collect();
            calls.push(self.tool(
                "obs_set_audio_tracks",
                &source.name,
                json!({"source_id":source.id,"config":config}),
            ));
        } else if lower.contains("droid") || lower.contains("pip") || lower.contains("overhead") {
            let scene = self.server.controller.list_scenes()[self.active].clone();
            let existing = scene
                .items
                .iter()
                .find(|s| s.source.kind == SourceKind::DroidCam)
                .cloned();
            let item = if let Some(item) = existing {
                item
            } else {
                let name = format!("DroidCam PiP {}", uuid::Uuid::new_v4());
                let c=self.tool("obs_add_source",&name,json!({"scene_id":scene.id,"name":name,"kind":"droid_cam","settings":{"studio_box":[1390,700,450,286]}}));
                let result = serde_json::from_value::<SceneItem>(c.output.clone())
                    .map_err(|e| e.to_string())?;
                calls.push(c);
                result
            };
            let mut t = item.transform;
            t.pos = [1390., 700.];
            t.bounds = [450., 286.];
            t.scale = [0.25, 0.25];
            t.visible = true;
            calls.push(self.tool(
                "obs_set_transform",
                &item.source.name,
                json!({"item_id":item.id,"transform":t}),
            ));
        } else if lower.contains("green") || lower.contains("chroma") || lower.contains("build") {
            let scene = self.scene("Main Cam + Green Screen")?;
            calls.push(self.tool(
                "obs_select_scene",
                &scene.name,
                json!({"scene_id":scene.id}),
            ));
            self.sync_active(&calls);
            let item = scene
                .items
                .iter()
                .find(|i| i.source.kind == SourceKind::CameraDshow)
                .ok_or("Green screen scene has no camera")?;
            self.prompt_filter(
                &mut calls,
                &item.source,
                "Chroma Key",
                FilterKind::ChromaKey,
                json!({"key_color_type":"green","similarity":400}),
            );
            let mut t = item.transform.clone();
            t.visible = true;
            calls.push(self.tool(
                "obs_set_transform",
                &item.source.name,
                json!({"item_id":item.id,"transform":t}),
            ));
        } else if lower.starts_with("create scene ") {
            calls.push(self.tool("obs_create_scene", &text[13..], json!({"name":&text[13..]})));
        } else if lower.contains("lut") || lower.contains("look") {
            let scene = self.server.controller.list_scenes()[self.active].clone();
            let source = scene
                .items
                .iter()
                .find(|i| i.source.kind == SourceKind::CameraDshow)
                .or_else(|| scene.items.first())
                .ok_or("Add a source before adding a LUT")?
                .source
                .clone();
            self.prompt_filter(
                &mut calls,
                &source,
                "LUT",
                FilterKind::Lut,
                json!({"name":"Warm Workshop"}),
            );
        } else {
            // An unrecognized request still executes a real read-only MCP inspection.
            calls.push(self.tool("obs_list_scenes", "Studio inspection", json!({})));
        }
        let failed = calls.iter().any(|c| c.status == "failed");
        let queued = calls.iter().any(|c| c.output["status"] == "queued");
        let reply = if failed {
            "One or more studio operations failed. Inspect the tool details for the exact error."
        } else if queued {
            "LogicCut job queued. Its completion status is available in the live studio state."
        } else if lower.contains("rvm") {
            "Studio inspected. RVM requires an authorized LogicCut post-production handoff; it is not a loaded video filter."
        } else if calls.len() == 1 && calls[0].name == "obs_list_scenes" {
            "Studio inspected. Use a scene, source, audio, recording, or LogicCut command to make a specific change."
        } else {
            "Studio updated. The tool details show the executed operations."
        };
        Ok(PromptResult {
            assistant_reply: reply.into(),
            tool_calls: calls,
            state: self.snapshot(),
        })
    }
    fn prompt_filter(
        &mut self,
        calls: &mut Vec<ToolCall>,
        source: &SourceInfo,
        name: &str,
        kind: FilterKind,
        settings: Value,
    ) {
        let existing = source.filters.iter().any(|f| f.name == name);
        let (tool, input) = if existing {
            (
                "obs_update_filter",
                json!({"source_id":source.id,"filter":{"name":name,"kind":kind,"settings":settings},"enabled":true}),
            )
        } else {
            (
                "obs_add_filter",
                json!({"source_id":source.id,"name":name,"kind":kind,"settings":settings}),
            )
        };
        calls.push(self.tool(tool, &source.name, input));
    }
    fn sync_active(&mut self, calls: &[ToolCall]) {
        if let Some(c) = calls.last() {
            if c.name == "obs_select_scene" && c.status == "complete" {
                if let Some(n) = self
                    .server
                    .controller
                    .list_scenes()
                    .iter()
                    .position(|s| json!(s.id) == c.input["scene_id"])
                {
                    self.active = n
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod recording_handoff_tests {
    use super::*;

    #[test]
    fn recording_handoff_requires_explicit_capture_intent() {
        for text in ["rec", "record", "start multi-track rec", "please start recording now!"] {
            assert_eq!(take_intent(text).unwrap(), Some(TakeIntent::Start));
        }
        for text in ["stop rec", "stop recording", "please stop recording."] {
            assert_eq!(take_intent(text).unwrap(), Some(TakeIntent::Stop));
        }
        for text in ["don't record", "do not stop recording", "should I record?", "stop rec?",
            "maybe start recording", "recording", "start recording and stop rec",
            "never send to logiccut", "send my recording to logiccut without stopping"] {
            assert!(take_intent(text).is_err(), "{text}");
        }
        for text in ["show recent takes", "show the recorder", "recover my file"] {
            assert_eq!(take_intent(text).unwrap(), None);
        }
        let dir = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let file = dir.path().join("original.mkv");
        studio.start_recording(Some(file.to_string_lossy().into_owned()), Some("x264".into()),
            Some("mkv".into()), Some(vec![1])).unwrap();
        for text in ["don't stop recording", "stop rec?", "send the recording to logiccut", "render"] {
            assert!(studio.run_ai_prompt(text.into()).is_err(), "{text}");
            assert!(studio.bootstrap().unwrap().recording.unwrap().active);
        }
        studio.run_ai_prompt("Stop recording".into()).unwrap();
        let ready = studio.run_ai_prompt("Send the recording to LogicCut".into()).unwrap();
        assert_eq!(ready.tool_calls.len(), 1);
        assert_eq!(ready.tool_calls[0].name, "logiccut_dispatch");
        assert_eq!(ready.tool_calls[0].status, "complete");
        assert!(!ready.state.recording.unwrap().active);
        studio.shutdown().unwrap();
    }

    #[test]
    fn recording_handoff_prompts_require_a_finished_take() {
        let dir = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let media = dir.path().join("recording.mkv");
        let manifest = media.with_extension("studio.json");
        studio.start_recording(Some(media.to_string_lossy().into_owned()), Some("x264".into()),
            Some("mkv".into()), Some(vec![1])).unwrap();
        std::fs::write(&manifest, b"prior data").unwrap();
        assert!(studio.stop_recording(Some(true)).is_err());
        assert!(studio.run_ai_prompt("post-production".into()).is_err());
        let input = json!({"recording":media, "manifest":manifest});
        assert!(studio.handoff_to_logiccut("intake".into(), input.clone()).is_err());
        let structured = json!({"name":"logiccut_dispatch","input":{
            "command":"intake","recording":media,"manifest":manifest
        }});
        let response = studio.run_ai_prompt(structured.to_string()).unwrap();
        assert_eq!(response.tool_calls[0].status, "failed");
        assert_eq!(std::fs::read(&manifest).unwrap(), b"prior data");
        std::fs::rename(&manifest, dir.path().join("prior.json")).unwrap();
        let done = studio.stop_recording(Some(true)).unwrap();
        assert_eq!(done["handoff"]["status"], "complete");
        let response = studio.run_ai_prompt("post-production".into()).unwrap();
        assert_eq!(response.tool_calls[0].name, "logiccut_dispatch");
        assert_eq!(response.tool_calls[0].status, "complete");
        studio.shutdown().unwrap();
    }
}
