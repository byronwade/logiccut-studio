//! The places a stream goes to: which ones there are, and how each of them is
//! doing. One place can start, fail and stop while the others go on.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(test)]
use std::time::{Duration, Instant};

const CHANGED: &str = "Your places changed. Review them before going live.";
#[cfg(test)]
const FORCE_AFTER: Duration = Duration::from_secs(5);
const SERVICES: [&str; 6] = ["youtube", "twitch", "kick", "facebook", "x", "other"];

type Lines = serde_json::Map<String, Value>;

#[derive(Default)]
pub(super) struct Stream {
    /// There is something to ask the engine about: a place that is on, or the
    /// end of one that nobody has dismissed. Otherwise it is left alone.
    open: bool,
    /// How each place of this stream was doing at the last look.
    live: Lines,
    /// Places that did not get as far as the engine, such as one without a key.
    unstarted: Lines,
    /// The bitrate chosen at Go live. It stays the same for the whole stream.
    kbps: Option<u64>,
    delayed: bool,
}

/// The service behind an address, for places saved before it was kept.
fn service(url: &str, name: &str) -> &'static str {
    let host = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split(['/', ':']).next())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let of = |site: &str| host == site || host.ends_with(&format!(".{site}"));
    if of("youtube.com") {
        "youtube"
    } else if of("facebook.com") {
        "facebook"
    } else if host.starts_with("fa723fc1b171.") {
        "kick"
    } else if of("live-video.net") || of("twitch.tv") {
        "twitch"
    } else if of("pscp.tv") || of("x.com") || name.trim().eq_ignore_ascii_case("x") {
        "x"
    } else {
        "other"
    }
}

