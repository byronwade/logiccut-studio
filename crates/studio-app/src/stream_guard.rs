//! Going live, staying live and ending, as the pages ask for it.
//!
//! `keeper.rs` keeps the places connected and the engine holds the delay. This file starts and ends both
//! together, keeps what the person chose, and answers the pages. No answer holds a key or an address.
use super::*;
use std::time::Duration;

#[path = "keeper.rs"]
mod keeper;
use keeper::{Choice, Guard, Target, World};

pub(super) type Live = Arc<Mutex<Option<Guard>>>;

/// Fifteen minutes is the longest delay that fits in memory without trouble.
const LONGEST: f64 = 900.;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
fn save(d: &mut Data, key: &str, value: Value) -> StudioResult<()> {
    let mut settings = d.settings.clone();
    settings[key] = value;
    d.stores.preferences.store(&settings)?;
    d.settings = settings;
    Ok(())
}
/// Belongs to this file. The pages save their other preferences as a whole and may not know the newest ones.
pub(super) fn keep_own(before: &Value, next: &mut Value) {
    for key in ["internet", "internetGood"] {
        match (before.get(key), next.as_object_mut()) {
            (Some(value), Some(next)) => drop(next.insert(key.into(), value.clone())),
            (None, Some(next)) => drop(next.remove(key)),
            _ => {}
        }
    }
}

impl Phase6 {
    fn engine(&self, op: &str, args: Value) -> StudioResult<Value> {
        self.studio.native_gateway(op.into(), args)
    }
    fn real_lines(&self) -> bool {
        // A stand-in must never probe a person's network, even with saved settings.
        self.studio.execute(|i| Ok(matches!(i.server.controller.backend_mut(), crate::Backend::Native(_))))
            .unwrap_or(false)
    }
    fn world(&self) -> World {
        let real = self.real_lines();
        let (studio, data) = (self.studio.clone(), self.data.clone());
        World {
            engine: Arc::new(move |op, args| studio.native_gateway(op.into(), args)),
            lines: if real { Arc::new(keeper::lines_of_this_pc) } else { Arc::new(Vec::new) },
            ask: if real { Arc::new(keeper::answers) } else { Arc::new(|_, _, _| false) },
            good: Arc::new(move || {
                if let Ok(mut d) = data.lock() {
                    let good = json!({"internet":d.settings["internet"],"saved_ms":now_ms()});
                    // Losing this costs nothing but a convenience. The stream goes on.
                    let _ = save(&mut d, "internetGood", good);
                }
            }),
        }
    }
    pub(super) fn review_delay(delay: &Value) -> StudioResult<Option<f64>> {
        match delay {
            Value::Null => Ok(None),
            other => other.as_f64().filter(|s| (0. ..=LONGEST).contains(s))
                .map(Some).ok_or_else(|| "Choose a delay of up to 15 minutes.".into()),
        }
    }
    pub(super) fn begin_delay(&self, seconds: Option<f64>, kbps: Option<u64>) -> StudioResult<()> {
        if let Some(seconds) = seconds {
            self.engine("delay_begin", json!({"seconds":seconds, "video_kbps":kbps}))?;
        }
        Ok(())
    }
    pub(super) fn close_delay(&self) -> StudioResult<()> {
        self.engine("delay_close", json!({})).map(drop)
    }
    fn current_live(&self) -> StudioResult<Option<Arc<()>>> {
        Ok(self.live.lock().map_err(|_| "Output controls unavailable")?
            .as_ref().map(|guard| guard.ticket.clone()))
    }
    /// A window's output lock serializes the review, the first line and each later add.
    pub(super) fn start_one(&self, id: String, url: String, key: String, video_kbps: Option<u64>, audio_kbps: u64) -> StudioResult<()> {
        let target = Target { id, url, key, video_kbps, audio_kbps };
        let mut live = self.live.lock().map_err(|_| "Output controls unavailable")?;
        if let Some(guard) = live.as_mut() {
            return guard.add(target);
        }
        let choice = Choice::read(&self.data.lock().map_err(|_| "Settings are unavailable.")?.settings["internet"]);
        *live = Some(Guard::start(self.world(), choice, vec![target])?);
        Ok(())
    }
    pub(super) fn protected_places(&self) -> StudioResult<serde_json::Map<String, Value>> {
        let live = self.live.lock().map_err(|_| "Output controls unavailable")?;
        match live.as_ref() {
            Some(guard) => guard.view()["places"].as_object().cloned()
                .ok_or_else(|| "Studio could not read the live places.".into()),
            None => Ok(Default::default()),
        }
    }
    /// Ending a line also takes it out of the keeper. Leave the other lines alone.
    pub(super) fn end_one(&self, id: &str) -> StudioResult<()> {
        let mut live = self.live.lock().map_err(|_| "Output controls unavailable")?;
        let Some(guard) = live.as_mut() else { return Ok(()) };
        guard.remove(id)?;
        if guard.is_empty() {
            if let Some(done) = live.take() {
                done.end()?;
            }
            self.close_delay()?;
        }
        Ok(())
    }

