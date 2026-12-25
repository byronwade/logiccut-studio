//! Motion lives on the capture owner. Only start, transport and authored
//! key edits cross the webview boundary. Playback never owns OBS pointers.
use crate::{Inner, StudioResult, StudioState};
use serde_json::Value;
use std::time::Duration;

impl Inner {
    pub(super) fn tick_layer_motion(&mut self) -> Duration {
        self.layer_motion.tick(&mut self.server.controller)
    }
}
impl StudioState {
    pub(super) fn layer_motion(&self, args: Value) -> StudioResult<Value> {
        self.execute(move |inner| {
            inner
                .layer_motion
                .request(&mut inner.server.controller, args)
                .map_err(|e| e.to_string())
        })
    }
}
