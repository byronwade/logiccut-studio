//! What happens to one place a stream goes to, from Go live until it is
//! dismissed. The real engine and its stand-in tell it with the same words.
use serde_json::{json, Value};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A place that drops this soon after the picture arrived did not want it.
const QUICK: Duration = Duration::from_secs(10);
/// A slow upload is said only after this long without a break.
const SLOW: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Nothing arrived there yet.
    Connecting,
    Sending,
    /// It dropped, and the engine tries again by itself.
    Trying,
    Ended,
}

#[derive(Clone, Debug)]
pub struct Road {
    step: Step,
    since: Instant,
    quick_drops: u32,
    slow_since: Option<Instant>,
    asked: Option<Instant>,
    reason: Option<&'static str>,
    detail: Option<String>,
}

impl Road {
    pub fn new(now: Instant) -> Self {
        Self {
            step: Step::Connecting,
            since: now,
            quick_drops: 0,
            slow_since: None,
            asked: None,
            reason: None,
            detail: None,
        }
    }
    fn step(&mut self, step: Step, now: Instant) {
        if self.step != step {
            self.step = step;
            self.since = now;
            self.slow_since = None;
        }
    }
    /// The picture arrives, for the first time or again after a drop.
    pub fn arrived(&mut self, now: Instant) {
        if self.step != Step::Ended {
            self.step(Step::Sending, now);
        }
    }
    /// The engine says this again for every new try. Only the first one counts.
    pub fn dropped(&mut self, now: Instant) {
        match self.step {
            Step::Sending if now.duration_since(self.since) < QUICK => self.quick_drops += 1,
            Step::Sending => self.quick_drops = 0,
            Step::Connecting => {}
            Step::Trying | Step::Ended => return,
        }
        self.step(Step::Trying, now);
    }
    /// The first end counts. A second one only follows from it.
    pub fn stopped(&mut self, code: Option<i32>, detail: Option<&str>, now: Instant) {
        if self.step == Step::Ended {
            return;
        }
        self.reason = Some(match code {
            _ if self.quick_drops >= 2 => "key",
            Some(-1 | -2) => "unreachable",
            Some(-3) => "key",
            Some(-5) => "lost",
            Some(-8) => "encoder",
            _ => "other",
        });
        self.detail = detail
            .map(|text| crate::redact_text(text.trim()))
            .filter(|text| !text.is_empty());
        self.step(Step::Ended, now);
    }
    /// It could not even begin.
    pub fn refused(&mut self, detail: &str, now: Instant) {
        self.stopped(Some(-8), Some(detail), now);
    }
    /// Told with every look at the place while it sends.
    pub fn congested(&mut self, yes: bool, now: Instant) {
        if !yes || self.step != Step::Sending {
            self.slow_since = None;
        } else if self.slow_since.is_none() {
            self.slow_since = Some(now);
        }
    }
    /// The person wants the end. True when viewers may be watching, so that the
    /// last pictures still go out. Everything else is off at once.
    pub fn ask(&mut self, now: Instant) -> bool {
        self.asked.get_or_insert(now);
        self.step == Step::Sending
    }
    pub fn asked(&self) -> bool {
        self.asked.is_some()
    }
    pub fn over(&self) -> bool {
        self.step == Step::Ended
    }
    /// A first connect ends only by force. Later the engine can be asked.
    pub fn connecting(&self) -> bool {
        self.step == Step::Connecting
    }
    pub fn view(&self, now: Instant) -> Value {
        let state = match self.step {
            Step::Ended => "ended",
            _ if self.asked.is_some() => "stopping",
            Step::Connecting => "connecting",
            Step::Sending => "sending",
            Step::Trying => "trying",
        };
        // How long it takes to stop counts from the moment somebody asked.
        let since = self.asked.filter(|_| state == "stopping").unwrap_or(self.since);
        let ago = now.saturating_duration_since(since);
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .saturating_sub(ago)
            .as_millis() as u64;
        let mut view = json!({"state":state,"since_ms":since,"quick_drops":self.quick_drops});
        if state == "ended" {
            view["reason"] = json!(self.reason);
            view["detail"] = json!(self.detail);
        } else if state == "trying" && self.quick_drops >= 2 {
            view["reason"] = json!("key");
        } else if state == "sending"
            && self
                .slow_since
                .is_some_and(|at| now.saturating_duration_since(at) >= SLOW)
        {
            view["slow"] = json!(true);
        }
        view
    }
}

/// The stand-in engine plays a part by the address. No network.
#[derive(Debug, Default)]
pub struct StandInPlaces {
    live: std::collections::BTreeMap<String, StandIn>,
    /// Places the person let go of while the engine still holds them.
    letting_go: Vec<Instant>,
    /// Tests move the clock instead of waiting.
    pub later: Duration,
}
#[derive(Debug)]
struct StandIn {
    part: String,
    start: Instant,
    road: Road,
    /// How many events of the part have happened.
    done: usize,
    asked: Option<Instant>,
    extra: Value,
    settings: Value,
}

