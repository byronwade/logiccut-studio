//! Session-scoped scene lighting. One serialized worker on the blocking pool,
//! separate from capture. Hold and disarm can interrupt an outstanding command.
use crate::{Phase6, StudioResult};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
mod adapter;
use adapter::{Device, Fault};
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;
const BUSY: &str = "Lighting is moving. Hold it or wait for confirmation.";
const STALE: &str = "The rig changed. Review the current look first.";
const INVALID: &str = "Check the levels, temperature and fade time.";
const HELD: &str = "Lighting is on hold. Check the panels before resuming.";
const UNARMED: &str = "Arm at least one checked light first.";
const LIMIT: &str = "This look exceeds the calibrated range. Adjust it before continuing.";
const EXPIRED: &str = "Lighting session expired. Check your lights before arming again.";
const ARM_TIME: Duration = Duration::from_secs(1800);
const INTERVAL: Duration = Duration::from_millis(280);

#[derive(Default, Clone)]
struct Guard(Arc<AtomicBool>, Option<Instant>);
fn check(guard: &Guard) -> Result<()> {
    if guard.0.load(Ordering::Acquire) {
        return Err(HELD);
    }
    if guard.1.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(EXPIRED);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Slot {
    Key,
    Fill,
    Rim,
}
type Group<T> = BTreeMap<Slot, T>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reading {
    level: u16,
    mired: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    level: u16,
    kelvin: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    floor: u16,
    ceiling: u16,
    warm: u16,
    cool: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    fade: u16,
    targets: Group<Target>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    scene: String,
    name: String,
    look: Look,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    slot: Slot,
    host: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaultRequest {
    slot: Slot,
    fault: Fault,
}

fn reciprocal(v: u16) -> u16 {
    ((1_000_000 + u32::from(v) / 2) / u32::from(v.max(1))) as u16
}
impl Target {
    fn reading(self) -> Result<Reading> {
        if !(1..=100).contains(&self.level) || !(2900..=7000).contains(&self.kelvin) {
            return Err(INVALID);
        }
        Ok(Reading {
            level: self.level,
            mired: reciprocal(self.kelvin).clamp(143, 344),
        })
    }
}
impl Limits {
    fn allows(self, v: Reading) -> bool {
        self.floor >= 1
            && self.ceiling <= 100
            && self.warm >= 2900
            && self.cool <= 7000
            && self.floor < self.ceiling
            && self.warm < self.cool
            && (self.floor..=self.ceiling).contains(&v.level)
            && (reciprocal(self.cool)..=reciprocal(self.warm)).contains(&v.mired)
    }
}
impl Reading {
    fn steps(self, target: Self) -> u16 {
        self.level
            .abs_diff(target.level)
            .div_ceil(3)
            .max(self.mired.abs_diff(target.mired).div_ceil(5))
    }
    fn interpolate(self, target: Self, index: u16, steps: u16) -> Self {
        let mix = |a: u16, b: u16| {
            ((u32::from(steps - index) * u32::from(a)
                + u32::from(index) * u32::from(b)
                + u32::from(steps / 2))
                / u32::from(steps)) as u16
        };
        Self {
            level: mix(self.level, target.level),
            mired: mix(self.mired, target.mired),
        }
    }
    fn target(self) -> Target {
        Target {
            level: self.level,
            kelvin: reciprocal(self.mired),
        }
    }
}
impl Cue {
    fn validate(&self) -> Result<()> {
        if self.scene.is_empty()
            || self.scene.len() > 128
            || self.name.trim().is_empty()
            || self.name.len() > 512
            || self
                .name
                .chars()
                .chain(self.scene.chars())
                .any(char::is_control)
            || self.look.targets.is_empty()
            || !(500..=10000).contains(&self.look.fade)
        {
            return Err(INVALID);
        }
        for t in self.look.targets.values() {
            t.reading()?;
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Panel {
    device: Device,
    current: Reading,
}
#[derive(Default, Clone)]
struct Session {
    panels: Group<Panel>,
    arms: Group<Limits>,
    deadline: Option<Instant>,
    approved: BTreeMap<String, Cue>,
    previous: Group<Reading>,
    held: bool,
    detail: String,
}
impl Session {
    fn physical(&self) -> bool {
        self.panels.values().any(|p| !p.device.simulated())
    }
    fn require_arms(&self) -> Result<()> {
        if self.arms.is_empty() {
            return Err(UNARMED);
        }
        Ok(())
    }
    fn levels(&self) -> Group<Reading> {
        self.arms
            .keys()
            .map(|k| (*k, self.panels[k].current))
            .collect()
    }
    fn targets(&self, cue: &Cue) -> Result<Group<Reading>> {
        self.require_arms()?;
        cue.validate()?;
        let mut targets = Group::new();
        for (slot, limits) in &self.arms {
            let target = *cue
                .look
                .targets
                .get(slot)
                .ok_or("This look is missing an armed light.")?;
            let reading = target.reading()?;
            if !limits.allows(reading) || !(limits.warm..=limits.cool).contains(&target.kelvin) {
                return Err(LIMIT);
            }
            targets.insert(*slot, reading);
        }
        Ok(targets)
    }
    fn expire(&mut self) {
        if self.deadline.is_some_and(|t| Instant::now() >= t) {
            *self = Self {
                detail: EXPIRED.into(),
                ..Self::default()
            };
        }
    }
    fn attach(&mut self, slot: Slot, device: Device, current: Reading) -> Result<()> {
        if !self.arms.is_empty()
            || self
                .panels
                .values()
                .any(|p| p.device.simulated() != device.simulated())
        {
            return Err("Disarm the current rig before changing devices.");
        }
        if self
            .panels
            .iter()
            .any(|(k, p)| *k != slot && p.device.same_device(&device))
        {
            return Err("Each physical panel can serve one light.");
        }
        self.panels.insert(slot, Panel { device, current });
        Ok(())
    }
}

#[derive(Default)]
struct Core {
    epoch: u64,
    rig: Session,
    job: Option<Guard>,
    activity: String,
}
impl Core {
    fn summary(&self) -> Value {
        let r = &self.rig;
        let panels: Group<Value> = r
            .panels
            .iter()
            .map(|(s, p)| {
                (
                    *s,
                    json!({
                        "model":p.device.model,"current":p.current.target(),"limits":r.arms.get(s)
                    }),
                )
            })
            .collect();
        json!({"epoch":self.epoch,"busy":self.job.is_some(),"held":r.held,"activity":self.activity,
            "detail":r.detail,"physical":r.physical(),"testOnly":adapter::disabled(),
            "panels":panels,"armed":!r.arms.is_empty(),"canRestore":!r.previous.is_empty(),
            "remaining":r.deadline.map(|t|t.saturating_duration_since(Instant::now()).as_secs()),
            "approved":r.approved.keys().take(96).collect::<Vec<_>>()})
    }
    fn stop(&mut self, reset: bool) {
        if let Some(g) = &self.job {
            g.0.store(true, Ordering::Release);
        }
        self.epoch = self.epoch.wrapping_add(1);
        if reset {
            self.rig = Session::default();
        } else {
            self.rig.held = true;
            self.rig.approved.clear();
        }
        self.activity.clear();
        self.rig.detail = if reset {
            "Disarmed. Lights keep their last setting."
        } else {
            "Held. Scene cues are paused."
        }
        .into();
    }
}

#[derive(Clone, Default)]
pub struct LightingHub(Arc<Mutex<Core>>);

fn parse<T: DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|_| INVALID)
}

#[derive(Default)]
struct LiveCheck {
    phase: Option<Phase6>,
}
impl LiveCheck {
    fn check(&self, cue: Option<&Cue>, preview: bool, first: bool) -> Result<()> {
        let Some(phase) = self.phase.as_ref() else {
            return if cfg!(test) { Ok(()) } else { Err(STALE) };
        };
        let expected = cue.map(|v| (v.scene.clone(), v.name.clone()));
        let (valid, live) = phase
            .studio
            .execute(move |i| {
                let c = &i.server.controller;
                let valid = expected.is_none_or(|(id, name)| {
                    c.program_id() == Some(id.as_str())
                        && (!first || c.scenes().iter().any(|s| s.id == id && s.name == name))
                });
                let active = preview
                    && (c.recording_status().is_some_and(|r| r.active || r.finalize_pending) || {
                        let s = c.feature_status();
                        ["stream", "replay_buffer", "virtual_cam"]
                            .iter()
                            .any(|&key| s[key]["active"] != false)
                    });
                Ok((valid, active))
            })
            .map_err(|_| STALE)?;
        if !valid {
            return Err("Program changed. Review the scene before resuming.");
        }
        if live
            || (preview
                && !phase
                    .request("destinations", json!({}))
                    .map_err(|_| STALE)?["active"]
                    .as_array()
                    .is_some_and(Vec::is_empty))
        {
            return Err("Stop outputs before a temporary light test.");
        }
        Ok(())
    }
}

fn pause(duration: Duration, guard: &Guard) -> Result<()> {
    check(guard)?;
    if cfg!(test) {
        return Ok(());
    }
    let until = Instant::now() + duration;
    while Instant::now() < until {
        thread::sleep(
            until
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(30)),
        );
        check(guard)?;
    }
    Ok(())
}

struct Run<'a> {
    hub: &'a LightingHub,
    guard: Guard,
    live: LiveCheck,
    rig: Session,
    monitoring: bool,
}
impl Run<'_> {
    fn arm(&mut self, limits: Group<Limits>) -> Result<&'static str> {
        if limits.is_empty() {
            return Err(UNARMED);
        }
        if !self.rig.arms.is_empty() {
            return Err("Disarm before changing the selected panels.");
        }
        for (slot, range) in &limits {
            let p = self.rig.panels.get(slot).ok_or(UNARMED)?;
            if !range.allows(p.current) {
                return Err("Set limits that include the current level and temperature.");
            }
            if p.device.read(&self.guard)? != p.current {
                return Err("A panel changed. Recheck the address first.");
            }
        }
        self.rig.arms = limits;
        self.rig.deadline = Some(Instant::now() + ARM_TIME);
        self.rig.held = false;
        Ok("Armed for 30 minutes. Select a look to follow Program.")
    }

    fn confirm(&mut self, slot: Slot, new: Reading) -> Result<()> {
        self.rig.panels.get_mut(&slot).ok_or(STALE)?.current = new;
        let mut core = self.hub.0.lock().map_err(|_| STALE)?;
        check(&self.guard)?;
        core.rig.panels.get_mut(&slot).ok_or(STALE)?.current = new;
        Ok(())
    }

    fn matches(&self, cue: Option<&Cue>, preview: bool) -> Result<()> {
        check(&self.guard)?;
        if cue.is_some() || preview {
            self.live.check(cue, preview, !self.monitoring)?;
        }
        check(&self.guard)
    }

    fn verify(&mut self) -> Result<()> {
        self.rig.require_arms()?;
        self.monitoring = true;
        for slot in self.rig.arms.keys() {
            let panel = &self.rig.panels[slot];
            if panel.device.read(&self.guard)? != panel.current {
                return Err("Manual change detected. Disarm and check the light.");
            }
        }
        Ok(())
    }

    fn fade(
        &mut self,
        to: &Group<Reading>,
        ms: u16,
        cue: Option<&Cue>,
        preview: bool,
    ) -> Result<()> {
        let start = self.rig.levels();
        let mut count = ms.div_ceil(INTERVAL.as_millis() as u16).max(1);
        for (slot, from) in &start {
            let end = *to.get(slot).ok_or(STALE)?;
            if !self.rig.arms[slot].allows(end) {
                return Err(LIMIT);
            }
            count = count.max(from.steps(end));
        }
        for index in 1..=count {
            pause(INTERVAL, &self.guard)?;
            self.matches(cue, preview)?;
            for (slot, from) in &start {
                let next = from.interpolate(to[slot], index, count);
                let panel = &self.rig.panels[slot];
                if panel.current == next && index < count {
                    continue;
                }
                panel.device.apply(panel.current, next, &self.guard)?;
                self.confirm(*slot, next)?;
            }
        }
        Ok(())
    }

    fn move_lights(&mut self, action: &str, input: &Value) -> Result<&'static str> {
        let preview = action == "preview";
        let restore = action == "restore";
        if self.rig.held && !restore {
            return Err(HELD);
        }
        let (targets, fade, cue) = if restore {
            if self.rig.previous.is_empty() {
                return Err("No confirmed previous look to restore.");
            }
            (self.rig.previous.clone(), 1200, None)
        } else {
            let cue: Cue = parse(input)?;
            let targets = self.rig.targets(&cue)?;
            if !preview && self.rig.approved.get(&cue.scene) != Some(&cue) {
                return Err("Review this look before cueing it.");
            }
            if preview
                && self.rig.physical()
                && self.rig.levels().iter().any(|(s, v)| {
                    v.level.abs_diff(targets[s].level) > 15
                        || v.mired.abs_diff(targets[s].mired) > 28
                })
            {
                return Err("Try a smaller change for this temporary preview.");
            }
            (targets, cue.look.fade, (!preview).then_some(cue))
        };
        self.matches(cue.as_ref(), preview)?;
        self.verify()?;
        let previous = self.rig.levels();
        if targets == previous {
            return Ok("Lights already match this look.");
        }
        // Persist a checkpoint before the first write, including while held
        // mid-fade. Restore always checks the actual panels again first.
        {
            let mut core = self.hub.0.lock().map_err(|_| STALE)?;
            check(&self.guard)?;
            core.rig.previous.clone_from(&previous);
        }
        self.fade(&targets, fade, cue.as_ref(), preview)?;
        if preview {
            pause(Duration::from_secs(3), &self.guard)?;
            self.fade(&previous, fade, None, false)?;
            return Ok("Preview complete. Previous levels confirmed.");
        }
        self.rig.previous = previous;
        Ok(if restore {
            "Previous levels restored."
        } else {
            "Scene lighting confirmed."
        })
    }

    fn execute(&mut self, action: &str, input: &Value) -> Result<&'static str> {
        match action {
            "demo" => {
                if !self.rig.panels.is_empty() {
                    return Err("Disarm before loading test panels.");
                }
                for (slot, level, mired) in [
                    (Slot::Key, 40, 200),
                    (Slot::Fill, 22, 213),
                    (Slot::Rim, 34, 179),
                ] {
                    let current = Reading { level, mired };
                    self.rig
                        .attach(slot, Device::demo(slot, current), current)?;
                }
                Ok("Three simulated panels connected. No equipment is in use.")
            }
            "probe" => {
                let connect: Connect = parse(input)?;
                if !self.rig.arms.is_empty()
                    || self.rig.panels.values().any(|p| p.device.simulated())
                {
                    return Err("Disarm before checking a physical light.");
                }
                let (device, current) = Device::probe(&connect.host, &self.guard)?;
                self.rig.attach(connect.slot, device, current)?;
                Ok("Panel identified. Review its limits before arming.")
            }
            "arm" => self.arm(parse(input)?),
            "resume" => {
                self.verify()?;
                self.rig.held = false;
                Ok("Confirmed. Approve a look to follow Program.")
            }
            "approve" => {
                if self.rig.held {
                    return Err(HELD);
                }
                let cue: Cue = parse(input)?;
                self.rig.targets(&cue)?;
                if self.rig.approved.len() >= 96 && !self.rig.approved.contains_key(&cue.scene) {
                    return Err("Remove an approved scene first.");
                }
                self.rig.approved.insert(cue.scene.clone(), cue);
                Ok("Approved for this session. The look follows Program.")
            }
            "forget" => {
                let id: String = parse(input)?;
                self.rig.approved.remove(&id);
                Ok("Scene removed from automatic lighting.")
            }
            "testFault" => {
                let fault: FaultRequest = parse(input)?;
                self.rig
                    .panels
                    .get(&fault.slot)
                    .ok_or(STALE)?
                    .device
                    .simulate(fault.fault)?;
                Ok("Simulated fault ready for the next readback.")
            }
            "cue" | "preview" | "restore" => self.move_lights(action, input),
            _ => Err("Unknown lighting action."),
        }
    }
}

