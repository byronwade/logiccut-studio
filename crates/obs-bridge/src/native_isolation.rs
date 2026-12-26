//! Optional, owner-thread, independently encoded video feeds. The master
//! recorder is always the existing recorder. Isolated failure is reported
//! separately and must never alter a successful or failed master result.
use super::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;
#[path = "isolation/clock.rs"]
mod clock;
#[path = "isolation/digest.rs"]
mod digest;
#[path = "isolation/files.rs"]
mod files;
#[path = "isolation/journal.rs"]
mod journal;
#[path = "isolation/layout.rs"]
mod layout;
#[path = "isolation/pick.rs"]
mod pick;
#[path = "isolation/recover.rs"]
mod recover;
#[cfg(test)]
#[path = "isolation/take_tests.rs"]
mod take_tests;
#[cfg(test)]
#[path = "isolation/tests.rs"]
mod tests;
#[path = "isolation/views.rs"]
mod views;

pub(super) use clock::Observer;
use clock::Samples;
use files::Files;
pub use pick::IsolatedSelection;
use pick::{Role, Selected};
pub(crate) use recover::has_feeds;
pub use recover::{isolated_check, isolated_recovery};
use views::Camera;

#[derive(Default)]
pub(super) struct State {
    catalog: Option<pick::Catalog>,
    next: Option<pick::Plan>,
    running: Option<Session>,
    last: Option<Value>,
    retry: Option<(Files, journal::Receipt)>,
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
#[serde(deny_unknown_fields)]
struct Rate {
    base: [u32; 2],
    width: u32,
    height: u32,
    num: u32,
    den: u32,
}
impl Rate {
    fn read(lib: &ffi::ObsLibrary) -> Result<Self> {
        let v = views::settings(lib)?;
        let rate = Rate {
            base: [v.base_width, v.base_height],
            width: v.output_width,
            height: v.output_height,
            num: v.fps_num,
            den: v.fps_den,
        };
        if !rate.valid() {
            return Err(Error::State("Unsupported program rate.".into()));
        }
        Ok(rate)
    }