/// Milliseconds after the start, and what happens then.
enum Event {
    Arrives,
    Drops,
    Stops(i32, &'static str),
}
fn part(name: &str, n: usize) -> Option<(u64, Event)> {
    use Event::*;
    match (name, n) {
        ("gone", 0) => Some((1000, Stops(-2, "Nobody answered."))),
        ("badkey", 0) => Some((600, Stops(-3, ""))),
        ("hang", _) => None,
        ("gone" | "badkey", _) => None,
        (_, 0) => Some((300, Arrives)),
        ("drop", 1) => Some((4000, Drops)),
        ("drop", 2) => Some((8000, Arrives)),
        // Closes again and again, one second after each new try.
        ("closing", n) if n % 2 == 1 => Some((300 + n as u64 * 1000, Drops)),
        ("closing", n) => Some((300 + n as u64 * 1000, Arrives)),
        _ => None,
    }
}

impl StandInPlaces {
    pub fn now(&self) -> Instant {
        Instant::now() + self.later
    }
    fn play(&mut self) {
        let now = self.now();
        self.letting_go.retain(|end| *end > now);
        self.live.retain(|_, place| {
            while !place.road.over() {
                let Some((at, event)) = part(&place.part, place.done) else {
                    break;
                };
                let at = place.start + Duration::from_millis(at);
                if at > now {
                    break;
                }
                place.done += 1;
                match event {
                    Event::Arrives => place.road.arrived(at),
                    Event::Drops => place.road.dropped(at),
                    Event::Stops(code, detail) => place.road.stopped(Some(code), Some(detail), at),
                }
                if place.part == "slow" {
                    place.road.congested(true, at);
                }
            }
            // A place that was asked to end while it sent needs a moment.
            place
                .asked.is_none_or(|at| now < at + Duration::from_millis(200))
        });
    }
    /// Answers like the engine: an error when it cannot even begin.
    pub fn start(&mut self, args: &Value) -> crate::Result<Value> {
        self.play();
        let id = args["id"].as_str().unwrap_or_default().to_owned();
        if self.live.get(&id).is_some_and(|place| !place.road.over()) {
            return Err(crate::Error::State("Destination is already active".into()));
        }
        if self.live.values().filter(|p| !p.road.over()).count() >= 8 {
            return Err(crate::Error::State("Maximum 8 destinations".into()));
        }
        let now = self.now();
        let host = args["server_url"]
            .as_str()
            .and_then(|url| url.split_once("://"))
            .map_or("", |(_, rest)| rest);
        let part = host.split('.').next().unwrap_or_default().to_owned();
        let refused = part == "refuse";
        let mut settings = args.clone();
        if let Some(settings) = settings.as_object_mut() {
            settings.retain(|key, _| !matches!(key.as_str(), "stream_key" | "server_url" | "extra"));
        }
        let mut road = Road::new(now);
        if refused {
            road.refused("The stand-in engine refuses this place.", now);
        }
        let place = StandIn {
            part,
            start: now,
            road,
            done: 0,
            asked: None,
            extra: args["extra"].clone(),
            settings,
        };
        self.live.insert(id, place);
        if refused {
            return Err(crate::Error::Native("Output start failed".into()));
        }
        Ok(json!({"active":true}))
    }
    pub fn stop(&mut self, id: &str) -> crate::Result<Value> {
        self.play();
        let now = self.now();
        let Some(place) = self.live.get_mut(id) else {
            return Err(crate::Error::State("Output is not active".into()));
        };
        if place.road.over() {
            self.live.remove(id);
        } else if place.road.ask(now) {
            place.asked.get_or_insert(now);
            return Ok(json!({"state":"stopping"}));
        } else {
            if place.part == "hang" {
                self.letting_go.push(now + Duration::from_secs(3));
            }
            self.live.remove(id);
        }
        Ok(json!({"state":"off"}))
    }
    pub fn states(&mut self) -> Value {
        self.play();
        let now = self.now();
        Value::Object(
            self.live
                .iter()
                .map(|(id, place)| {
                    let mut view = place.road.view(now);
                    view["extra"] = place.extra.clone();
                    (id.clone(), view)
                })
                .collect(),
        )
    }
    /// Stand-in for line_let_go: the old line can drain independently of its replacement.
    pub fn line_end(&mut self, id: &str) -> Value {
        let was_there = self.live.remove(id).is_some();
        json!({"was_there":was_there})
    }

