//! A camera that was shown stays ready while the person works live.
//!
//! A webcam sleeps when its last scene is hidden and needs up to seconds to
//! open again. While Record & live is open in a visible window, and while
//! anything is recorded, streamed or replayed, a webcam that has been on air or
//! in Preview stays open when its scene is hidden. So the second change to it
//! shows it at once. Ten seconds after that the lights go out.
//!
//! Nothing here ever opens a camera that isn't shown. Only a camera that has
//! its picture at this moment is kept, so no light comes on by itself.
//!
//! A kept camera can be in the way of the next one: a full USB bus. When one on
//! air stays without a picture beside kept ones, they are let go and it gets one
//! more try. From then on its scenes get the PC for themselves, as without any
//! of this. Phones are not touched. They keep their connection on their own
//! unless the project says otherwise, and then that is to save their battery.
use super::*;
use obs_bridge::AwakeCamera;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// The page says that it is live with every picture it asks for.
const LINGER: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(250);
/// Left without a picture after this long, a camera may have met a full bus.
const SLOW: Duration = Duration::from_secs(2);
/// The kept ones are let go when one on air has no picture for so long.
const PATIENCE: Duration = Duration::from_secs(4);
/// Time for them to close, before the one more try.
const CLOSES: Duration = Duration::from_secs(1);
/// Without a picture after this long, a camera doesn't open now.
const OPENS: Duration = Duration::from_secs(8);

/// On unless the person switched it off.
pub(super) fn wanted(settings: &Value) -> bool {
    settings["camerasReady"] != false
}

/// One webcam of the project that is on and connected.
#[derive(Clone, Debug)]
struct Camera {
    key: AwakeCamera,
    scenes: Vec<String>,
    /// On air or in Preview now.
    shown: bool,
    picture: bool,
    /// False when its device is also used by another source, or when it never
    /// sleeps anyway.
    can_hold: bool,
}

#[derive(Default, Debug, PartialEq)]
struct Plan {
    hold: Vec<AwakeCamera>,
    make_way: Vec<String>,
    again: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Waits,
    /// The kept ones were let go.
    Room(Instant),
    /// It got its one more try.
    Tried(Instant),
}
/// A camera that is shown and has no picture yet.
struct Dark {
    since: Instant,
    /// A hidden camera was kept open meanwhile.
    beside: bool,
    step: Step,
}

