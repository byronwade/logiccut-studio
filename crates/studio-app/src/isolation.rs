//! Independent recording is an explicit operator action in the main editor.
//! No assistant/tool endpoint, remembered selection, arbitrary path or device ID.
use super::{artifact_dir, Backend, Inner, Phase6, StudioResult};
use obs_bridge::{isolated_check, isolated_recovery, isolated_session, IsolatedSelection};
use serde_json::{json, Value};
use std::time::Duration;
use uuid::Uuid;

impl Inner {
    pub(super) fn tick_isolation(&self) -> Option<Duration> {
        let host = &self.server.controller;
        match host.backend() {
            Backend::Native(b) => b.tick_isolated(host.scenes(), host.program_id()),
            Backend::Mock(_) => None,
        }
    }
}

fn id(args: &Value) -> StudioResult<Uuid> {
    let s = args["id"].as_str().ok_or("Choose a Studio recording.")?;
    Uuid::parse_str(s)
        .ok()
        .filter(|id| id.to_string() == s)
        .ok_or_else(|| "Choose a Studio recording.".into())
}
fn dispatch(phase: &Phase6, action: &str, args: Value) -> StudioResult<Value> {
    let studio = &phase.studio;
    match action {
        "choices" => studio.execute(|inner| {
            let host = &inner.server.controller;
            if host
                .recording_status()
                .is_some_and(|r| r.active || r.finalize_pending)
            {
                return Err("Finish this recording before choosing new feeds.".into());
            }
            let Backend::Native(b) = host.backend() else {
                return Err("Recording needs the native capture engine.".into());
            };
            // Studio's normal record action selects the ordered [1..=6] buses.
            // The isolated plan rechecks the actual first bus before capture.
            b.isolated_choices(host.scenes(), host.program_id(), 1)
                .map_err(|e| e.to_string())
        }),
        "start" => {
            let request: IsolatedSelection = serde_json::from_value(args)
                .map_err(|_| "Review the separate feeds before starting.")?;
            let root = artifact_dir(&phase.root).join("recordings");
            studio.execute(move|inner|{
                if inner.shutting_down||inner.server.controller.recording_status().is_some_and(|r|r.active||r.finalize_pending) {
                    return Err("A recording is already active or still finishing.".into())
                }
                let capture=Uuid::new_v4();
                let container=inner.server.controller.studio_container().to_owned();
                let ext=match container.as_str(){"mkv"=>"mkv","mov"=>"mov",_=>"mp4"};
                let path=root.join(format!("{capture}.{ext}"));
                let config=inner.recording_config(Some(path.to_string_lossy().into_owned()),None,Some(container),None)?;
                let host=&inner.server.controller;
                let Backend::Native(b)=host.backend() else{return Err("Recording needs the native capture engine.".into())};
                b.prepare_isolated(request,host.scenes(),host.program_id(),&config).map_err(|e|e.to_string())?;
                // Use Studio's existing preview shutdown/reconnect, toolbar,
                // recording status, hotkeys, marker, retry and close paths.
                let result=inner.call("obs_start_recording","Record separate feeds",json!({"config":config}));
                let Backend::Native(b)=inner.server.controller.backend() else{unreachable!()};
                b.clear_isolated_request();
                let recording=result?;
                let _=inner.tick_isolation();
                Ok(json!({"recording":recording,"captureId":capture,"isolation":b.isolated_status()}))
            })
        }
        "status" => studio.execute(|inner| match inner.server.controller.backend() {
            Backend::Native(b) => Ok(b.isolated_status()),
            Backend::Mock(_) => Ok(Value::Null),
        }),
        "stop_feed" => {
            let capture = id(&args)?;
            let number = args["number"]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=7).contains(n))
                .ok_or("Choose one separate video feed.")?;
            studio.execute(move |inner| match inner.server.controller.backend() {
                Backend::Native(b) => b
                    .stop_isolated_feed(capture, number)
                    .map_err(|e| e.to_string()),
                Backend::Mock(_) => Err("Recording needs the native capture engine.".into()),
            })
        }
        "retry" => {
            let capture = id(&args)?;
            studio.execute(move |inner| match inner.server.controller.backend() {
                Backend::Native(b) => b.retry_isolated_journal(capture).map_err(|e| e.to_string()),
                Backend::Mock(_) => Err("Recording needs the native capture engine.".into()),
            })
        }
        "session" => {
            let capture = id(&args)?;
            let gate = studio.execute(|inner| Ok(inner.server.controller.recording_gate()))?;
            // Parse the bounded receipt on this worker, not the OBS owner.
            isolated_session(&artifact_dir(&phase.root).join("recordings"), capture, gate)
                .map_err(|e| e.to_string())
        }
        "recover" => {
            let capture = id(&args)?;
            let gate = studio.execute(|inner| Ok(inner.server.controller.recording_gate()))?;
            isolated_recovery(&artifact_dir(&phase.root).join("recordings"), capture, gate)
                .map_err(|e| e.to_string())
        }
        "check" => {
            let capture = id(&args)?;
            isolated_check(&artifact_dir(&phase.root).join("recordings"), capture)
                .map_err(|e| e.to_string())
        }
        _ => Err("Choose an available recording command.".into()),
    }
}

#[tauri::command]
pub async fn studio_isolated(
    window: tauri::Window,
    state: tauri::State<'_, Phase6>,
    action: String,
    args: Option<Value>,
    project: Option<String>,
) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Review separate feeds in the main Studio window.".into());
    }
    let phase = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let args = args.unwrap_or_else(|| json!({}));
        // The reviewed feeds belong to the project that was open. Status,
        // stopping and recovery stay available whatever is open now.
        if action == "start" {
            return phase.with_current_window(project.as_deref(), false, || {
                dispatch(&phase, &action, args)
            });
        }
        dispatch(&phase, &action, args)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_session_ids_never_accept_paths() {
        for key in [
            "C:\\video.mkv",
            "../capture",
            "device",
            "{07f668b4-1352-49ed-a664-392f235ebfc8}",
        ] {
            assert!(id(&json!({"id":key})).is_err());
        }
        let good = Uuid::new_v4();
        assert_eq!(id(&json!({"id":good})).unwrap(), good);
    }
}