    /// Opens a connection to every place over every line. Sends no key and no picture.
    fn try_lines(&self) -> StudioResult<Value> {
        let places: Vec<(String, String)> = {
            let d = self.data.lock().map_err(|_| "Settings are unavailable.")?;
            let on = d.destinations.iter().filter(|(_, v)| v["enabled"] == true);
            on.map(|(id, v)| (id.clone(), v["server_url"].as_str().unwrap_or_default().to_owned())).collect()
        };
        if !self.real_lines() {
            return Ok(json!({"lines":[]}));
        }
        let lines = keeper::lines_of_this_pc();
        let ask = |ip| {
            std::thread::scope(|s| {
                let asked: Vec<_> = places
                    .iter()
                    .map(|(id, url)| (id, s.spawn(move || keeper::connect_ms(url, ip, Duration::from_secs(3)))))
                    .collect();
                let answer = |(id, t): (&String, std::thread::ScopedJoinHandle<Option<u64>>)| (id.clone(), json!(t.join().ok().flatten()));
                asked.into_iter().map(answer).collect::<serde_json::Map<_, _>>()
            })
        };
        let tried: Vec<_> =
            lines.iter().map(|l| json!({"name":l.name,"phone":l.phone,"connect_ms":ask(Some(l.ip))})).collect();
        Ok(json!({"lines":tried}))
    }
    pub(super) fn internet(&self, args: &Value) -> StudioResult<Value> {
        let guard = || self.live.lock().map_err(|_| "Output controls unavailable");
        match args["action"].as_str().unwrap_or("status") {
            "status" => {
                let live = guard()?.as_ref().map(Guard::view);
                let d = self.data.lock().map_err(|_| "Settings are unavailable.")?;
                Ok(json!({"live":live,"choice":d.settings["internet"],"good":d.settings["internetGood"]}))
            }
            "lines" => {
                if !self.real_lines() {
                    return Ok(json!({"lines":[]}));
                }
                let lines: Vec<_> = keeper::lines_of_this_pc()
                    .iter()
                    .map(|l| json!({"id":l.id,"name":l.name,"phone":l.phone}))
                    .collect();
                Ok(json!({"lines":lines}))
            }
            "try" => self.try_lines(),
            "choose" => {
                let choice = Choice::read(&args["choice"]);
                let value = json!({"plan":if choice.other { "other" } else { "softer" },"line":choice.line,
                    "by_itself":choice.by_itself,"kbps":choice.kbps});
                save(&mut *self.data.lock().map_err(|_| "Settings are unavailable.")?, "internet", value.clone())?;
                Ok(json!({"choice":value}))
            }
            "use_good" => {
                let mut d = self.data.lock().map_err(|_| "Settings are unavailable.")?;
                let good = d.settings["internetGood"]["internet"].clone();
                if d.settings.get("internetGood").is_none() {
                    return Err("There is no saved setup yet. Studio saves one after 10 calm minutes live.".into());
                }
                save(&mut d, "internet", good.clone())?;
                Ok(json!({"choice":good}))
            }
            action @ ("back" | "stay" | "again") => {
                let guard = guard()?;
                let guard = guard.as_ref().ok_or("You are not live.")?;
                match action {
                    "back" => guard.go_back(),
                    "stay" => guard.stay(),
                    _ => guard.again(args["id"].as_str().ok_or("Choose a place.")?),
                }
                Ok(json!({}))
            }
            _ => Err("Studio does not know this internet setting.".into()),
        }
    }