#[derive(Default)]
pub(super) struct Awake {
    on: bool,
    seen: Option<Instant>,
    looked: Option<Instant>,
    known: BTreeSet<AwakeCamera>,
    dark: BTreeMap<AwakeCamera, Dark>,
    /// Left before it was clear why it had no picture: its next showing gets
    /// the PC for itself.
    suspect: BTreeSet<AwakeCamera>,
    /// Had its picture only after the kept ones were let go.
    alone: BTreeSet<AwakeCamera>,
    /// No picture even then, so nothing has to make way for it.
    dead: BTreeSet<AwakeCamera>,
}
impl Awake {
    fn switch(&mut self, on: bool) {
        if self.on != on {
            *self = Self { on, seen: self.seen, ..Default::default() };
        }
    }
    fn live(&self, now: Instant, running: bool) -> bool {
        self.on
            && (running
                || self.seen.is_some_and(|at| now.saturating_duration_since(at) < LINGER))
    }
    /// What to keep open from now on. `held` is what the engine keeps at this
    /// moment: it lets go by itself when a source is removed, when another
    /// project opens, and before a scene that needs the PC for itself.
    fn plan(&mut self, now: Instant, held: &[String], cameras: &[Camera]) -> Plan {
        let since = |at: Instant| now.saturating_duration_since(at);
        let is_held = |c: &Camera| held.contains(&c.key.source);
        let known = cameras.iter().map(|c| c.key.clone()).collect();
        if self.known != known {
            self.known = known;
            self.suspect.clear();
            self.alone.clear();
            self.dead.clear();
        }
        self.dark.retain(|k, _| cameras.iter().any(|c| c.key == *k));
        let beside = cameras.iter().any(|c| is_held(c) && !c.shown);
        let mut room = false;
        let mut again = vec![];
        for c in cameras {
            let key = &c.key;
            if c.picture {
                let tried = self.dark.remove(key).is_some_and(|d| matches!(d.step, Step::Tried(_)));
                self.suspect.remove(key);
                if !self.dead.remove(key) && tried {
                    self.alone.insert(key.clone());
                }
            } else if c.shown {
                let start = Dark { since: now, beside, step: Step::Waits };
                let dark = self.dark.entry(key.clone()).or_insert(start);
                dark.beside |= beside;
                let expected = self.alone.contains(key) || self.suspect.contains(key);
                match dark.step {
                    _ if self.dead.contains(key) => {}
                    Step::Waits if beside && (expected || since(dark.since) >= PATIENCE) => {
                        dark.step = Step::Room(now);
                        room = true;
                    }
                    Step::Room(at) if since(at) >= CLOSES => {
                        dark.step = Step::Tried(now);
                        again.push(key.source.clone());
                    }
                    Step::Tried(at) if since(at) >= OPENS => {
                        self.dead.insert(key.clone());
                    }
                    Step::Waits if !dark.beside && since(dark.since) >= OPENS => {
                        self.dead.insert(key.clone());
                    }
                    _ => {}
                }
                if self.dead.contains(key) {
                    self.suspect.remove(key);
                    self.alone.remove(key);
                }
            } else if let Some(dark) = self.dark.remove(key) {
                let unclear = dark.step != Step::Waits || dark.beside && since(dark.since) >= SLOW;
                if unclear && !self.dead.contains(key) {
                    self.suspect.insert(key.clone());
                } else {
                    self.suspect.remove(key);
                }
            }
        }
        // Only what runs already: shown now, or kept since it was.
        let keep = |c: &&Camera| {
            c.picture
                && c.can_hold
                && (c.shown || is_held(c) && !room)
                && !self.alone.contains(&c.key)
        };
        let needs_room = |c: &&Camera| self.alone.contains(&c.key) || self.suspect.contains(&c.key);
        let make_way: BTreeSet<_> =
            cameras.iter().filter(needs_room).flat_map(|c| c.scenes.clone()).collect();
        Plan {
            hold: cameras.iter().filter(keep).map(|c| c.key.clone()).collect(),
            make_way: make_way.into_iter().collect(),
            again,
        }
    }
}

/// Every item that a scene shows, through groups and scenes inside scenes.
fn shown<'a>(all: &'a [SceneInfo], scene: &'a SceneInfo) -> Vec<&'a SceneItem> {
    fn walk<'a>(
        all: &'a [SceneInfo],
        items: &'a [SceneItem],
        seen: &mut Vec<&'a str>,
        out: &mut Vec<&'a SceneItem>,
    ) {
        for item in items.iter().filter(|i| i.transform.visible) {
            out.push(item);
            walk(all, &item.children, seen, out);
            if item.source.kind.obs_id() == "scene" {
                let inner = all
                    .iter()
                    .find(|s| s.id == item.source.id || s.name == item.source.name);
                if let Some(s) = inner.filter(|s| !seen.contains(&s.id.as_str())) {
                    seen.push(&s.id);
                    walk(all, &s.items, seen, out);
                }
            }
        }
    }
    let mut out = vec![];
    walk(all, &scene.items, &mut vec![&scene.id], &mut out);
    out
}
fn every<'a>(items: &'a [SceneItem], out: &mut Vec<&'a SceneItem>) {
    for item in items {
        out.push(item);
        every(&item.children, out);
    }
}