impl LightingHub {
    fn command(&self, action: &str, args: &Value, live: LiveCheck) -> Result<Value> {
        let (rig, guard) = {
            let mut c = self.0.lock().map_err(|_| STALE)?;
            c.rig.expire();
            match action {
                "status" => return Ok(c.summary()),
                "hold" | "disarm" => {
                    c.stop(action == "disarm");
                    return Ok(c.summary());
                }
                _ => {}
            }
            if c.job.is_some() {
                return Err(BUSY);
            }
            if args["epoch"].as_u64() != Some(c.epoch) {
                return Err(STALE);
            }
            let g = Guard(Arc::default(), c.rig.deadline);
            c.job = Some(g.clone());
            c.activity = action.into();
            (c.rig.clone(), g)
        };
        let mut run = Run {
            hub: self,
            guard,
            live,
            rig,
            monitoring: false,
        };
        let result = run.execute(action, &args["data"]);
        let mut core = self.0.lock().map_err(|_| STALE)?;
        core.job = None;
        core.activity.clear();
        core.epoch = core.epoch.wrapping_add(1);
        if let Err(reason) = check(&run.guard) {
            core.rig.expire();
            return Err(reason);
        }
        match result {
            Ok(message) => {
                run.rig.detail = message.into();
                core.rig = run.rig;
                Ok(core.summary())
            }
            Err(reason) => {
                if run.monitoring {
                    core.rig.held = true;
                    core.rig.approved.clear();
                }
                core.rig.detail = reason.into();
                Err(reason)
            }
        }
    }
}

#[tauri::command]
pub async fn studio_light(
    window: tauri::Window,
    state: tauri::State<'_, Phase6>,
    hub: tauri::State<'_, LightingHub>,
    action: String,
    args: Option<Value>,
) -> StudioResult<Value> {
    if window.label() != "main" {
        return Err("Use lighting from the main Studio window.".into());
    }
    let live = LiveCheck {
        phase: Some(state.inner().clone()),
    };
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        hub.command(&action, &args.unwrap_or(Value::Null), live)
            .map_err(String::from)
    })
    .await
    .map_err(|_| "Lighting stopped. Verify the panel settings.".to_string())?
}
