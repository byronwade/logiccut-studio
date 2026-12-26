//! A detached window can still be alive after the main editor changes project.
//! Edits share the Save and Open lock, so each one is checked against the
//! project its window was opened for and finishes before that project closes.
//! The lock is never held while waiting for a model, a window or a preview.
use super::*;

#[derive(Default)]
pub(super) struct WindowWrites {
    pub(super) paused: bool,
    pub(super) pending: bool,
    closing: bool,
}

#[derive(PartialEq, Clone, Copy)]
enum Effect {
    /// Reads, and every way to stop an output. Stopping must always work.
    Free,
    /// Outputs and playback. Only a detached window needs a current project.
    Control,
    /// Changes the saved composition.
    Edit,
}
// projects.js decides what to save from the same three lists. A test compares
// them, so an edit can't be accepted here and then never saved.
const EDITS: &[&str] = &[
    "direct", "design_move", "app_audio_add", "app_audio_mix", "silence_capture", "source_link",
    "source_remove", "scene_link", "graphic_add", "design_duplicate", "grade", "retry_edit",
    "connect_microphone", "device_route", "camera_connect",
];
const READS: &[&str] = &["obs_list_", "obs_get_", "obs_export_", "obs_stop_"];
const CONTROLS: &[&str] = &["obs_start_", "obs_save_", "obs_configure_", "obs_trigger_"];
fn effect(op: &str, args: &Value) -> Effect {
    match op {
        op if EDITS.contains(&op) => Effect::Edit,
        "destination_start" | "proposal_apply" => Effect::Control,
        "layer_motion" if !matches!(args["action"].as_str(), Some("status" | "stop")) => {
            Effect::Control
        }
        "tool" => tool_effect(args["tool"].as_str().unwrap_or_default()),
        _ => Effect::Free,
    }
}
fn tool_effect(name: &str) -> Effect {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
    if name == "studio_grade" {
        Effect::Edit
    } else if !name.starts_with("obs_")
        || starts(READS)
    {
        Effect::Free
    } else if starts(CONTROLS) {
        Effect::Control
    } else {
        Effect::Edit
    }
}

impl ProjectSession {
    fn accepts(&self, open: Option<&str>, detached: bool) -> StudioResult<()> {
        if self.blocked || self.windows.closing || self.open.as_deref() != open {
            return Err("The project changed. Reopen this control from the current project.".into());
        }
        if detached && self.windows.paused {
            return Err("Studio is saving this project. Try again in a moment.".into());
        }
        Ok(())
    }
    /// Pause or resume edits from detached windows. Reports an edit that
    /// finished without its window telling the main editor about it.
    pub(super) fn hold_windows(&mut self, args: &Value, paused: bool) -> StudioResult<Value> {
        if self.blocked || self.open.as_deref() != args["open"].as_str() {
            return Err("Saving is paused. Open a project to resume.".into());
        }
        self.windows.paused = paused;
        Ok(json!({"pending":self.windows.pending}))
    }
}