/// The webcams that can matter. Off, held since startup, not plugged in, or
/// hidden everywhere: not here, so nothing keeps them open.
fn cameras(
    scenes: &[SceneInfo],
    on: &[&str],
    listed: &Value,
    picture: impl Fn(&str) -> bool,
) -> Vec<Camera> {
    let key = |item: &SceneItem| {
        let settings = &item.source.settings;
        let on = item.source.kind == SourceKind::CameraDshow
            && camera_hold::is_on("dshow_input", settings)
            && settings[camera_hold::HELD] != true;
        let device = settings["video_device_id"].as_str().filter(|d| on && !d.is_empty())?;
        let known = listed.as_array();
        known
            .is_none_or(|l| l.iter().any(|c| c["device_id"] == device))
            .then(|| AwakeCamera { source: item.source.id.clone(), device: device.into() })
    };
    let mut items = vec![];
    for scene in scenes {
        every(&scene.items, &mut items);
    }
    let sources: BTreeSet<_> = items.into_iter().filter_map(key).collect();
    let mut result: Vec<Camera> = vec![];
    for scene in scenes {
        for item in shown(scenes, scene) {
            let Some(key) = key(item) else { continue };
            let at = result.iter().position(|c| c.key == key).unwrap_or_else(|| {
                result.push(Camera {
                    scenes: vec![],
                    shown: false,
                    picture: picture(&key.source),
                    can_hold: item.source.settings["deactivate_when_not_showing"] == true
                        && sources.iter().filter(|s| s.device == key.device).count() == 1,
                    key,
                });
                result.len() - 1
            });
            let camera = &mut result[at];
            if !camera.scenes.contains(&scene.id) {
                camera.scenes.push(scene.id.clone());
            }
            camera.shown |= on.contains(&scene.id.as_str());
        }
    }
    result
}

impl Inner {
    /// Runs with every turn of the capture thread and does something at most
    /// four times a second.
    pub(super) fn tick_awake(&mut self) {
        self.tick_awake_at(Instant::now());
    }
    fn tick_awake_at(&mut self, now: Instant) {
        if self.awake.looked.is_some_and(|at| now.saturating_duration_since(at) < LOOK) {
            return;
        }
        self.awake.looked = Some(now);
        let host = &self.server.controller;
        if !self.awake.live(now, host.backend().output_running()) {
            self.let_cameras_go();
            return;
        }
        // The scene in Preview runs in the engine only while a page asks for it.
        let preview = match host.cue_status() {
            (true, Some(name)) if self.scene_preview.is_some() || matches!(host.backend(), Backend::Mock(_)) => {
                host.scenes().iter().find(|s| s.name == name).map(|s| s.id.as_str())
            }
            _ => None,
        };
        let on: Vec<_> = host.program_id().into_iter().chain(preview).collect();
        let cameras = cameras(
            host.scenes(),
            &on,
            &self.camera_inventory["connected_cameras"],
            |id| host.backend().has_picture(id),
        );
        let plan = self.awake.plan(now, &host.backend().awake(), &cameras);
        let backend = self.server.controller.backend_mut();
        backend.keep_awake(&plan.hold, &plan.make_way);
        for source in &plan.again {
            backend.wake_again(source);
        }
    }
    /// Also the last thing before the engine closes.
    pub(super) fn let_cameras_go(&mut self) {
        self.awake.dark.clear();
        let backend = self.server.controller.backend_mut();
        if !backend.awake().is_empty() {
            backend.keep_awake(&[], &[]);
        }
    }
}
impl StudioState {
    /// The switch in Settings. Off lets go at once. Never waits for the
    /// capture thread.
    pub(crate) fn keep_cameras_ready(&self, on: bool) {
        if let Ok(sender) = self.sender.lock() {
            let _ = sender.send(Box::new(move |i: &mut Inner| i.awake.switch(on)));
        }
    }
    /// The picture for a page. `live` means that Record & live is open there.
    pub(crate) fn live_preview(&self, args: Value) -> StudioResult<Value> {
        self.execute(move |i| {
            if args["live"] == true {
                i.awake.seen = Some(Instant::now());
            }
            i.place_pictures(&args);
            i.refresh_reachability(false);
            Ok(i.preview())
        })
    }
}

#[cfg(test)]
#[path = "camera_awake_tests.rs"]
mod tests;