/// The most a service takes, in kbps. The page knows the picture size and asks
/// for less where a service wants that. When nobody asked, the lowest limit of
/// the service counts.
fn most(service: &str, asked: bool) -> u64 {
    match service {
        "youtube" => 51_000,
        "twitch" => 6_000,
        "kick" => 8_000,
        "facebook" if asked => 9_000,
        "facebook" => 4_000,
        "x" => 12_000,
        _ => u64::MAX,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// The places somebody reviewed, by id with their revision. The order says
/// nothing, but every place counts once.
fn reviewed(expected: &Value) -> Option<BTreeMap<String, String>> {
    let rows = expected.as_array()?;
    let all: BTreeMap<_, _> = rows
        .iter()
        .map(|row| Some((row["id"].as_str()?.to_owned(), row["revision"].as_str()?.to_owned())))
        .collect::<Option<_>>()?;
    (all.len() == rows.len()).then_some(all)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

impl Phase6 {
    /// Brings what is known about the places up to date. One look at a time, so
    /// that an older one never writes over a newer one.
    fn look(&self) -> StudioResult<()> {
        let _one = self.looking.lock().map_err(|_| "Output controls unavailable")?;
        if !self.data.lock().unwrap().stream.open {
            return Ok(());
        }
        let states = self.protected_places()?;
        let mut live = Lines::new();
        // A permanently refused place is retained for the person, never for a retry.
        // Do not hold the project mutex while ending an output.
        for (id, line) in states {
            let state = match text(&line["now"]) {
                "sending" | "weak" => "sending",
                "trying" | "waiting" => "trying",
                "refused" => "ended",
                _ => "connecting",
            };
            let mut item = json!({"state":state,"quick_drops":0,"extra":line});
            if line["now"] == "weak" {
                item["slow"] = json!(true);
            }
            if state == "ended" {
                item["reason"] = line["reason"].clone();
                self.end_one(&id)?;
            }
            live.insert(id, item);
        }
        let mut data = self.data.lock().unwrap();
        let d = &mut *data;
        for (id, line) in &mut live {
            let last = d.stream.live.get(id);
            let before = last.filter(|p| p["state"] == line["state"]).and_then(|p| p["since_ms"].as_u64());
            line["since_ms"] = json!(before.unwrap_or_else(now_ms));
            if line["state"] == "ended" {
                d.stream.unstarted.insert(id.clone(), line.clone());
            }
        }
        for (id, line) in &d.stream.unstarted {
            live.entry(id.clone()).or_insert_with(|| line.clone());
        }
        d.active = live.iter().filter(|(_, line)| line["state"] != "ended").map(|(id, _)| id.clone()).collect();
        if d.active.is_empty() {
            d.started_ms = None;
        } else if d.started_ms.is_none() {
            d.started_ms = live.values().filter(|line| line["state"] == "sending")
                .filter_map(|line| line["since_ms"].as_u64()).min();
        }
        d.stream.open = !live.is_empty();
        d.stream.live = live;
        Ok(())
    }

    pub(super) fn destinations(&self) -> Value {
        // Without an answer of the engine, the last look still counts.
        let _ = self.look();
        let d = self.data.lock().unwrap();
        let targets: Vec<Value> = d
            .destinations
            .values()
            .map(|place| {
                let mut place = place.clone();
                if !SERVICES.contains(&text(&place["service"])) {
                    place["service"] = json!(service(text(&place["server_url"]), text(&place["name"])));
                }
                place
            })
            .collect();
        json!({"unavailable":d.stores.vault.notice(),"targets":targets,"active":d.active,"started_ms":d.started_ms,
            "live":d.stream.live,"bitrate_kbps":if d.active.is_empty() {None} else {d.stream.kbps}})
    }

    pub(super) fn save_destination(&self, mut args: Value) -> StudioResult<Value> {
        let name = args["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Give this place a name.")?
            .to_owned();
        let url = args["server_url"]
            .as_str()
            .ok_or("Enter the server address.")?
            .to_owned();
        let authority = url
            .split("://")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .unwrap_or("");
        if !(url.starts_with("rtmp://") || url.starts_with("rtmps://")) || authority.is_empty() {
            return Err("The server address starts with rtmp:// or rtmps://".into());
        }
        if authority.contains('@') || url.contains('?') || url.contains('#') {
            return Err("Put the key in its own field, not into the server address.".into());
        }
        let id = args["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let key = args
            .as_object_mut()
            .ok_or("Missing place")?
            .remove("stream_key")
            .and_then(|v| v.as_str().map(str::to_owned))
            .filter(|s| !s.is_empty());
        let _ = self.look();
        {
            let mut d = self.data.lock().unwrap();
            if d.active.contains(&id) {
                return Err("Stop this place before you change it.".into());
            }
            // A switch pressed in an older window must not restore another server address or key.
            if let Some(wanted) = args.get("revision") {
                if wanted.as_str().is_none()
                    || d.destinations.get(&id).and_then(|p| p.get("revision")) != Some(wanted)
                {
                    return Err(CHANGED.into());
                }
            }
            let before = d.destinations.get(&id).cloned();
            if d.destinations.len() >= 8 && before.is_none() {
                return Err("Studio can send to 8 places at once. Remove one to add another.".into());
            }
            let moved = before.as_ref().is_some_and(|p| p["server_url"] != url);
            if d.keys.contains_key(&id) && moved && key.is_none() {
                return Err("A new server needs a new key.".into());
            }
            d.stores.vault.writable()?;
            let mut destinations = d.destinations.clone();
            let mut keys = d.keys.clone();
            let mut key_id = before.as_ref().map(|p| p["key_id"].clone()).unwrap_or(Value::Null);
            if let Some(key) = key {
                key_id = json!(uuid::Uuid::new_v4().to_string());
                keys.insert(id.clone(), protect(&key)?);
            }
            let known = |v: &Value| SERVICES.iter().find(|s| **s == text(v)).copied();
            let service = known(&args["service"])
                .or_else(|| before.as_ref().filter(|_| !moved).and_then(|p| known(&p["service"])))
                .unwrap_or_else(|| service(&url, &name));
            let key_present = keys.contains_key(&id);
            destinations.insert(id.clone(), json!({"id":id,"name":name,"server_url":url,"service":service,"revision":uuid::Uuid::new_v4().to_string(),"enabled":args["enabled"].as_bool().unwrap_or(true),"key_present":key_present,"key_id":key_id,"stream_key":"********"}));
            d.stores.write_destinations(&destinations, &keys)?;
            d.destinations = destinations;
            d.keys = keys;
        }
        Ok(self.destinations())
    }

    pub(super) fn remove_destination(&self, args: &Value) -> StudioResult<Value> {
        let id = args["id"].as_str().ok_or("Missing place")?;
        let _ = self.look();
        {
            let mut d = self.data.lock().unwrap();
            if d.active.iter().any(|a| a == id) {
                return Err("Stop this place before you remove it.".into());
            }
            let mut destinations = d.destinations.clone();
            let mut keys = d.keys.clone();
            destinations.remove(id);
            keys.remove(id);
            d.stores.write_destinations(&destinations, &keys)?;
            d.destinations = destinations;
            d.keys = keys;
        }
        self.dismiss(id)?;
        Ok(self.destinations())
    }
    fn dismiss(&self, id: &str) -> StudioResult<()> {
        let _one = self.looking.lock().map_err(|_| "Output controls unavailable")?;
        self.end_one(id)?;
        let mut d = self.data.lock().unwrap();
        d.stream.unstarted.remove(id);
        d.stream.live.remove(id);
        Ok(())
    }
    pub(super) fn card_rate(&self, requested: &Value) -> StudioResult<Option<u64>> {
        let d = self.data.lock().map_err(|_| "Settings are unavailable.")?;
        let on = d.destinations.values().filter(|p| p["enabled"] == true);
        let limit = on.map(|p| {
            let name = text(&p["service"]);
            let name = if SERVICES.contains(&name) { name } else { service(text(&p["server_url"]), text(&p["name"])) };
            most(name, !requested.is_null())
        }).min();
        match requested {
            Value::Null => Ok(limit.filter(|max| *max < 51_000)),
            v => {
                let kbps = v.as_u64().filter(|v| (200..=100_000).contains(v)).ok_or("Choose a bitrate from 200 to 100,000 kbps.")?;
                Ok(limit.map(|max| max.min(kbps)))
            }
        }
    }
    pub(super) fn start_destinations(&self, args: &Value) -> StudioResult<Value> {
        let add = args["add"] == true;
        let seconds = Self::review_delay(&args["delay_s"])?;
        let asked = match &args["bitrate_kbps"] {
            Value::Null => None,
            v => Some(
                v.as_u64()
                    .filter(|v| (200..=100_000).contains(v))
                    .ok_or("Choose a bitrate from 200 to 100,000 kbps.")?,
            ),
        };
        let _ = self.look();
        let (chosen, kbps, old, first) = {
            let mut data = self.data.lock().unwrap();
            let d = &mut *data;
            d.stores.vault.loaded()?;
            let review = args
                .get("expected")
                .and_then(reviewed)
                .ok_or("Review your places before going live.")?;
            if add {
                if let Some(show) = args.get("started_ms") {
                    if show.as_u64().is_none() || d.active.is_empty() || show.as_u64() != d.started_ms
                        || !d.stream.live.values().any(|p| p["state"] != "stopping" && p["state"] != "ended")
                    {
                        return Err(CHANGED.into());
                    }
                }
                for (id, revision) in &review {
                    let place = d.destinations.get(id).filter(|p| p["revision"] == *revision).ok_or(CHANGED)?;
                    if d.active.contains(id) {
                        return Err(format!("{} is already on.", text(&place["name"])));
                    }
                }
            } else {
                let on: BTreeMap<_, _> = d
                    .destinations
                    .iter()
                    .filter(|(_, p)| p["enabled"] == true)
                    .map(|(id, p)| (id.clone(), text(&p["revision"]).to_owned()))
                    .collect();
                if !d.active.is_empty() || review != on {
                    return Err(CHANGED.into());
                }
            }
            if review.is_empty() {
                return Err("Switch on a place first.".into());
            }
            let chosen: Vec<(String, Value, StudioResult<String>)> = review
                .into_keys()
                .map(|id| {
                    let key = match d.keys.get(&id) {
                        Some(key) => unprotect(key),
                        None => Err(String::new()),
                    };
                    let mut place = d.destinations[&id].clone();
                    if !SERVICES.contains(&text(&place["service"])) {
                        place["service"] = json!(service(text(&place["server_url"]), text(&place["name"])));
                    }
                    (id, place, key)
                })
                .collect();
            // Viewers of one place get no less than viewers of another.
            let limit = |asked| chosen.iter().map(|(_, p, _)| most(text(&p["service"]), asked)).min();
            let wanted = asked.or(d.stream.kbps.filter(|_| add && !d.active.is_empty()));
            let kbps = match wanted {
                Some(kbps) => limit(true).map(|most| most.min(kbps)),
                None => limit(false).filter(|most| *most < 51_000),
            };
            // A new stream begins without the lines of the last one.
            let old: Vec<String> = if add {
                chosen.iter().map(|(id, ..)| id.clone()).collect()
            } else {
                d.stream.live.keys().chain(d.stream.unstarted.keys()).cloned().collect()
            };
            let first = d.active.is_empty();
            if !first && d.stream.delayed && kbps != d.stream.kbps {
                return Err("This place needs a different picture quality. End the delay before changing it.".into());
            }
            if !first && seconds.is_some() {
                return Err("Use the delay controls for the current stream.".into());
            }
            if first {
                d.stream.kbps = kbps;
                d.stream.delayed = seconds.is_some();
            }
            (chosen, kbps, old, first)
        };
        for id in &old {
            self.dismiss(id)?;
        }
        if first {
            self.begin_delay(seconds, kbps)?;
        }
        let mut started = 0;
        let mut problems = vec![];
        for (id, place, key) in chosen {
            let _one = self.looking.lock().map_err(|_| "Output controls unavailable")?;
            let name = text(&place["name"]).to_owned();
            let (reason, problem) = match key {
                Ok(key) => {
                    let sound = if place["service"] == "facebook" { 128 } else { 160 };
                    let url = text(&place["server_url"]).to_owned();
                    match self.start_one(id.clone(), url, key, kbps, sound) {
                        Ok(_) => {
                            started += 1;
                            self.data.lock().unwrap().stream.open = true;
                            continue;
                        }
                        Err(error) => ("encoder", obs_bridge::redact_text(&error)),
                    }
                }
                // Nothing saved, or saved by another Windows account.
                Err(error) => ("no_key", error),
            };
            let line = json!({"state":"ended","reason":reason,"detail":Some(&problem).filter(|p| !p.is_empty()),"since_ms":now_ms(),"quick_drops":0});
            problems.push(if reason == "no_key" {
                format!("{name} needs a key.")
            } else {
                format!("{name}: {problem}")
            });
            let mut d = self.data.lock().unwrap();
            // The engine's own line, if it has one, is shown instead.
            d.stream.unstarted.insert(id, line);
            d.stream.open = true;
        }
        if first && started == 0 && seconds.is_some() {
            self.close_delay()?;
        }
        let view = self.destinations();
        if started == 0 {
            return Err(problems.join(" "));
        }
        Ok(view)
    }

    /// The caller holds output_lock across this check and the entire stop.
    pub(super) fn stop_destinations(&self, args: &Value) -> StudioResult<Value> {
        let one = match &args["id"] {
            Value::Null => None,
            id => Some(id.as_str().ok_or("Missing place")?.to_owned()),
        };
        // End all must still work when one status update failed.
        let looked = self.look();
        let asked = {
            let d = self.data.lock().unwrap();
            if let Some(show) = args.get("started_ms") {
                looked?;
                if show.as_u64().is_none() || d.active.is_empty() || show.as_u64() != d.started_ms
                    || one.as_ref().is_none_or(|place| !d.active.contains(place))
                {
                    return Err(CHANGED.into());
                }
            }
            match one {
                Some(id) => vec![id],
                // End only the places that are active. Keep failure information until
                // the person dismisses it, retries that place, or starts a new stream.
                None => d.active.clone(),
            }
        };
        let mut failed = vec![];
        for id in asked {
            if let Err(problem) = self.dismiss(&id) {
                failed.push(problem);
            }
        }
        let view = self.destinations();
        if failed.is_empty() { Ok(view) } else { Err(failed.join(" ")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        _home: tempfile::TempDir,
        studio: StudioState,
        s: Phase6,
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = self.studio.shutdown();
        }
    }
    impl Bench {
        /// Each place: its id and name, the part the stand-in engine plays for
        /// its address, and its key.
        fn new(places: &[(&str, &str, &str)]) -> Self {
            let home = tempfile::tempdir().unwrap();
            let studio = StudioState::mock().unwrap();
            let s = Phase6::new(studio.clone(), home.path().into());
            let bench = Self { _home: home, studio, s };
            for (id, part, key) in places {
                bench.save(id, part, key);
            }
            bench
        }
        fn save(&self, id: &str, part: &str, key: &str) -> Value {
            self.ok("destination_save", json!({"id":id,"name":id.to_uppercase(),"server_url":format!("rtmps://{part}.localhost/app"),"stream_key":key}))
        }
        fn ok(&self, op: &str, args: Value) -> Value {
            self.s.request(op, args).unwrap()
        }
        fn no(&self, op: &str, args: Value) -> String {
            self.s.request(op, args).unwrap_err()
        }
        /// The review of these places, last one first.
        fn review(&self, ids: &[&str]) -> Value {
            let v = self.s.destinations();
            let rows = v["targets"].as_array().unwrap().iter().rev();
            json!(rows
                .filter(|t| ids.contains(&text(&t["id"])))
                .map(|t| json!({"id":t["id"],"revision":t["revision"]}))
                .collect::<Vec<_>>())
        }
        fn go(&self, ids: &[&str]) -> Value {
            self.ok("destination_start", json!({"expected":self.review(ids)}))
        }
        fn until(&self, what: &str, holds: impl Fn(&Value) -> bool) -> Value {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let v = self.s.destinations();
                if holds(&v) {
                    return v;
                }
                assert!(Instant::now() < end, "never happened: {what}: {v}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        fn calls(&self) -> Vec<String> {
            self.studio
                .execute(|i| {
                    Ok(match i.server.controller.backend_mut() {
                        crate::Backend::Mock(b) => b.operations.iter().filter(|o| o.contains("destination") || o.starts_with("line_connect") || o.starts_with("line_end")).cloned().collect(),
                        _ => vec![],
                    })
                })
                .unwrap()
        }
    }

    // These cases use only the stand-in engine. No DNS, real keys or media.
    #[test]
    fn one_keeper_replaces_the_old_connect_and_end_for_each_place() {
        let b = Bench::new(&[("a", "live", "made-up-a"), ("b", "live", "made-up-b")]);
        let v = b.go(&["a","b"]);
        assert_eq!(v["active"],json!(["a","b"]));
        let first = b.until("both send", |v| v["live"]["a"]["state"] == "sending" && v["live"]["b"]["state"] == "sending");
        let show = first["started_ms"].clone();
        for _ in 0..2 {
            let v = b.ok("destination_stop", json!({"id":"a","started_ms":show}));
            assert_eq!(v["active"],json!(["b"]));
            assert_eq!(v["started_ms"],show);
            assert_eq!(v["live"]["b"]["state"],"sending");
            let v = b.ok("destination_start", json!({"add":true,"started_ms":show,"expected":b.review(&["a"])}));
            assert_eq!(v["active"],json!(["a","b"]));
            assert_eq!(v["started_ms"],show);
        }
        let v = b.ok("destination_stop", json!({}));
        assert_eq!(v["live"],json!({}));
        let calls = b.calls();
        assert!(!calls.iter().any(|c| c.starts_with("phase6_start") || c.starts_with("phase6_stop")),
            "an unguarded path can leave a place connecting forever");
        for (op, id, count) in [("line_connect","a",3),("line_connect","b",1),("line_end","a",3),("line_end","b",1)] {
            assert_eq!(calls.iter().filter(|c| c.starts_with(op) && c.contains(&format!(r#""id":"{id}""#))).count(),count,"{op} {id}");
        }
        assert!(calls.iter().filter(|c| c.starts_with("line_connect")).all(|c| c.contains(r#""no_own_retry":true"#)));
        assert!(!calls.iter().any(|c| c.contains("made-up-")));
    }

    #[test]
    fn one_keeper_ignores_a_stale_stop_and_protects_the_new_line() {
        let b = Bench::new(&[("a","live","made-up-a")]);
        b.go(&["a"]);
        let first = b.until("sending", |v| v["started_ms"].is_u64());
        let old = first["started_ms"].clone();
        b.ok("destination_stop",json!({}));
        b.go(&["a"]);
        let next = b.until("new stream", |v| v["started_ms"].is_u64());
        assert_ne!(old, next["started_ms"]);
        assert_eq!(b.no("destination_stop",json!({"id":"a","started_ms":old})),CHANGED);
        let view = b.ok("internet",json!({}));
        assert_eq!(view["live"]["places"]["a"]["now"],"sending");
        assert!(!view.to_string().contains("made-up-a") && !view.to_string().contains("localhost"));
        b.ok("destination_stop",json!({}));
        assert!(b.ok("internet",json!({}))["live"].is_null());
    }

    #[test]
    fn one_keeper_never_ignores_an_invalid_delay_and_starts_early() {
        let b = Bench::new(&[("a","live","made-up-a")]);
        for delay in [json!(-1), json!(901), json!("15")] {
            let v = b.s.request("destination_start", json!({"expected":b.review(&["a"]),"delay_s":delay}));
            assert!(v.is_err(),"a person who asked for delay must never be put on air without it");
            assert!(b.calls().is_empty());
        }
        let v = b.ok("destination_start",json!({"expected":b.review(&["a"]),"delay_s":10}));
        assert_eq!(v["active"],json!(["a"]));
        let events = b.studio.execute(|i| Ok(match i.server.controller.backend_mut() {
            crate::Backend::Mock(m) => m.operations.iter().filter_map(|c| c.split_once(':').map(|(op,_)|op.to_owned())).collect::<Vec<_>>(),
            _ => vec![],
        })).unwrap();
        let index = |name| events.iter().position(|op|op==name).expect("missing delay or keeper");
        assert!(index("delay_begin") < index("line_connect"));
        b.ok("destination_stop",json!({}));
    }


    #[test]
    fn one_refused_place_does_not_stop_the_others() {
        let b = Bench::new(&[("a", "live", "k1"), ("b", "live", "k2"), ("c", "refuse", "k3")]);
        let v = b.go(&["a", "b", "c"]);
        assert_eq!(v["active"], json!(["a", "b"]));
        assert_eq!((&v["live"]["c"]["state"], &v["live"]["c"]["reason"]), (&json!("ended"), &json!("encoder")));
        let v = b.until("both send", |v| v["live"]["a"]["state"] == "sending" && v["live"]["b"]["state"] == "sending");
        assert!(v["started_ms"].is_u64());
        assert!(!v.to_string().contains("k3"));
    }

    #[test]
    fn a_place_without_a_key_says_so_and_the_other_starts() {
        let b = Bench::new(&[("a", "live", "k1"), ("b", "live", "")]);
        let v = b.go(&["a", "b"]);
        assert_eq!((&v["active"], &v["live"]["b"]["reason"]), (&json!(["a"]), &json!("no_key")));
        assert!(!b.calls().iter().any(|c| c.contains(r#""id":"b""#)));
        // Its key is added while the other one is live.
        b.save("b", "live", "k2");
        let v = b.ok("destination_start", json!({"add":true,"expected":b.review(&["b"])}));
        assert_eq!(v["active"], json!(["a", "b"]));
        // Alone, it is an error, and the line stays to be read.
        let b = Bench::new(&[("a", "live", "")]);
        assert_eq!(b.no("destination_start", json!({"expected":b.review(&["a"])})), "A needs a key.");
        let v = b.s.destinations();
        assert_eq!((&v["active"], &v["live"]["a"]["reason"]), (&json!([]), &json!("no_key")));
        b.ok("destination_stop", json!({"id":"a"}));
        assert_eq!(b.s.destinations()["live"], json!({}));
    }

    #[test]
    fn a_place_is_added_and_stopped_while_the_others_stay() {
        let b = Bench::new(&[("a", "live", "k1"), ("b", "live", "k2")]);
        b.go(&["a", "b"]);
        let first = b.until("it sends", |v| v["started_ms"].is_u64() && v["live"]["b"]["state"] == "sending");
        b.save("c", "live", "k3");
        // Everything again is refused, one more is not.
        assert_eq!(b.no("destination_start", json!({"expected":b.review(&["a", "b", "c"])})), CHANGED);
        assert_eq!(b.no("destination_start", json!({"add":true,"expected":b.review(&["b", "c"])})), "B is already on.");
        let v = b.ok("destination_start", json!({"add":true,"expected":b.review(&["c"])}));
        assert_eq!(v["active"], json!(["a", "b", "c"]));
        assert_eq!(b.no("destination_save", json!({"id":"a","name":"A","server_url":"rtmps://live.localhost/app"})), "Stop this place before you change it.");
        assert_eq!(b.no("destination_remove", json!({"id":"a"})), "Stop this place before you remove it.");
        let v = b.ok("destination_stop", json!({"id":"a"}));
        assert_eq!((&v["active"], v["live"].get("a")), (&json!(["b", "c"]), None));
        // The stream is as old as before.
        assert_eq!(v["started_ms"], first["started_ms"]);
        let v = b.ok("destination_stop", json!({}));
        assert_eq!((&v["active"], &v["live"], &v["started_ms"]), (&json!([]), &json!({}), &Value::Null));
        // The switch for next time is as it was.
        assert!(v["targets"].as_array().unwrap().iter().all(|t| t["enabled"] == true));
    }

    #[test]
    fn adding_or_stopping_in_an_old_show_cannot_change_the_new_one() {
        let b = Bench::new(&[("a", "live", "k1")]);
        b.go(&["a"]);
        let first = b.until("it sends", |v| v["started_ms"].is_u64());
        b.save("b", "live", "k2");
        let current = first["started_ms"].as_u64().unwrap();
        let add = |show: u64| json!({"add":true, "started_ms":show, "expected":b.review(&["b"])});
        assert_eq!(b.no("destination_start", add(current + 1)), CHANGED);
        let v = b.ok("destination_start", add(current));
        assert_eq!(v["active"], json!(["a", "b"]));
        assert_eq!(b.no("destination_stop", json!({"id":"b","started_ms":current+1})), CHANGED);
        let v = b.ok("destination_stop", json!({"id":"b","started_ms":current}));
        assert_eq!(v["active"], json!(["a"]));
        b.ok("destination_stop", json!({}));
        assert_eq!(b.no("destination_start", add(current)), CHANGED);
        assert_eq!(b.s.destinations()["active"], json!([]));
    }

    #[test]
    fn a_switch_must_still_refer_to_the_reviewed_place() {
        let b = Bench::new(&[("a", "live", "example-one")]);
        let first = b.review(&["a"])[0]["revision"].clone();
        b.save("a", "live", "example-two");
        let latest = b.review(&["a"])[0]["revision"].clone();
        let toggle = |rev: &Value| json!({
            "id": "a", "name": "A", "server_url": "rtmps://live.localhost/app",
            "stream_key": "", "enabled": false, "revision": rev
        });
        assert_ne!(first, latest);
        assert_eq!(b.no("destination_save", toggle(&first)), CHANGED);
        let v = b.s.destinations();
        assert_eq!(v["targets"][0]["revision"], latest);
        assert_eq!(v["targets"][0]["enabled"], true);
        let saved = b.ok("destination_save", toggle(&latest));
        assert_eq!(saved["targets"][0]["enabled"], false);
        assert_eq!(saved["targets"][0]["key_present"], true);
        assert_eq!(b.no("destination_save", toggle(&latest)), CHANGED);
    }

    #[test]
    fn a_review_counts_in_any_order_but_not_when_it_is_old() {
        let b = Bench::new(&[("a", "live", "k1"), ("b", "live", "k2")]);
        let old = b.review(&["a", "b"]);
        b.save("b", "live", "k2");
        assert_eq!(b.no("destination_start", json!({"expected":old})), CHANGED);
        assert_eq!(b.no("destination_start", json!({"add":true,"expected":old})), CHANGED);
        assert!(b.no("destination_start", json!({})).contains("Review"));
        assert!(b.no("destination_start", json!({"expected":[]})).contains("Review"));
        let twice = json!([b.review(&["a"])[0], b.review(&["a"])[0], b.review(&["b"])[0]]);
        assert!(b.no("destination_start", json!({"expected":twice})).contains("Review"));
        assert!(b.no("destination_start", json!({"add":true,"expected":[]})).contains("first"));
        assert!(b.calls().is_empty());
        let mut any = b.review(&["a", "b"]);
        assert_eq!(any[0]["id"], "b");
        assert_eq!(b.ok("destination_start", json!({"expected":any.take()}))["active"], json!(["a", "b"]));
    }

    #[test]
    fn a_place_that_never_answers_holds_nothing_up() {
        let b = Bench::new(&[("a", "live", "k1"), ("h", "hang", "k2")]);
        b.go(&["a", "h"]);
        let v = b.until("the other one sends", |v| v["live"]["a"]["state"] == "sending");
        assert_eq!(v["live"]["h"]["state"], "connecting");
        let before = Instant::now();
        let v = b.ok("destination_stop", json!({"id":"h"}));
        assert_eq!(v["active"], json!(["a"]));
        let v = b.ok("destination_start", json!({"add":true,"expected":b.review(&["h"])}));
        assert_eq!(v["live"]["h"]["state"], "connecting");
        b.ok("destination_stop", json!({}));
        assert!(before.elapsed() < FORCE_AFTER);
    }

    #[test]
    fn places_that_end_by_themselves_keep_their_reason() {
        let b = Bench::new(&[("a", "gone", "k1"), ("b", "badkey", "k2")]);
        b.go(&["a", "b"]);
        let v = b.until("both ended", |v| v["active"] == json!([]));
        assert_eq!((&v["live"]["a"]["reason"], &v["live"]["b"]["reason"]), (&json!("unreachable"), &json!("key")));
        assert_eq!(v["started_ms"], Value::Null);
        // One is tried again, the other line stays.
        let v = b.ok("destination_start", json!({"add":true,"expected":b.review(&["a"])}));
        assert_eq!((&v["active"], &v["live"]["b"]["state"]), (&json!(["a"]), &json!("ended")));
        b.ok("destination_stop", json!({}));
        assert_eq!(b.s.destinations()["live"]["b"]["reason"], "key");
        // An ended place can be changed and removed, and its line goes with it.
        b.save("b", "live", "k3");
        let v = b.ok("destination_remove", json!({"id":"b"}));
        assert_eq!(v["live"], json!({}));
        // A new stream begins without old lines.
        b.go(&["a"]);
        b.until("it ended", |v| v["active"] == json!([]));
        b.save("c", "live", "k4");
        let v = b.go(&["a", "c"]);
        assert_eq!(v["live"]["a"]["state"], "connecting");
    }

    #[test]
    fn every_place_gets_what_the_smallest_takes() {
        let b = Bench::new(&[]);
        for (id, service) in [("y", "youtube"), ("t", "twitch"), ("f", "facebook"), ("o", "other")] {
            b.ok("destination_save", json!({"id":id,"name":id,"server_url":"rtmps://live.localhost/app","stream_key":"k","service":service,"enabled":false}));
        }
        let sent = |id: &str| {
            let call = b.calls().into_iter().rev().find(|c| c.starts_with("line_connect") && c.contains(&format!(r#""id":"{id}""#))).unwrap();
            let args: Value = serde_json::from_str(call.split_once(':').unwrap().1).unwrap();
            (args["video_kbps"].as_u64(), args["audio_kbps"].as_u64())
        };
        let start = |ids: &[&str], kbps: Value| b.ok("destination_start", json!({"add":true,"expected":b.review(ids),"bitrate_kbps":kbps}));
        let v = start(&["y", "t"], json!(9000));
        assert_eq!((sent("y"), sent("t"), &v["bitrate_kbps"]), ((Some(6000), Some(160)), (Some(6000), Some(160)), &json!(6000)));
        // One that is added later gets the same, or less if it takes less.
        start(&["f"], Value::Null);
        assert_eq!(sent("f"), (Some(6000), Some(128)));
        b.ok("destination_stop", json!({}));
        // Nobody asked: a service without a known limit keeps the person's own quality.
        start(&["o"], Value::Null);
        assert_eq!(sent("o"), (None, Some(160)));
        b.ok("destination_stop", json!({}));
        start(&["f"], Value::Null);
        assert_eq!(sent("f"), (Some(4000), Some(128)));
        assert!(b.no("destination_start", json!({"add":true,"expected":b.review(&["y"]),"bitrate_kbps":50})).contains("bitrate"));
    }

    #[test]
    fn the_service_is_kept_and_found_for_older_places() {
        for (url, name, is) in [
            ("rtmps://a.rtmps.youtube.com:443/live2", "Y", "youtube"),
            ("rtmps://ingest.global-contribute.live-video.net:443/app", "T", "twitch"),
            ("rtmp://live.twitch.tv/app", "T", "twitch"),
            ("rtmps://fa723fc1b171.global-contribute.live-video.net:443/app", "K", "kick"),
            ("rtmps://rtmp-api.facebook.com:443/rtmp/", "F", "facebook"),
            ("rtmps://ca.pscp.tv:443/x", "Mine", "x"),
            ("rtmps://example.com/app", " x ", "x"),
            ("rtmps://notyoutube.com/app", "Y", "other"),
        ] {
            assert_eq!(service(url, name), is, "{url}");
        }
        let b = Bench::new(&[]);
        let save = |url: &str, more: Value| {
            let mut args = json!({"id":"a","name":"A","server_url":url,"stream_key":"k"});
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            b.ok("destination_save", args)["targets"][0]["service"].clone()
        };
        assert_eq!(save("rtmps://one.example/app", json!({"service":"x"})), "x");
        assert_eq!(save("rtmps://one.example/app", json!({})), "x");
        assert_eq!(save("rtmps://a.rtmps.youtube.com/live2", json!({})), "youtube");
        assert_eq!(save("rtmps://one.example/app", json!({"service":"Pretend"})), "other");
    }

    #[test]
    fn nobody_asks_the_engine_while_nothing_is_live() {
        let b = Bench::new(&[("a", "live", "k1")]);
        b.s.destinations();
        assert!(!b.s.data.lock().unwrap().stream.open);
        b.go(&["a"]);
        assert!(b.s.data.lock().unwrap().stream.open);
        b.ok("destination_stop", json!({}));
        assert!(!b.s.data.lock().unwrap().stream.open);
        // Stopping again, or a place that is not there, does nothing.
        b.ok("destination_stop", json!({}));
        b.ok("destination_stop", json!({"id":"gone"}));
    }
}
