//! Timed scene-item animation. Runs on the existing OBS owner thread.
//!
//! The controller retains authored transforms. Only the active backend sees
//! a temporary pose, so a save, autosave or collaboration snapshot cannot
//! bake a transient frame into the user's project. An intervening native
//! edit wins. All IDs and their expected transforms are checked at start.
use crate::{
    BoundsType, Error, ObsController, Result, SceneItem, SourceKind, StudioBackend, TransformSpec,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_millis(100);
const MAX_TRACKS: usize = 128;
const MAX_KEYS: usize = 4096;
const STALE: &str = "The scene changed. Review the affected layers before playing again.";
const ON_AIR: &str = "An output is active. Review the animation and use Play on output.";
const OUTPUT_CHANGED: &str = "Output or Program changed. Motion stopped.";
const RESTORE_FAILED: &str = "A layer could not be restored. Check its position in Scenes.";

fn invalid(s: &str) -> Error {
    Error::Invalid(s.into())
}
fn changed() -> Error {
    Error::State(STALE.into())
}
fn fps_default() -> u32 {
    30
}

#[derive(Deserialize, Debug, Copy, Clone, Default)]
#[serde(rename_all = "snake_case")]
enum Ease {
    Linear,
    #[default]
    Smooth,
    In,
    Out,
    Hold,
}
impl Ease {
    fn sample(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3. - 2. * t),
            Self::In => t * t * t,
            Self::Out => 1. - (1. - t).powi(3),
            Self::Hold => 0.,
        }
    }
}
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Key {
    frame: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rotation: f32,
    visible: bool,
    #[serde(default)]
    ease: Ease,
}
impl Key {
    fn validate(&self, end: u32) -> Result<()> {
        if self.frame > end
            || !(-65536.0..=65536.).contains(&self.x)
            || !(-65536.0..=65536.).contains(&self.y)
            || !(1.0..=32768.).contains(&self.w)
            || !(1.0..=32768.).contains(&self.h)
            || !(-3600.0..=3600.).contains(&self.rotation)
        {
            return Err(invalid(
                "Use finite, on-timeline keys with a positive size.",
            ));
        }
        Ok(())
    }
    fn lerp(self, b: Self, frame: u32) -> Self {
        if self.frame == frame {
            return self;
        }
        let t = self
            .ease
            .sample((frame - self.frame) as f32 / (b.frame - self.frame) as f32);
        let mix = |u: f32, v: f32| u + (v - u) * t;
        Self {
            frame,
            x: mix(self.x, b.x),
            y: mix(self.y, b.y),
            w: mix(self.w, b.w),
            h: mix(self.h, b.h),
            rotation: mix(self.rotation, b.rotation),
            visible: self.visible,
            ease: self.ease,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    id: String,
    source: String,
    expected: TransformSpec,
    keys: Vec<Key>,
    // Normalized OBS item alignment. Needed for imported scenes and flips.
    origin: [f32; 2],
    #[serde(default)]
    stretch: bool,
}
impl Track {
    fn sample(&self, frame: u32) -> Key {
        let n = self.keys.partition_point(|k| k.frame <= frame);
        if n == 0 {
            return self.keys[0];
        }
        let first = self.keys[n - 1];
        if n == self.keys.len() {
            return first;
        }
        first.lerp(self.keys[n], frame)
    }
    fn pose(&self, frame: u32) -> TransformSpec {
        let k = self.sample(frame);
        let mut t = self.expected.clone();
        t.pos = [k.x + k.w * self.origin[0], k.y + k.h * self.origin[1]];
        t.rot = k.rotation;
        t.bounds = [k.w, k.h];
        if self.stretch {
            t.bounds_type = BoundsType::Stretch;
        } else if t.bounds_type == BoundsType::None {
            t.bounds_type = BoundsType::ScaleInner;
        }
        t.scale = t.scale.map(f32::signum);
        t.visible = k.visible;
        t
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sequence {
    scene: String,
    #[serde(default = "fps_default")]
    fps: u32,
    end: u32,
    tracks: Vec<Track>,
    #[serde(default)]
    hold: bool,
    #[serde(default)]
    repeat: bool,
}
#[derive(Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
enum Action {
    Play,
    Cue,
    Seek,
    Pause,
    Status,
    Stop,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: Action,
    #[serde(default)]
    session: String,
    #[serde(default)]
    sequence: Option<Sequence>,
    #[serde(default)]
    frame: u32,
    #[serde(default)]
    approved: bool,
    #[serde(default)]
    program: Option<String>,
}
#[derive(Clone, Copy, Default)]
struct Stats {
    samples: u64,
    writes: u64,
    skipped: u64,
    peak_us: u64,
}
struct ActiveTrack {
    index: usize,
    alignment: Option<u32>,
    last: Option<TransformSpec>,
}
struct Run {
    id: String,
    sequence: Sequence,
    scene_index: usize,
    layers: Vec<ActiveTrack>,
    program: Option<String>,
    output: u8,
    started: Instant,
    playing: bool,
    initial_frame: u32,
    frame: u32,
    absolute: u64,
    stats: Stats,
}
#[derive(Default)]
pub struct Player {
    active: Option<Run>,
    last: Option<Value>,
}

fn outputs<B: StudioBackend>(controller: &ObsController<B>) -> u8 {
    let f = &controller.features;
    u8::from(controller.recording_active())
        | (u8::from(f.streaming) << 1)
        | (u8::from(f.virtual_cam) << 2)
        | (u8::from(f.replay_active) << 3)
}
fn visual(i: &SceneItem) -> bool {
    i.children.is_empty()
        && !matches!(
            i.source.kind,
            SourceKind::AudioInput | SourceKind::AudioOutput | SourceKind::ApplicationAudio
        )
        && !matches!(
            i.source.kind.obs_id(),
            "group"
                | "wasapi_input_capture"
                | "wasapi_output_capture"
                | "wasapi_process_output_capture"
        )
}
impl Run {
    fn prepare<B: StudioBackend>(
        c: &ObsController<B>,
        mut req: Request,
        now: Instant,
    ) -> Result<Self> {
        let output = outputs(c);
        if output != 0
            && (!req.approved
                || req.action != Action::Play
                || req.program.as_deref() != c.program_id())
        {
            return Err(Error::State(ON_AIR.into()));
        }
        if req.approved && output == 0 {
            return Err(Error::State(OUTPUT_CHANGED.into()));
        }
        let seq = req
            .sequence
            .take()
            .ok_or_else(|| invalid("Choose a scene animation."))?;
        if req.session.is_empty()
            || req.session.len() > 64
            || !req
                .session
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err(invalid("Start a new motion session."));
        }
        if !(1..=120).contains(&seq.fps)
            || seq.end == 0
            || seq.end > 600 * seq.fps
            || req.frame > seq.end
        {
            return Err(invalid(
                "Choose a frame rate of 1–120 fps and a duration up to 10 minutes.",
            ));
        }
        if seq.tracks.is_empty()
            || seq.tracks.len() > MAX_TRACKS
            || seq.tracks.iter().map(|v| v.keys.len()).sum::<usize>() > MAX_KEYS
        {
            return Err(invalid(
                "Use up to 128 layers and 4,096 keyframes per animation.",
            ));
        }
        let scene_index = c
            .scenes
            .iter()
            .position(|s| s.id == seq.scene)
            .ok_or_else(changed)?;
        let items = &c.scenes[scene_index].items;
        let mut layers = Vec::with_capacity(seq.tracks.len());
        let mut found = BTreeSet::new();
        for track in &seq.tracks {
            let index = items
                .iter()
                .position(|i| i.id == track.id && i.source.id == track.source)
                .ok_or_else(changed)?;
            let item = &items[index];
            let meta = c.features.item_state.get(&item.id);
            if !visual(item) || meta.is_some_and(|v| v.locked == Some(true)) || !found.insert(index)
            {
                return Err(invalid("Choose distinct, unlocked visual layers."));
            }
            if item.transform != track.expected {
                return Err(changed());
            }
            if track.keys.is_empty()
                || track
                    .keys
                    .windows(2)
                    .any(|pair| pair[0].frame >= pair[1].frame)
            {
                return Err(invalid(
                    "Place keys in chronological order, one per frame per layer.",
                ));
            }
            if track
                .origin
                .iter()
                .any(|x| *x != 0. && *x != 0.5 && *x != 1.)
            {
                return Err(invalid("Check the layer's alignment."));
            }
            for k in &track.keys {
                k.validate(seq.end)?;
            }
            layers.push(ActiveTrack {
                index,
                alignment: meta.and_then(|v| v.alignment),
                last: None,
            });
        }
        Ok(Self {
            id: req.session,
            sequence: seq,
            scene_index,
            layers,
            program: c.active_scene.clone(),
            output,
            started: now,
            playing: req.action == Action::Play,
            initial_frame: req.frame,
            frame: req.frame,
            absolute: req.frame.into(),
            stats: Stats::default(),
        })
    }
    fn check<B: StudioBackend>(&self, c: &ObsController<B>) -> Result<()> {
        if outputs(c) != self.output || self.program != c.active_scene {
            return Err(Error::State(OUTPUT_CHANGED.into()));
        }
        let s = c
            .scenes
            .get(self.scene_index)
            .filter(|s| s.id == self.sequence.scene)
            .ok_or_else(changed)?;
        for (track, state) in self.sequence.tracks.iter().zip(&self.layers) {
            let item = s.items.get(state.index).ok_or_else(changed)?;
            let meta = c.features.item_state.get(&track.id);
            if item.id != track.id
                || item.source.id != track.source
                || item.transform != track.expected
                || !visual(item)
                || meta.is_some_and(|m| m.locked == Some(true))
                || meta.and_then(|v| v.alignment) != state.alignment
            {
                return Err(changed());
            }
        }
        Ok(())
    }
    fn frame<B: StudioBackend>(&mut self, c: &mut ObsController<B>, frame: u32) -> Result<()> {
        let started = Instant::now();
        // No settings dictionaries, graph copies, file access or WebView IPC in
        // the render path. Interpolation is logarithmic in keys per track.
        for (track, state) in self.sequence.tracks.iter().zip(&mut self.layers) {
            let next = track.pose(frame);
            if state.last.as_ref() == Some(&next) {
                continue;
            }
            state.last = Some(next.clone());
            c.backend.set_transform(&track.id, &next)?;
            self.stats.writes += 1;
        }
        self.frame = frame;
        self.stats.samples += 1;
        self.stats.peak_us = self.stats.peak_us.max(started.elapsed().as_micros() as u64);
        Ok(())
    }
    fn restore<B: StudioBackend>(&mut self, c: &mut ObsController<B>) -> Result<()> {
        let Some(s) = c.scenes.iter().find(|s| s.id == self.sequence.scene) else {
            return Ok(());
        };
        let mut failed = false;
        for (track, state) in self.sequence.tracks.iter().zip(&self.layers) {
            if state.last.is_none() {
                continue;
            }
            let Some(item) = s
                .items
                .iter()
                .find(|i| i.id == track.id && i.source.id == track.source)
            else {
                continue;
            };
            // Never restore stale authored values over a newer drag or lock.
            if c.backend.set_transform(&item.id, &item.transform).is_err() {
                failed = true;
            }
        }
        if failed {
            return Err(Error::State(RESTORE_FAILED.into()));
        }
        Ok(())
    }
    fn report(&self, active: bool, issue: Option<&str>) -> Value {
        json!({"active":active,"session":self.id,"scene":self.sequence.scene,"playing":active&&self.playing,
    "frame":self.frame,"end":self.sequence.end,"fps":self.sequence.fps,"output":self.output!=0,
    "samples":self.stats.samples,"skipped":self.stats.skipped,"writes":self.stats.writes,
    "peakUs":self.stats.peak_us,"issue":issue})
    }

    fn advance<B: StudioBackend>(
        &mut self,
        c: &mut ObsController<B>,
        now: Instant,
    ) -> Result<Option<Duration>> {
        self.check(c)?;
        if !self.playing {
            return Ok(Some(IDLE));
        }
        let elapsed = now.saturating_duration_since(self.started);
        let fps = self.sequence.fps as u128;
        let ticks = elapsed.as_nanos() * fps / 1_000_000_000;
        let absolute = self.initial_frame as u64 + ticks as u64;
        let end = self.sequence.end as u64;
        let frame = if self.sequence.repeat {
            absolute % (end + 1)
        } else {
            absolute.min(end)
        };
        let delta = if self.sequence.repeat {
            absolute
        } else {
            frame
        }
        .saturating_sub(self.absolute);
        if delta != 0 {
            self.stats.skipped += delta - 1;
            self.frame(c, frame as u32)?;
            self.absolute = absolute;
        }
        if !self.sequence.repeat && absolute >= end {
            if self.sequence.hold {
                self.playing = false;
                return Ok(Some(IDLE));
            }
            if absolute > end {
                return Ok(None);
            }
        }
        let next = ((ticks + 1) * 1_000_000_000).div_ceil(fps);
        let nanos = next.saturating_sub(elapsed.as_nanos());
        Ok(Some(Duration::from_nanos(nanos as u64).min(IDLE)))
    }
}
impl Player {
    fn finish<B: StudioBackend>(
        &mut self,
        c: &mut ObsController<B>,
        reason: Option<&str>,
    ) -> Result<()> {
        if let Some(mut run) = self.active.take() {
            let restored = run.restore(c);
            self.last = Some(run.report(
                false,
                if restored.is_err() {
                    Some(RESTORE_FAILED)
                } else {
                    reason
                },
            ));
            restored?;
        }
        Ok(())
    }
    fn status(&self) -> Value {
        self.active
            .as_ref()
            .map(|r| r.report(true, None))
            .or_else(|| self.last.clone())
            .unwrap_or_else(|| json!({"active":false,"playing":false,"frame":0}))
    }
    /// Owner-loop delay. Time is measured from a fixed origin so delayed
    /// service drops missed frames rather than stretching a performance.
    pub fn tick<B: StudioBackend>(&mut self, c: &mut ObsController<B>) -> Duration {
        if self.active.is_none() {
            return IDLE;
        }
        let now = Instant::now();
        let wait = self.advance(c, now);
        wait.saturating_sub(now.elapsed())
            .max(Duration::from_micros(150))
    }
    fn advance<B: StudioBackend>(&mut self, c: &mut ObsController<B>, now: Instant) -> Duration {
        let Some(run) = self.active.as_mut() else {
            return IDLE;
        };
        match run.advance(c, now) {
            Ok(Some(next)) => return next,
            Ok(None) => {
                let _ = self.finish(c, None);
            }
            Err(e) => {
                let _ = self.finish(c, Some(&e.to_string()));
            }
        }
        IDLE
    }
    pub fn request<B: StudioBackend>(
        &mut self,
        c: &mut ObsController<B>,
        args: Value,
    ) -> Result<Value> {
        let req: Request = serde_json::from_value(args)
            .map_err(|_| invalid("Check the structured motion settings."))?;
        self.control(c, req, Instant::now())
    }
    fn control<B: StudioBackend>(
        &mut self,
        c: &mut ObsController<B>,
        req: Request,
        now: Instant,
    ) -> Result<Value> {
        self.advance(c, now);
        if req.action == Action::Status {
            return Ok(self.status());
        }
        if self.active.as_ref().is_some_and(|r| r.id != req.session) {
            return Err(Error::State(
                "Another motion preview is already active.".into(),
            ));
        }
        match req.action {
            Action::Play | Action::Cue => {
                let mut run = Run::prepare(c, req, now)?;
                // Dragging a key may replace the cue many times. Retain the
                // applied poses when all validated targets still match, so
                // a renderer never sees the original layout between samples.
                if let Some(old) = self.active.as_ref().filter(|old| {
                    old.scene_index == run.scene_index
                        && old.sequence.scene == run.sequence.scene
                        && old.layers.len() == run.layers.len()
                        && old
                            .layers
                            .iter()
                            .zip(&run.layers)
                            .all(|(a, b)| a.index == b.index)
                }) {
                    // advance() already checked the old targets against the
                    // model. prepare() checked the same model for the new cue.
                    for (old, next) in old.layers.iter().zip(&mut run.layers) {
                        next.last.clone_from(&old.last);
                    }
                } else {
                    self.finish(c, None)?;
                }
                self.active = Some(run);
                let run = self.active.as_mut().unwrap();
                if let Err(e) = run.frame(c, run.frame) {
                    self.finish(c, Some(&e.to_string()))?;
                    return Err(e);
                }
            }
            Action::Seek | Action::Pause => {
                let run = self.active.as_mut().ok_or_else(changed)?;
                if req.action == Action::Seek {
                    if run.output != 0 {
                        return Err(Error::State(ON_AIR.into()));
                    }
                    if req.frame > run.sequence.end {
                        return Err(invalid("Choose a frame inside the animation."));
                    }
                    if let Err(e) = run.frame(c, req.frame) {
                        self.finish(c, Some(&e.to_string()))?;
                        return Err(e);
                    }
                }
                run.playing = false;
            }
            Action::Stop => self.finish(c, None)?,
            Action::Status => (),
        }
        Ok(self.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MockBackend, SceneItemState};
    type Controller = ObsController<MockBackend>;
    fn fixture() -> Controller {
        let mut c = Controller::new(MockBackend::default());
        let s = c.create_scene("Studio").unwrap();
        for name in ["Title", "Model"] {
            c.add_source(
                &s.id,
                name,
                SourceKind::Color,
                json!({"width":64,"height":64}),
            )
            .unwrap();
        }
        c
    }
    fn key(frame: u32, x: f32) -> Value {
        json!({"frame":frame,"x":x,"y":0,"w":125,"h":100,"rotation":x,"visible":frame<30,"ease":"linear"})
    }
    fn plan(c: &Controller) -> Value {
        let scene = &c.scenes[0];
        let tracks=scene.items.iter().map(|i|json!({
      "id":i.id,"source":i.source.id,"expected":i.transform,"origin":[0,0],"keys":[key(0,0.),key(30,60.)]
   })).collect::<Vec<_>>();
        json!({"action":"play","session":"a","sequence":{"scene":scene.id,"fps":30,"end":30,"tracks":tracks}})
    }
    fn start(p: &mut Player, c: &mut Controller, v: Value, now: Instant) -> Result<Value> {
        p.control(c, serde_json::from_value(v).unwrap(), now)
    }
    fn pose(c: &Controller, n: usize) -> TransformSpec {
        let scene = &c.scenes[0];
        let id = &scene.items[n].id;
        c.backend
            .scenes
            .values()
            .flat_map(|s| &s.items)
            .find(|i| i.id == *id)
            .unwrap()
            .transform
            .clone()
    }
    #[test]
    fn a_single_clock_moves_all_layers_without_changing_the_authored_scene() {
        let mut c = fixture();
        let mut p = Player::default();
        let v = plan(&c);
        let original = c.scenes.clone();
        let now = Instant::now();
        start(&mut p, &mut c, v, now).unwrap();
        for k in 1..31 {
            p.advance(
                &mut c,
                now + Duration::from_nanos((k * 1_000_000_000_u64).div_ceil(30)),
            );
            for j in 0..2 {
                let t = pose(&c, j);
                assert!((t.pos[0] - 2. * k as f32).abs() < 0.0001);
                assert_eq!(t.rot, t.pos[0]);
                assert_eq!(t.visible, k != 30);
            }
        }
        assert_eq!(json!(c.scenes), json!(original));
        p.advance(&mut c, now + Duration::from_millis(1040));
        let status = p.status();
        assert_eq!(status["skipped"], 0);
        assert_eq!(status["samples"], 31);
        assert_eq!(status["writes"], 62);
        assert_eq!(status["active"], false);
        assert_eq!(pose(&c, 0), original[0].items[0].transform);
    }
    #[test]
    fn full_capacity_holds_skip_redundant_backend_updates() {
        let mut c = fixture();
        let sid = c.scenes[0].id.clone();
        for n in 2..MAX_TRACKS {
            c.add_source(
                &sid,
                &format!("Graphic {n}"),
                SourceKind::Color,
                json!({"width":64,"height":64}),
            )
            .unwrap();
        }
        let mut v = plan(&c);
        v["sequence"]["end"] = json!(124);
        let keys = (0..32)
            .map(|n| {
                let mut k = key(n * 4, n as f32 * 3.);
                k["ease"] = json!("hold");
                k
            })
            .collect::<Vec<_>>();
        for track in v["sequence"]["tracks"].as_array_mut().unwrap() {
            track["keys"] = json!(keys);
        }
        let mut p = Player::default();
        let now = Instant::now();
        // Exceeding the cap by a single valid key refuses the entire plan.
        let track = &mut v["sequence"]["tracks"][0]["keys"];
        track.as_array_mut().unwrap().push(key(125, 2.));
        v["sequence"]["end"] = json!(125);
        assert!(start(&mut p, &mut c, v.clone(), now).is_err());
        assert!(p.active.is_none());
        v["sequence"]["tracks"][0]["keys"]
            .as_array_mut()
            .unwrap()
            .pop();
        start(&mut p, &mut c, v, now).unwrap();
        for frame in 1..=124_u64 {
            p.advance(
                &mut c,
                now + Duration::from_nanos((frame * 1_000_000_000).div_ceil(30)),
            );
        }
        let status = p.status();
        assert_eq!(status["samples"], 125);
        assert_eq!(status["skipped"], 0);
        assert_eq!(status["writes"], MAX_KEYS);
        assert_eq!(pose(&c, MAX_TRACKS - 1).pos[0], 93.);
        p.advance(&mut c, now + Duration::from_secs(5));
        assert_eq!(
            pose(&c, MAX_TRACKS - 1),
            c.scenes[0].items[MAX_TRACKS - 1].transform
        );
    }
    #[test]
    fn replacing_a_cue_keeps_applied_poses_until_stop() {
        let mut c = fixture();
        let mut p = Player::default();
        let mut v = plan(&c);
        v["action"] = json!("cue");
        v["frame"] = json!(15);
        let now = Instant::now();
        start(&mut p, &mut c, v.clone(), now).unwrap();
        let before = c.backend.operations.len();
        assert_eq!(pose(&c, 0).pos[0], 30.);
        let same = start(&mut p, &mut c, v.clone(), now).unwrap();
        assert_eq!(same["writes"], 0);
        assert_eq!(c.backend.operations.len(), before);
        v["sequence"]["tracks"][1]["keys"][1]["x"] = json!(200);
        let moved = start(&mut p, &mut c, v, now).unwrap();
        assert_eq!(moved["writes"], 1);
        assert_eq!(pose(&c, 0).pos[0], 30.);
        assert_eq!(pose(&c, 1).pos[0], 100.);
        p.request(&mut c, json!({"action":"stop","session":"a"}))
            .unwrap();
        for n in 0..2 {
            assert_eq!(pose(&c, n), c.scenes[0].items[n].transform);
        }
    }
    #[test]
    fn delayed_ticks_catch_up_and_operator_changes_win() {
        let mut c = fixture();
        let mut p = Player::default();
        let v = plan(&c);
        let now = Instant::now();
        start(&mut p, &mut c, v, now).unwrap();
        p.advance(&mut c, now + Duration::from_millis(507));
        assert_eq!(pose(&c, 0).pos[0], 30.);
        assert_eq!(p.status()["skipped"], 14);
        let mut t = c.scenes[0].items[1].transform.clone();
        t.pos = [415., 8.];
        let id = c.scenes[0].items[1].id.clone();
        c.set_transform(&id, t.clone()).unwrap();
        p.advance(&mut c, now + Duration::from_millis(550));
        assert!(p.status()["issue"].is_string());
        assert_eq!(pose(&c, 1), t);
        assert_eq!(pose(&c, 0), c.scenes[0].items[0].transform);
    }
    #[test]
    fn live_requires_approval_and_stops_on_output_changes() {
        let mut c = fixture();
        let mut p = Player::default();
        let now = Instant::now();
        let mut v = plan(&c);
        start(&mut p, &mut c, v.clone(), now).unwrap();
        c.features.streaming = true;
        p.advance(&mut c, now + Duration::from_millis(40));
        assert!(p.active.is_none());
        assert!(start(&mut p, &mut c, v.clone(), now).is_err());
        v["approved"] = json!(true);
        v["program"] = json!("stale");
        assert!(start(&mut p, &mut c, v.clone(), now).is_err());
        v["program"] = json!(c.active_scene);
        start(&mut p, &mut c, v, now).unwrap();
        assert!(p
            .request(&mut c, json!({"action":"seek","frame":15,"session":"a"}))
            .is_err());
        c.features.streaming = false;
        p.advance(&mut c, now + Duration::from_millis(400));
        assert!(p.active.is_none());
        assert_eq!(pose(&c, 0), c.scenes[0].items[0].transform);
    }
    #[test]
    fn reject_stale_locked_unknown_and_duplicate_tracks_before_writing() {
        let mut c = fixture();
        let mut p = Player::default();
        let v = plan(&c);
        let before = c.backend.operations.len();
        for mode in 0..5 {
            let mut u = v.clone();
            let tracks = &mut u["sequence"]["tracks"];
            match mode {
                0 => tracks[0]["expected"]["pos"] = json!([12, 5]),
                1 => tracks[1]["source"] = json!("wrong"),
                2 => tracks[1] = tracks[0].clone(),
                3 => tracks[0]["keys"][1]["frame"] = json!(0),
                _ => tracks[0]["keys"][1]["w"] = json!(-1),
            }
            assert!(p.request(&mut c, u).is_err());
        }
        assert_eq!(c.backend.operations.len(), before);
        let s = &c.scenes[0];
        let key = (s.id.clone(), s.items[1].id.clone());
        c.set_scene_item_state(
            &key.0,
            &key.1,
            SceneItemState {
                locked: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(p.request(&mut c, v).is_err());
    }
    #[test]
    fn seek_pause_loop_writes_and_hold_curve() {
        let mut c = fixture();
        let mut p = Player::default();
        let now = Instant::now();
        let mut v = plan(&c);
        v["sequence"]["repeat"] = json!(true);
        v["sequence"]["tracks"][0]["keys"][0]["ease"] = json!("hold");
        start(&mut p, &mut c, v, now).unwrap();
        p.advance(&mut c, now + Duration::from_millis(1334));
        assert_eq!(p.status()["frame"], 9);
        assert_eq!(pose(&c, 0).pos[0], 0.);
        assert_eq!(p.status()["writes"], 3);
        let seek = json!({"action":"seek","session":"a","frame":30});
        let t = now + Duration::from_millis(1350);
        start(&mut p, &mut c, seek, t).unwrap();
        p.advance(&mut c, t + Duration::from_secs(1));
        assert_eq!(pose(&c, 0).pos[0], 60.);
        assert!(!pose(&c, 0).visible);
        assert!(p
            .request(&mut c, json!({"action":"stop","session":"wrong"}))
            .is_err());
        p.request(&mut c, json!({"action":"stop","session":"a"}))
            .unwrap();
        assert_eq!(pose(&c, 0), c.scenes[0].items[0].transform);
    }
}