    fn valid(self) -> bool {
        self.base
            .into_iter()
            .chain([self.width, self.height])
            .all(|n| (16..=16384).contains(&n))
            && self.den != 0
            && self.num != 0
            && (1.0..=240.0).contains(&self.fps())
    }
    fn fps(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    // Use the exact rational rate on the entire timeline. Multiplying a
    // rounded frame length by an index eventually drifts at high frame rates.
    fn frame_at(self, ns: u64) -> u64 {
        let unit = u128::from(self.den.max(1)) * 1_000_000_000;
        ((u128::from(ns) * u128::from(self.num) + unit / 2) / unit).min(u64::MAX as u128) as u64
    }
    fn time_ns(self, frame: u64) -> u64 {
        let num = u128::from(self.num.max(1));
        ((u128::from(frame) * u128::from(self.den) * 1_000_000_000 + num / 2) / num)
            .min(u64::MAX as u128) as u64
    }
    fn step(self) -> u64 {
        self.time_ns(1)
    }
}

struct Job {
    id: Uuid,
    selected: Vec<Selected>,
    limit: u32,
    scratch: u8,
    count: usize,
    tracks: Vec<u8>,
    started: chrono::DateTime<Utc>,
    rate: Rate,
    files: Files,
}
struct Session {
    job: Job,
    views: Vec<Camera>,
    history: layout::History,
    since: Instant,
    next: Instant,
    recheck: Instant,
    stopping: bool,
}

fn observe_output(output: &mut Output) -> Result<()> {
    let observer = Observer::attach(output)?;
    output
        .watch
        .as_mut()
        .ok_or_else(|| Error::Native("The recorder did not attach its clock.".into()))?
        .clock = Some(observer);
    Ok(())
}
pub(super) fn output_samples(output: &Output) -> Samples {
    output
        .watch
        .as_ref()
        .and_then(|w| w.clock.as_ref())
        .map(Observer::read)
        .unwrap_or_default()
}

impl Session {
    fn start(b: &LibObsBackend, plan: pick::Plan, config: &RecordingConfig) -> Result<Self> {
        if b.output
            .as_ref()
            .is_none_or(|o| o.watch.as_ref().is_none_or(|w| w.clock.is_none()))
            || b.lib.optional.obs_get_video_frame_time.is_none()
            || b.lib.optional.obs_sceneitem_get_draw_transform.is_none()
            || b.lib.optional.obs_sceneitem_get_crop.is_none()
            || b.lib.optional.obs_sceneitem_get_order_position.is_none()
            || b.lib.optional.obs_sceneitem_visible.is_none()
            || config.output_path != plan.path
            || config.audio_tracks.first() != Some(&plan.scratch)
        {
            return Err(Error::State(
                "Separate video clocks are unavailable.".into(),
            ));
        }
        let mut rate = Rate::read(&b.lib)?;
        // The layout counts in dots of the main file, and that may be larger
        // than the program picture.
        if let Some(sharp) = b.output.as_ref().and_then(|o| o.sharp.as_ref()) {
            [rate.width, rate.height] = sharp.size;
        }
        b.ensure_module("obs-x264")?;
        let Some((_, approved)) = &b.features.recording_path else {
            return Err(Error::State("No master destination was reserved.".into()));
        };
        if &recording::authorized_parent(&plan.path)? != approved {
            return Err(Error::State("The recording directory changed.".into()));
        }
        let files = Files::create(&plan)?;
        let views: Vec<_> = plan
            .selected
            .iter()
            .filter(|s| s.role != Role::Graphic)
            .cloned()
            .map(Camera::new)
            .collect();
        let job = Job {
            id: plan.id,
            selected: plan.selected,
            limit: plan.width,
            scratch: plan.scratch,
            count: views.len(),
            tracks: config.audio_tracks.clone(),
            started: Utc::now(),
            rate,
            files,
        };
        let now = Instant::now();
        Ok(Self {
            job,
            views,
            history: Default::default(),
            since: now,
            next: now,
            recheck: now,
            stopping: false,
        })
    }
    fn stop_feed(&mut self, capture: Uuid, number: u8, at: u64) -> Result<()> {
        if self.job.id != capture || self.stopping {
            return Err(Error::State(
                "The selected take is no longer active.".into(),
            ));
        }
        let view = self
            .views
            .iter_mut()
            .find(|v| v.selected.number == number && v.verified.is_none() && v.problem.is_none())
            .ok_or_else(|| {
                Error::State("That separate feed has already stopped or is unavailable.".into())
            })?;
        view.lose(at, views::OPERATOR_STOP);
        Ok(())
    }
    fn request_stop(&mut self) {
        if self.stopping {
            return;
        }
        self.stopping = true;
        for view in &self.views {
            view.request_stop();
        }
    }
    fn finish(&mut self, samples: Samples) {
        self.request_stop();
        // One shared deadline for all angles, never N times the master's timeout.
        let deadline = Instant::now() + Duration::from_secs(3);
        for view in &mut self.views {
            view.finish(&self.job, deadline);
            if samples.valid() && view.samples.valid() {
                view.late =
                    view.samples.first > samples.first.saturating_add(self.job.rate.step() * 2);
            }
        }
    }
    fn summary(&self) -> Value {
        let views: Vec<_> = self.views.iter().map(Camera::status).collect();
        let missing = views.iter().filter(|v| v["issue"].is_string()).count();
        let late = views.iter().filter(|v| v["late"] == true).count();
        let recording = views
            .iter()
            .filter(|v| v["state"] == "recording" || v["state"] == "ready")
            .count();
        json!({"id":self.job.id,"active":!self.stopping,"feeds":views,"recording":recording,"count":self.job.count,
            "missing":missing,"late":late,"limited":self.history.truncated,
            "scratchBus":self.job.scratch,"issue":Value::Null,"retry":false})
    }
    fn tick(
        &mut self,
        b: &LibObsBackend,
        program: Option<&str>,
        scenes: &[SceneInfo],
        master: Samples,
    ) -> Duration {
        if self.stopping {
            return Duration::from_millis(100);
        }
        let now = Instant::now();
        if now < self.next {
            return self.next - now;
        }
        let rate = self.job.rate;
        let period = Duration::from_nanos((rate.step() / 2).clamp(4_000_000, 30_000_000));
        self.next = now + period;
        let at = views::frame(&b.lib);
        let scene = scenes.iter().find(|s| Some(s.id.as_str()) == program);
        self.history
            .sample(b, at, &self.job, scene, scenes, &self.views);
        let check = now >= self.recheck;
        if check {
            self.recheck = now + Duration::from_millis(200)
        }
        let mut booted = false;
        for view in &mut self.views {
            if check && view.problem.is_none() {
                if let Some(reason) = pick::departed(scenes, &view.selected) {
                    view.lose(at, reason);
                }
            }
            if view.pending() {
                if self.since.elapsed() >= Duration::from_secs(4) {
                    view.lose(at, "The input did not start in time.");
                } else if !booted {
                    match view.launch(b, &self.job) {
                        Ok(started) => booted = started,
                        Err(_) => {
                            booted = true;
                            view.lose(at, "Could not start this input or its encoder.");
                        }
                    }
                }
            }
            view.check(b, master, at, rate.step());
            view.reap(&self.job);
        }
        self.next
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1))
    }
}