    /// The picture that viewers see while they wait. The page draws it.
    fn card_file(&self, picture: &Value) -> StudioResult<Option<PathBuf>> {
        use base64::Engine;
        let Some(text) = picture.as_str() else { return Ok(None) };
        if text.len() > 12_000_000 {
            return Err("This card is too large.".into());
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| "This card could not be read.")?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("This card could not be read.".into());
        }
        let folder = crate::artifact_dir(&self.root);
        let file = folder.join("delay-card.png");
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, bytes)).map_err(|_| "This card could not be saved.")?;
        Ok(Some(file))
    }
    pub(super) fn stream_delay(&self, args: &Value) -> StudioResult<Value> {
        let seconds = || {
            let s = args["seconds"].as_f64().filter(|s| (0. ..=LONGEST).contains(s));
            s.map(|s| json!({"seconds":s})).ok_or("Choose a delay of up to 15 minutes.")
        };
        match args["action"].as_str().unwrap_or("status") {
            "status" => self.engine("delay_status", json!({})),
            "card" => {
                let file = self.card_file(&args["picture"])?;
                let rate = self.card_rate(&args["bitrate_kbps"])?;
                self.engine("delay_card", json!({"file":file,"video_kbps":rate}))
            }
            "set" => self.engine("delay_set", seconds()?),
            "hide_last" => self.engine("delay_hide_last", seconds()?),
            "hide_all" => self.engine("delay_hide_all", json!({})),
            "pause" => self.engine("delay_pause", seconds()?),
            "resume" => self.engine("delay_resume", json!({})),
            "finish" => {
                let _output = self.output_lock.lock().map_err(|_| "Output controls unavailable")?;
                let ticket = self.current_live()?.ok_or("You are not live.")?;
                let rest = self.engine("delay_finish", json!({}))?;
                let own = self.clone();
                std::thread::Builder::new()
                    .name("last-viewers".into())
                    .spawn(move || own.end_when_seen(ticket))
                    .map_err(|_| "Studio could not wait for the viewers. Press End now when they have seen everything.")?;
                Ok(rest)
            }
            "end_now" => {
                let _output = self.output_lock.lock().map_err(|_| "Output controls unavailable")?;
                self.engine("delay_end_now", json!({}))?;
                self.stop_destinations(&json!({}))
            }
            _ => Err("Studio does not know this delay setting.".into()),
        }
    }
    /// Ends the stream after the viewers have seen the last moment, also when no window is open.
    fn end_when_seen(&self, ticket: Arc<()>) {
        // Longer than the longest delay. After that something is wrong, and only a person ends a stream.
        for _ in 0..(2 * (LONGEST as usize + 60)) {
            std::thread::sleep(Duration::from_millis(500));
            let Ok(_output) = self.output_lock.lock() else { return };
            let Ok(Some(live)) = self.current_live() else { return };
            if !Arc::ptr_eq(&live, &ticket) {
                return;
            }
            let Ok(state) = self.engine("delay_status", json!({})) else { return };
            // Ended by hand, or the person changed their mind.
            let (true, Some(rest)) = (state["on"] == true, state["rest_s"].as_f64()) else { return };
            if rest <= 0. {
                let _ = self.stop_destinations(&json!({}));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio() -> (tempfile::TempDir, StudioState, Phase6) {
        let folder = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let phase = Phase6::new(studio.clone(), folder.path().into());
        (folder, studio, phase)
    }
    #[test]
    fn a_choice_outlives_other_preferences_and_a_restart() {
        let (folder, studio, s) = studio();
        let mut page = s.request("settings", Value::Null).unwrap();
        let chosen = s.request("internet", json!({"action":"choose","choice":{"plan":"other","kbps":2500,"line":"{x}"}})).unwrap();
        assert_eq!(chosen["choice"], json!({"plan":"other","kbps":2500,"line":"{x}","by_itself":false}));
        // A page that knows nothing of it saves its own preferences.
        page["layout"]["left"] = json!(300);
        page["internet"] = json!({"plan":"softer"});
        page["internetGood"] = json!("odd");
        s.request("settings", page).unwrap();
        let next = Phase6::new(studio.clone(), folder.path().into());
        let status = next.request("internet", Value::Null).unwrap();
        assert!(status["choice"] == chosen["choice"] && status["live"].is_null() && status["good"].is_null(), "{status}");
        assert!(next.request("internet", json!({"action":"use_good"})).unwrap_err().contains("no saved setup"));
        for action in ["back", "stay", "again"] {
            assert!(next.request("internet", json!({"action":action,"id":"x"})).unwrap_err().contains("not live"));
        }
        studio.shutdown().unwrap();
    }
    #[test]
    fn a_calm_stream_is_remembered_without_keys() {
        let (_folder, studio, s) = studio();
        s.request("internet", json!({"action":"choose","choice":{"plan":"other"}})).unwrap();
        (s.world().good)();
        s.request("internet", json!({"action":"choose","choice":{}})).unwrap();
        let back = s.request("internet", json!({"action":"use_good"})).unwrap();
        assert_eq!(back["choice"]["plan"], "other");
        let status = s.request("internet", json!({})).unwrap();
        assert_eq!(status["good"].as_object().unwrap().keys().collect::<Vec<_>>(), ["internet", "saved_ms"]);
        studio.shutdown().unwrap();
    }
    #[test]
    fn a_stream_starts_shows_itself_and_ends() {
        let (_folder, studio, s) = studio();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("rtmp://127.0.0.1:{}/live", server.local_addr().unwrap().port());
        let v = s.request("destination_save", json!({"name":"Test","server_url":url,"stream_key":"secret-guard-key"})).unwrap();
        let (id, revision) = (v["targets"][0]["id"].clone(), v["targets"][0]["revision"].clone());
        let review = json!([{"id":id,"revision":revision}]);
        for odd in [json!(901), json!(-1), json!("10")] {
            let problem = s.request("destination_start", json!({"expected":review,"delay_s":odd})).unwrap_err();
            assert!(problem.contains("15 minutes"), "{problem}");
        }
        let live = s.request("destination_start", json!({"expected":review})).unwrap();
        assert_eq!(live["active"], json!([id]));
        assert!(s.request("destination_start", json!({"expected":review})).is_err(), "twice");
        let view = s.request("internet", json!({})).unwrap();
        assert_eq!(view["live"]["places"][id.as_str().unwrap()]["now"], "connecting", "{view}");
        assert!(!view.to_string().contains("secret") && !view.to_string().contains("127.0"));
        for _ in 0..2 {
            let ended = s.request("destination_stop", json!({})).unwrap();
            assert_eq!(ended["active"], json!([]));
        }
        assert!(s.request("internet", json!({})).unwrap()["live"].is_null());
        studio.shutdown().unwrap();
    }
    #[test]
    fn a_card_is_a_picture() {
        use base64::Engine;
        let (folder, studio, s) = studio();
        let text = |b: &[u8]| json!({"action":"card","picture":base64::engine::general_purpose::STANDARD.encode(b)});
        assert!(s.request("stream_delay", text(b"MZ not a picture")).is_err());
        assert!(s.request("stream_delay", json!({"action":"card","picture":"%%"})).is_err());
        s.request("stream_delay", text(b"\x89PNG\r\n\x1a\nrest")).unwrap();
        assert!(crate::artifact_dir(folder.path()).join("delay-card.png").is_file());
        assert!(s.request("stream_delay", json!({"action":"set","seconds":1e9})).is_err());
        studio.shutdown().unwrap();
    }
}