    /// Exercise the same controller for made-up projects, without asking the real network.
    pub fn line_state(&mut self) -> Value {
        self.play();
        let now = self.now();
        let mut places = serde_json::Map::new();
        for (id, p) in &self.live {
            let status = p.road.view(now);
            let link = match status["state"].as_str() {
                Some("sending") => "up",
                Some("ended") => "refused",
                Some("trying") => "down",
                _ => "connecting",
            };
            let mut one = json!({
                "turn": p.settings["turn"], "link":link, "line": p.settings["line"],
                "held_back":status["slow"] == true, "kbps_set":p.settings["video_kbps"],
                "bytes":now.saturating_duration_since(p.start).as_millis() as u64 * 128
            });
            if status["state"] == "ended" {
                one["reason"] = status["reason"].clone();
            }
            places.insert(id.clone(), one);
        }
        json!({"places":places})
    }
    /// What a place was started with, for tests. Never its key or address.
    pub fn settings(&self, id: &str) -> Option<&Value> {
        self.live.get(id).map(|place| &place.settings)
    }
    /// The engine still works on a place, also on one the person let go of.
    pub fn busy(&self) -> bool {
        let now = self.now();
        self.letting_go.iter().any(|end| *end > now)
            || self.live.values().any(|place| !place.road.over())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_place_connects_sends_drops_and_comes_back() {
        let t = Instant::now();
        let mut road = Road::new(t);
        assert_eq!(road.view(t)["state"], "connecting");
        road.arrived(t + SECOND);
        assert_eq!(road.view(t + SECOND)["state"], "sending");
        // A drop after a long time says nothing about the key.
        for _ in 0..3 {
            road.dropped(t + 60 * SECOND);
        }
        let view = road.view(t + 61 * SECOND);
        assert_eq!((&view["state"], &view["quick_drops"]), (&json!("trying"), &json!(0)));
        assert!(view.get("reason").is_none());
        road.arrived(t + 70 * SECOND);
        assert_eq!(road.view(t + 70 * SECOND)["state"], "sending");
    }

    #[test]
    fn the_time_of_a_state_does_not_move_with_new_tries() {
        let t = Instant::now();
        let mut road = Road::new(t);
        road.arrived(t);
        road.dropped(t + 20 * SECOND);
        let first = road.view(t + 21 * SECOND)["since_ms"].as_u64().unwrap();
        road.dropped(t + 25 * SECOND);
        let second = road.view(t + 26 * SECOND)["since_ms"].as_u64().unwrap();
        // The same moment, seen five seconds later by a clock that did not move.
        assert!((4900..=5100).contains(&(first - second)));
    }

    #[test]
    fn stopping_counts_from_the_first_time_somebody_asked() {
        let t = Instant::now();
        let mut road = Road::new(t);
        road.arrived(t);
        assert!(road.ask(t + 60 * SECOND));
        road.ask(t + 70 * SECOND);
        let (sent, asked) = (
            Road::new(t).view(t + 75 * SECOND)["since_ms"].as_u64().unwrap(),
            road.view(t + 75 * SECOND)["since_ms"].as_u64().unwrap(),
        );
        assert!((59_900..=60_100).contains(&(asked - sent)));
    }

    #[test]
    fn two_quick_drops_mean_the_key() {
        let t = Instant::now();
        let mut road = Road::new(t);
        road.arrived(t);
        road.dropped(t + SECOND);
        assert!(road.view(t + SECOND).get("reason").is_none());
        road.arrived(t + 2 * SECOND);
        road.dropped(t + 3 * SECOND);
        let view = road.view(t + 3 * SECOND);
        assert_eq!((&view["state"], &view["reason"]), (&json!("trying"), &json!("key")));
        // It stays so when the engine gives up.
        road.stopped(Some(-5), None, t + 40 * SECOND);
        assert_eq!(road.view(t + 40 * SECOND)["reason"], "key");
        // A long good time makes the two forgotten.
        let mut road = Road::new(t);
        for n in 0..2 {
            road.arrived(t + 2 * n * SECOND);
            road.dropped(t + (2 * n + 1) * SECOND);
        }
        road.arrived(t + 5 * SECOND);
        road.dropped(t + 30 * SECOND);
        assert!(road.view(t + 30 * SECOND).get("reason").is_none());
    }

    #[test]
    fn every_end_has_its_reason_and_the_first_one_counts() {
        let t = Instant::now();
        for (code, reason) in [
            (Some(-1), "unreachable"),
            (Some(-2), "unreachable"),
            (Some(-3), "key"),
            (Some(-5), "lost"),
            (Some(-8), "encoder"),
            (Some(-4), "other"),
            (Some(0), "other"),
            (None, "other"),
        ] {
            let mut road = Road::new(t);
            road.stopped(code, Some("  "), t);
            road.stopped(Some(-3), Some("later"), t + SECOND);
            road.arrived(t + SECOND);
            road.dropped(t + SECOND);
            let view = road.view(t + SECOND);
            assert_eq!(view["state"], "ended", "{code:?}");
            assert_eq!(view["reason"], reason, "{code:?}");
            assert!(view["detail"].is_null());
        }
        let mut road = Road::new(t);
        road.stopped(Some(-2), Some("No route to rtmp://live.example/app/SECRET-KEY-123"), t);
        assert!(!road.view(t)["detail"].as_str().unwrap().contains("SECRET-KEY-123"));
    }

    #[test]
    fn slow_is_said_after_five_seconds_in_a_row() {
        let t = Instant::now();
        let mut road = Road::new(t);
        road.arrived(t);
        road.congested(true, t);
        assert!(road.view(t + 4 * SECOND).get("slow").is_none());
        assert_eq!(road.view(t + 5 * SECOND)["slow"], true);
        road.congested(false, t + 5 * SECOND);
        road.congested(true, t + 6 * SECOND);
        assert!(road.view(t + 10 * SECOND).get("slow").is_none());
    }

    fn start(places: &mut StandInPlaces, id: &str, host: &str) -> crate::Result<Value> {
        places.start(&json!({"id":id,"server_url":format!("rtmp://{host}example/app"),"stream_key":"NEVER-SAY-THIS","video_kbps":6000,"extra":{"line":2}}))
    }

    #[test]
    fn the_stand_in_plays_each_part() {
        let mut places = StandInPlaces::default();
        assert!(start(&mut places, "no", "refuse.").is_err());
        for name in ["gone", "badkey", "drop", "closing", "slow", "hang", "live"] {
            start(&mut places, name, &format!("{name}.")).unwrap();
        }
        let look = |places: &mut StandInPlaces, ms: u64| {
            places.later = Duration::from_millis(ms);
            places.states()
        };
        let at = look(&mut places, 0);
        assert_eq!((&at["no"]["state"], &at["no"]["reason"]), (&json!("ended"), &json!("encoder")));
        assert_eq!(at["live"]["state"], "connecting");
        assert_eq!(at["live"]["extra"]["line"], 2);
        let at = look(&mut places, 1500);
        assert_eq!((&at["gone"]["state"], &at["gone"]["reason"]), (&json!("ended"), &json!("unreachable")));
        assert_eq!((&at["badkey"]["state"], &at["badkey"]["reason"]), (&json!("ended"), &json!("key")));
        for name in ["drop", "live", "slow"] {
            assert_eq!(at[name]["state"], "sending", "{name}");
        }
        assert_eq!(at["hang"]["state"], "connecting");
        assert_eq!(look(&mut places, 5000)["drop"]["state"], "trying");
        let at = look(&mut places, 9500);
        assert_eq!(at["drop"]["state"], "sending");
        assert_eq!((&at["closing"]["state"], &at["closing"]["reason"]), (&json!("trying"), &json!("key")));
        assert_eq!(at["slow"]["slow"], true);
        assert_eq!(at["hang"]["state"], "connecting");
        let said = format!("{places:?}");
        assert!(!said.contains("NEVER-SAY-THIS") && !said.contains("rtmp://"));
    }

    #[test]
    fn the_stand_in_lets_go_of_one_and_leaves_the_others() {
        let mut places = StandInPlaces::default();
        for name in ["a", "b", "hang"] {
            start(&mut places, name, &format!("{name}.")).unwrap();
        }
        assert!(start(&mut places, "a", "a.").is_err());
        places.later = SECOND;
        assert_eq!(places.stop("a").unwrap()["state"], "stopping");
        assert_eq!(places.states()["a"]["state"], "stopping");
        // Never connected, so nobody waits for it, but the engine still does.
        assert_eq!(places.stop("hang").unwrap()["state"], "off");
        places.later = 2 * SECOND;
        let at = places.states();
        assert!(at.get("a").is_none() && at.get("hang").is_none());
        assert_eq!(at["b"]["state"], "sending");
        places.stop("b").unwrap();
        places.later = 3 * SECOND;
        assert_eq!(places.states(), json!({}));
        assert!(places.busy());
        places.later = 5 * SECOND;
        assert!(!places.busy());
        // An ended place stays until it is dismissed or starts again.
        start(&mut places, "c", "badkey.").unwrap();
        places.later = 6 * SECOND;
        assert_eq!(places.states()["c"]["state"], "ended");
        start(&mut places, "c", "badkey.").unwrap();
        assert_eq!(places.states()["c"]["state"], "connecting");
        places.later = 7 * SECOND;
        places.states();
        assert_eq!(places.stop("c").unwrap()["state"], "off");
        assert_eq!(places.states(), json!({}));
    }
}
