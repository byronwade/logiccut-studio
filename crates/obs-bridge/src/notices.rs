//! What the person has to be told about an output that ended by itself, and the one
//! place where Studio's own record of its outputs follows the engine.
use crate::*;

/// The page shows each number once, so nothing is lost while it is hidden.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Notice {
    pub id: u64,
    pub problem: bool,
    pub text: String,
}
pub(crate) const DETAILS_LOST: &str = "Studio could not write the details file for this recording, which holds its markers and scenes. The recording itself is not affected.";
const REPLAY_LOST: &str =
    "Studio could not save the replay. Check the free space on the drive, then save again.";

fn words(over: &EndedOutput, container: Option<&RecordingContainer>) -> String {
    let advice = match over.drive_full {
        true => "Free some space",
        false => "Check the drive",
    };
    let why = match over.drive_full {
        true => "because the drive is full",
        false => "by itself",
    };
    let name = over.label.as_deref().unwrap_or("the streaming service");
    match over.output.as_str() {
        "recording" => {
            let kept = match container {
                _ if over.file_bytes == 0 => "and nothing was saved",
                Some(RecordingContainer::Mp4 | RecordingContainer::Mov) => {
                    "and the file may not open"
                }
                _ => "and only the first part is saved",
            };
            format!("Recording stopped {why}, {kept}. {advice}, then record again.")
        }
        "replay_buffer" if over.saving => format!(
            "The replay was not saved, and the replay buffer stopped. {advice}, then start it again."
        ),
        "replay_buffer" => {
            format!("The replay buffer stopped {why}. {advice}, then start it again.")
        }
        "virtual_cam" => "The virtual camera stopped by itself. Start it again.".into(),
        _ if !over.was_live => format!(
            "Studio could not connect to {name}. Check the server address and the stream key, then start the stream again."
        ),
        _ if over.disconnected => format!(
            "Studio lost the connection to {name}, and the stream ended. Check your internet connection, then start it again."
        ),
        _ => format!("The stream to {name} stopped by itself. Start it again."),
    }
}

impl<B: StudioBackend> ObsController<B> {
    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }
    pub(crate) fn notify(&mut self, problem: bool, text: impl Into<String>) {
        self.notice_id += 1;
        self.notices.push(Notice {
            id: self.notice_id,
            problem,
            text: text.into(),
        });
        let old = self.notices.len().saturating_sub(20);
        self.notices.drain(..old);
    }
    /// Let Studio's own record follow what the engine did by itself. Call it before
    /// anything that asks what is running.
    pub fn settle_outputs(&mut self) {
        for event in self.backend.output_events() {
            match event {
                OutputEvent::ReplaySaved => self.notify(false, "Replay saved."),
                OutputEvent::ReplayLost => self.notify(true, REPLAY_LOST),
                OutputEvent::Ended(over) => {
                    match over.output.as_str() {
                        "stream" => self.features.streaming = false,
                        "virtual_cam" => self.features.virtual_cam = false,
                        "replay_buffer" => self.features.replay_active = false,
                        _ => {}
                    }
                    if !over.requested {
                        let take = self.recording.as_ref();
                        let text = words(&over, take.map(|take| &take.config.container));
                        self.notify(true, text);
                    }
                    if over.output == "recording" && self.recording_is_active() {
                        self.finish_take(over.at, over.utc);
                        self.ended_by_itself = true;
                    }
                }
            }
        }
    }
    /// Before Studio closes: wait for a replay that is being written and end the
    /// recording properly. Returns what the person would otherwise never hear.
    pub fn finish_outputs(&mut self, seconds: u64) -> Vec<String> {
        let known = self.notice_id;
        self.settle_outputs();
        let _ = self
            .backend
            .feature("finish_replay", &json!({"seconds":seconds}));
        self.settle_outputs();
        if self.recording_is_active() && self.stop_recording().is_err() {
            self.notify(
                true,
                "Studio could not finish the recording. The file may be incomplete.",
            );
        }
        let new = self.notices.iter().filter(|n| n.problem && n.id > known);
        new.map(|notice| notice.text.clone()).collect()
    }
}