impl Phase6 {
    pub(crate) fn with_current_window<T>(
        &self,
        open: Option<&str>,
        detached: bool,
        edit: impl FnOnce() -> StudioResult<T>,
    ) -> StudioResult<T> {
        self.window_write(open, detached, false, edit)
    }
    fn window_write<T>(
        &self,
        open: Option<&str>,
        detached: bool,
        changes: bool,
        edit: impl FnOnce() -> StudioResult<T>,
    ) -> StudioResult<T> {
        let mut session = self
            .project_session
            .lock()
            .map_err(|_| "Reopen Studio before continuing.")?;
        session.accepts(open, detached)?;
        let result = edit();
        // The window can close before its own signal reaches the editor. An
        // edit that failed may still have changed part of the composition.
        if detached && changes {
            session.windows.pending = true;
        }
        result
    }
    pub(crate) fn request_from_window(
        &self,
        op: &str,
        mut args: Value,
        open: Option<String>,
        detached: bool,
    ) -> StudioResult<Value> {
        if op == "chat" {
            if detached {
                return Err("Send this message from the main Studio window.".into());
            }
            // Consumed by the tool loop. It is never sent to the model.
            args.as_object_mut()
                .ok_or("Enter a message.")?
                .insert("_studioOpen".into(), json!(open));
            return self.window_chat(args);
        }
        if op == "preview" && !detached {
            let mut frame = self.request(op, args)?;
            // An edit waiting to be saved, even when its window is gone. A
            // preview never waits for the project lock.
            if let (Some(map), Ok(session)) = (frame.as_object_mut(), self.project_session.try_lock()) {
                map.insert("window_edits".into(), json!(session.windows.pending && !session.blocked));
            }
            return Ok(frame);
        }
        let effect = effect(op, &args);
        if effect == Effect::Free || effect == Effect::Control && !detached {
            return self.request(op, args);
        }
        self.window_write(open.as_deref(), detached, effect == Effect::Edit, || {
            self.request(op, args)
        })
    }
    /// Run one assistant tool in the project its message was sent from.
    pub(crate) fn assistant_tool(&self, args: &Value, tool: &str, input: Value) -> StudioResult<Value> {
        match args.get("_studioOpen") {
            Some(open) if tool_effect(tool) != Effect::Free => {
                self.with_current_window(open.as_str(), false, || self.tool(tool, input))
            }
            _ => self.tool(tool, input),
        }
    }
    /// `discard` is the person's own choice to quit without saving. It is the
    /// only way past an edit that a failed save left behind.
    pub(crate) fn seal_project(&self, discard: bool) -> StudioResult<()> {
        let mut session = self
            .project_session
            .lock()
            .map_err(|_| "Reopen Studio before continuing.")?;
        // With saving paused there is no project this edit could be saved to.
        if session.windows.pending && !session.blocked && !discard {
            return Err("Another window made an edit. Save it, then close Studio.".into());
        }
        session.windows.closing = true;
        Ok(())
    }
    pub(crate) fn unseal_project(&self) {
        if let Ok(mut session) = self.project_session.lock() {
            session.windows.closing = false;
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn held_edits_are_saved_and_stale_requests_never_reach_the_reused_scene(){
        let home=tempfile::tempdir().unwrap();
        let host=StudioState::mock().unwrap();
        let api=Phase6::new(host.clone(),home.path().into());
        let request=|op:&str,args:Value|api.production_request(op,args);
        let a=request("new",json!({})).unwrap();
        request("activate",a.clone()).unwrap();
        let create=|name:&str,owner:&Value|api.request_from_window("tool",json!({"tool":"obs_create_scene","arguments":{"name":name}}),owner["open"].as_str().map(str::to_string),true);
        let scene=||host.bootstrap().unwrap().scenes[0].id.clone();
        let scene_a=scene();
        create("From the first panel",&a).unwrap();
        assert!(api.seal_project(false).is_err());
        assert!(request("new",json!({})).is_err());
        assert_eq!(request("hold_windows",a.clone()).unwrap()["pending"],true);
        assert!(create("Late during hold",&a).is_err());
        let saved=request("save",json!({"title":"First","edit":{},"open":a["open"]})).unwrap();
        let b=request("new",json!({})).unwrap();
        assert_eq!(scene(),scene_a);
        assert!(create("During load",&b).is_err());
        request("activate",b.clone()).unwrap();
        assert!(create("Late panel",&a).is_err());
        assert!(create("Missing open ticket",&json!({})).is_err());
        assert!(api.request_from_window("tool",json!({"tool":"obs_create_scene","arguments":{"name":"Old editor"}}),a["open"].as_str().map(str::to_string),false).is_err());
        assert_eq!(host.bootstrap().unwrap().scenes.len(),1);
        assert!(request("resume_windows",a.clone()).is_err());
        assert_eq!(request("hold_windows",b.clone()).unwrap()["pending"],false);
        api.seal_project(false).unwrap();
        assert!(create("During Quit",&b).is_err());
        api.unseal_project();
        request("resume_windows",b.clone()).unwrap();
        create("From the second panel",&b).unwrap();
        request("save",json!({"title":"Second","edit":{},"open":b["open"]})).unwrap();
        let load=request("open",json!({"id":saved["id"]})).unwrap();
        request("activate",json!({"id":saved["id"],"open":load["open"]})).unwrap();
        let names=host.bootstrap().unwrap().scenes.into_iter().map(|s|s.name).collect::<Vec<_>>();
        assert_eq!(names,["Scene 1","From the first panel"]);
        host.shutdown().unwrap();
    }
    #[test]
    fn changing_projects_after_asking_the_assistant_rejects_the_old_turn(){
        let home=tempfile::tempdir().unwrap();
        let host=StudioState::mock().unwrap();
        let api=Phase6::new(host.clone(),home.path().into());
        let request=|op:&str,args:Value|api.production_request(op,args);
        let first=request("new",json!({})).unwrap();
        request("activate",first.clone()).unwrap();
        let args=json!({"prompt":"/obs_create_scene {\"name\":\"From old conversation\"}","_studioOpen":first["open"]});
        let next=request("new",json!({})).unwrap();
        request("activate",next).unwrap();
        let result=api.request("chat",args).unwrap();
        assert_eq!(result["cards"][0]["status"],"error");
        assert_eq!(host.bootstrap().unwrap().scenes.len(),1);
        host.shutdown().unwrap();
    }
    #[test]
    fn the_page_saves_after_every_edit_that_studio_accepts() {
        let page = include_str!("../../../studio-ui/projects.js");
        let list = |name: &str| -> Vec<&str> {
            let (_, rest) = page.split_once(&format!("const {name}=[")).expect(name);
            rest.split_once("]").unwrap().0.split(',').map(|s| s.trim().trim_matches('\'')).collect()
        };
        assert_eq!(list("editOps"), EDITS);
        assert_eq!(list("readTools"), READS);
        assert_eq!(list("controlTools"), CONTROLS);
        assert!(tool_effect("obs_update_filter") == Effect::Edit);
    }
    #[test]
    fn a_preview_reports_an_edit_whose_window_has_closed() {
        let home = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let open = api.production_request("new", json!({})).unwrap();
        api.production_request("activate", open.clone()).unwrap();
        let ticket = || open["open"].as_str().map(str::to_owned);
        let pending = || api.request_from_window("preview", json!({}), ticket(), false).unwrap()["window_edits"].clone();
        assert_eq!(pending(), false);
        let scene = json!({"tool":"obs_create_scene","arguments":{"name":"Late"}});
        api.request_from_window("tool", scene, ticket(), true).unwrap();
        assert_eq!(pending(), true);
        api.production_request("save", json!({"title":"Show","edit":{},"open":open["open"]})).unwrap();
        assert_eq!(pending(), false);
        host.shutdown().unwrap();
    }
    #[test]
    fn stopping_an_output_never_needs_a_current_project() {
        for tool in ["obs_stop_recording", "obs_stop_streaming", "obs_list_scenes"] {
            assert!(tool_effect(tool) == Effect::Free, "{tool}");
        }
        assert!(effect("destination_stop", &json!({})) == Effect::Free);
        assert!(effect("layer_motion", &json!({"action":"stop"})) == Effect::Free);
        let home = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let first = api.production_request("new", json!({})).unwrap();
        // Not activated yet, as when a project could not be opened.
        let send = |tool: &str, detached: bool| {
            api.request_from_window("tool", json!({"tool":tool,"arguments":{}}), Some("old".into()), detached)
        };
        assert!(!send("obs_stop_replay_buffer", true).is_err_and(|e| e.contains("project")));
        assert!(send("obs_start_replay_buffer", true).unwrap_err().contains("project"));
        assert!(!send("obs_start_replay_buffer", false).is_err_and(|e| e.contains("project")));
        api.production_request("activate", first).unwrap();
        host.shutdown().unwrap();
    }
    #[test]
    fn a_failed_save_keeps_an_edit_from_another_window_pending() {
        let home = tempfile::tempdir().unwrap();
        let host = StudioState::mock().unwrap();
        let api = Phase6::new(host.clone(), home.path().into());
        let request = |op: &str, args: Value| api.production_request(op, args);
        let a = request("new", json!({})).unwrap();
        request("activate", a.clone()).unwrap();
        let open = a["open"].as_str().map(str::to_owned);
        let scene = json!({"tool":"obs_create_scene","arguments":{"name":"Second"}});
        api.request_from_window("tool", scene, open, true).unwrap();
        assert!(request("save", json!({"title":"","edit":{},"open":a["open"]})).is_err());
        assert!(request("new", json!({})).unwrap_err().contains("window"));
        // Only an explicit choice to quit without saving gets past it.
        assert!(api.seal_project(false).is_err());
        api.seal_project(true).unwrap();
        api.unseal_project();
        assert!(api.seal_project(false).is_err());
        request("save", json!({"title":"First","edit":{},"open":a["open"]})).unwrap();
        request("new", json!({})).unwrap();
        host.shutdown().unwrap();
    }
}