impl LibObsBackend {
    // Enabling packet observation is opt-in. A missing optional callback still
    // leaves a working master, with an explicit separate-feeds warning below.
    pub(super) fn observe_isolated_master(&self, output: &mut Output, config: &RecordingConfig) {
        if self
            .isolation
            .borrow()
            .next
            .as_ref()
            .is_some_and(|p| p.path == config.output_path)
        {
            let _ = observe_output(output);
        }
    }
    pub(super) fn begin_isolated(&self, config: &RecordingConfig) {
        let mut state = self.isolation.borrow_mut();
        state.catalog = None;
        if state.retry.is_none() {
            state.last = None;
        }
        let Some(plan) = state.next.take() else {
            return;
        };
        let id = plan.id;
        match Session::start(self, plan, config) {
            Ok(session) => state.running = Some(session),
            Err(_) => {
                state.last = Some(json!({"id":id,"active":false,"feeds":[],"count":0,
                "issue":"Separate feeds could not start. Program is still recording.","retry":false}))
            }
        }
    }
    /// A referenced scene may own an off-program camera or clean background.
    /// Hold it through the last encoder drain, including a pending start.
    pub fn isolated_scene_in_use(&self, scene: &SceneInfo) -> bool {
        let state = self.isolation.borrow();
        let selected = state
            .running
            .as_ref()
            .map(|s| &s.job.selected)
            .or_else(|| state.next.as_ref().map(|s| &s.selected));
        selected.is_some_and(|rows| {
            crate::items_ref(&scene.items).any(|item| rows.iter().any(|r| r.id == item.source.id))
        })
    }
    /// End exactly one operator-approved private mix. Program and other angles
    /// keep recording and the feed's confirmed interval remains editable.
    pub fn stop_isolated_feed(&self, capture: Uuid, number: u8) -> Result<Value> {
        let mut state = self.isolation.borrow_mut();
        let session = state
            .running
            .as_mut()
            .ok_or_else(|| Error::State("There is no active separate recording.".into()))?;
        session.stop_feed(capture, number, views::frame(&self.lib))?;
        Ok(session.summary())
    }
    pub fn isolated_status(&self) -> Value {
        let state = self.isolation.borrow();
        state
            .running
            .as_ref()
            .map(Session::summary)
            .or_else(|| state.last.clone())
            .unwrap_or(Value::Null)
    }
    pub fn tick_isolated(&self, scenes: &[SceneInfo], program: Option<&str>) -> Option<Duration> {
        self.isolation.borrow().running.as_ref()?;
        if self.output.is_none() || self.recording_interruption().is_some() {
            self.end_isolated(Samples::default(), false);
            return None;
        }
        let master = self.output.as_ref().map(output_samples).unwrap_or_default();
        self.isolation
            .borrow_mut()
            .running
            .as_mut()
            .map(|session| session.tick(self, program, scenes, master))
    }
    pub(super) fn request_isolated_stop(&self) {
        if let Some(s) = self.isolation.borrow_mut().running.as_mut() {
            s.request_stop()
        }
    }
    pub(super) fn end_isolated(&self, samples: Samples, success: bool) {
        let mut state = self.isolation.borrow_mut();
        let Some(mut session) = state.running.take() else {
            return;
        };
        session.finish(samples);
        let mut status = session.summary();
        if success {
            let history = std::mem::take(&mut session.history);
            match journal::Receipt::build(&session.job, samples, history, &session.views) {
                Ok(doc) => {
                    if session.job.files.save(&doc).is_err() {
                        status["issue"] =
                            json!("The separate layout was not saved. Check disk space and retry.");
                        status["retry"] = json!(true);
                        state.retry = Some((session.job.files, doc));
                    }
                }
                Err(_) => {
                    status["issue"]=json!("The program was recorded. Separate timing was not confirmed. Keep the original files for manual editing.");
                }
            }
        } else {
            status["issue"] =
                json!("The program stopped unexpectedly. Separate files were kept for recovery.");
        }
        state.last = Some(status);
    }
    pub fn retry_isolated_journal(&self, id: Uuid) -> Result<Value> {
        let mut state = self.isolation.borrow_mut();
        let (files, doc) = state
            .retry
            .as_ref()
            .filter(|(_, v)| v.id == id)
            .ok_or_else(|| Error::State("No separate layout is awaiting save.".into()))?;
        files.save(doc)?;
        state.retry = None;
        if let Some(v) = state.last.as_mut().filter(|v| v["id"] == id.to_string()) {
            v["issue"] = Value::Null;
            v["retry"] = json!(false);
        }
        Ok(json!({"id":id,"saved":true}))
    }
}

pub fn isolated_session(directory: &Path, id: Uuid, gate: RecordingGate) -> Result<Value> {
    let gate = gate.in_directory(directory.to_owned());
    let Some((files, doc)) = Files::read(directory, id, &gate)? else {
        return Ok(Value::Null);
    };
    doc.export(&files).map_err(|e| match e {
        Error::Take(_) => e,
        _ => recover::take(recover::HISTORY),
    })
}
