//! A pretend engine and pretend lines. Time passes by moving the clock, so ten minutes take a second or two.
use super::*;
use std::collections::BTreeSet;

const HOME: &str = "10.0.0.2";
const PHONE: &str = "10.0.0.3";

#[derive(Default)]
struct Fake {
    /// Id, turn, line, address, bytes, how it stands.
    places: BTreeMap<String, (u64, i64, Option<String>, u64, &'static str)>,
    connects: Vec<Value>,
    ends: Vec<Value>,
    /// Nothing gets through here, and nobody says so.
    silent: BTreeSet<String>,
    /// Answers, and then hangs up.
    hangs_up: bool,
    refuses_to_begin: bool,
    held: bool,
    late: u64,
    drawn: u64,
    phone: bool,
    good: usize,
    asked: Vec<(String, Option<IpAddr>)>,
}
fn on(ip: &Option<String>, dead: &BTreeSet<String>) -> bool {
    !dead.contains(ip.as_deref().unwrap_or(HOME))
}
impl Fake {
    fn engine(&mut self, op: &str, args: Value) -> Result<Value, String> {
        let id = args["id"].as_str().unwrap_or("").to_owned();
        match op {
            "line_connect" => {
                self.connects.push(args.clone());
                if self.refuses_to_begin && id == "b" {
                    return Err("The engine said no.".into());
                }
                let ip = args["bind_ip"].as_str().map(str::to_owned);
                let link = match (on(&ip, &self.silent), self.hangs_up) {
                    (true, false) => "up",
                    (true, true) => "down",
                    _ => "connecting",
                };
                self.places.insert(id, (args["turn"].as_u64().unwrap(), args["line"].as_i64().unwrap(), ip, 0, link));
            }
            "line_end" => {
                self.places.remove(&id);
                self.ends.push(args);
            }
            "line_state" => {
                self.drawn += 15;
                let mut all = json!({});
                for (id, p) in &mut self.places {
                    if p.4 == "up" && on(&p.2, &self.silent) {
                        p.3 += 250_000;
                    }
                    all[id] = json!({"turn":p.0,"line":p.1,"link":p.4,"bytes":p.3,"held_back":self.held,"softer":self.held});
                }
                return Ok(json!({"places":all,"drawn":self.drawn,"late":self.late}));
            }
            _ => panic!("{op}"),
        }
        Ok(json!({}))
    }
    fn lines(&self) -> Vec<Line> {
        let line = |id: &str, name: &str, phone, ip: &str| Line { id: id.into(), name: name.into(), phone, ip: ip.parse().unwrap() };
        let mut all = vec![line("{home}", "Network cable", false, HOME)];
        if self.phone {
            all.push(line("{phone}", "Phone by cable", true, PHONE));
        }
        all
    }
}
struct Stage {
    fake: Arc<Mutex<Fake>>,
    work: Work,
}
fn world(fake: &Arc<Mutex<Fake>>) -> World {
    let (a, b, c, d) = (fake.clone(), fake.clone(), fake.clone(), fake.clone());
    World {
        engine: Arc::new(move |op, args| a.lock().unwrap().engine(op, args)),
        lines: Arc::new(move || b.lock().unwrap().lines()),
        ask: Arc::new(move |url, ip, _| {
            let mut fake = c.lock().unwrap();
            fake.asked.push((url.into(), ip));
            on(&ip.map(|ip| ip.to_string()), &fake.silent)
        }),
        good: Arc::new(move || d.lock().unwrap().good += 1),
    }
}
fn targets(url: &str) -> Vec<Target> {
    ["a", "b"].iter().map(|id| Target { id: id.to_string(), url: url.into(), key: "sk_secret".into(), video_kbps: None, audio_kbps: 160 }).collect()
}
fn other() -> Choice {
    Choice { other: true, ..Choice::default() }
}
impl Stage {
    fn new(choice: Choice, url: &str) -> Self {
        let fake = Arc::new(Mutex::new(Fake { phone: true, ..Fake::default() }));
        let mut work = Work::new(world(&fake), choice, targets(url));
        work.begin().unwrap();
        Self { fake, work }
    }
    /// Lets time pass. Returns after how long `stop` was true.
    fn until(&mut self, seconds: f64, stop: impl Fn(&Value) -> bool) -> Option<f64> {
        for n in 0..(seconds * 2.0) as usize {
            self.work.since = self.work.since.checked_sub(STEP).unwrap();
            self.work.step();
            // The questions run on threads of their own. Each holds on to `ask` until it has answered.
            let asked = std::time::Instant::now();
            while Arc::strong_count(&self.work.world.ask) > 1 {
                assert!(asked.elapsed() < Duration::from_secs(60), "a question never ended");
                std::thread::sleep(Duration::from_micros(200));
            }
            let view = self.work.view();
            assert!(!view.to_string().contains("secret") && !view.to_string().contains("10.0.0"), "{view}");
            if stop(&view) {
                return Some(n as f64 / 2.0);
            }
        }
        None
    }
    fn pass(&mut self, seconds: f64) {
        self.until(seconds, |_| false);
    }
}

#[test]
fn the_phone_takes_over_and_the_way_back_is_one_press() {
    let mut s = Stage::new(other(), "rtmps://live.example/app");
    s.pass(10.0);
    assert_eq!(s.work.view()["word"], "fine");
    assert_eq!(s.work.view()["other_ready"], true);
    let first = s.fake.lock().unwrap().connects.clone();
    assert!(first.len() == 2 && first.iter().all(|c| c["bind_ip"] == HOME && c.get("video_kbps").is_none()));

    s.fake.lock().unwrap().silent.insert(HOME.into());
    let moved = s.until(20.0, |v| v["places"]["a"]["over"] == "Phone by cable" && v["places"]["a"]["now"] == "sending");
    let all = s.until(30.0, |v| v["places"]["b"]["over"] == "Phone by cable" && v["places"]["b"]["now"] == "sending");
    eprintln!("first place after {moved:?} s, second {all:?} s later");
    assert!(moved.is_some_and(|t| t <= 10.0) && all.is_some_and(|t| t <= 20.0));
    s.pass(2.0);
    let view = s.work.view();
    assert!(view["word"] == "on_other" && view["over"] == "Phone by cable", "{view}");
    let over = s.fake.lock().unwrap().connects.last().unwrap().clone();
    assert!(over["bind_ip"] == PHONE && over["video_kbps"] == 3_000 && over["line"] == 1);

    s.fake.lock().unwrap().silent.clear();
    let offered = s.until(200.0, |v| v["word"] == "main_back").unwrap();
    assert!((115.0..140.0).contains(&offered), "{offered}");
    s.pass(60.0);
    assert_eq!(s.work.view()["places"]["a"]["line"], 1, "nobody pressed");
    s.work.grant(Wish::Back);
    assert!(s.until(60.0, |v| v["word"] == "fine" && v["places"]["a"]["line"] == 0 && v["places"]["b"]["line"] == 0).is_some());
    assert_eq!(s.fake.lock().unwrap().good, 0);
    s.pass(620.0);
    assert_eq!(s.fake.lock().unwrap().good, 1, "ten calm minutes are remembered once");
}

#[test]
fn without_a_yes_nothing_touches_the_other_line() {
    let mut s = Stage::new(Choice::default(), "rtmps://live.example/app");
    s.pass(5.0);
    s.fake.lock().unwrap().silent.insert(HOME.into());
    assert!(s.until(20.0, |v| v["places"]["a"]["now"] == "trying").is_some());
    s.pass(60.0);
    {
        let fake = s.fake.lock().unwrap();
        assert!(fake.connects.iter().all(|c| c.get("bind_ip").is_none() && c["line"] == 0));
        assert!(!fake.asked.is_empty() && fake.asked.iter().all(|(_, ip)| ip.is_none()));
    }
    s.fake.lock().unwrap().silent.clear();
    let back = s.until(30.0, |v| v["places"]["a"]["now"] == "sending");
    assert!(back.is_some_and(|t| t <= 12.0), "{back:?}");
}

#[test]
fn a_place_that_hangs_up_is_asked_at_its_second_address() {
    let mut s = Stage::new(other(), "rtmps://a.rtmps.youtube.com/live2");
    s.pass(3.0);
    {
        let mut fake = s.fake.lock().unwrap();
        fake.connects.clear();
        fake.places.values_mut().for_each(|p| p.4 = "down");
    }
    s.pass(4.0);
    let fake = s.fake.lock().unwrap();
    assert!(fake.connects.len() >= 2);
    for c in &fake.connects[..2] {
        assert_eq!(c["server_url"], "rtmps://b.rtmps.youtube.com/live2?backup=1");
        assert_eq!(c["bind_ip"], HOME, "the line did nothing wrong");
    }
}

#[test]
fn a_phone_that_comes_later_is_used() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut work = Work::new(world(&fake), other(), targets("rtmp://live.example/app"));
    work.begin().unwrap();
    let mut s = Stage { fake, work };
    s.pass(5.0);
    assert_eq!(s.work.view()["lines"][1]["up"], false);
    s.fake.lock().unwrap().phone = true;
    s.pass(5.0);
    assert_eq!(s.work.view()["lines"][1], json!({"name":"Phone by cable","up":true,"phone":true}));
    s.fake.lock().unwrap().silent.insert(HOME.into());
    assert!(s.until(15.0, |v| v["places"]["a"]["line"] == 1).is_some());
    // Pulled out again: back to the main line as soon as that answers.
    s.fake.lock().unwrap().silent.clear();
    s.fake.lock().unwrap().phone = false;
    assert!(s.until(25.0, |v| v["places"]["a"]["line"] == 0 && v["places"]["a"]["now"] == "sending").is_some());
}

#[test]
fn a_weak_signal_is_said_soon_and_not_for_a_moment() {
    let mut s = Stage::new(Choice::default(), "rtmp://live.example/app");
    s.pass(5.0);
    s.fake.lock().unwrap().held = true;
    s.pass(1.5);
    s.fake.lock().unwrap().held = false;
    assert_eq!(s.until(10.0, |v| v["word"] == "weak"), None, "one short moment");
    s.fake.lock().unwrap().held = true;
    let said = s.until(10.0, |v| v["word"] == "weak" && v["places"]["a"]["now"] == "weak").unwrap();
    assert!(said <= 4.0, "{said}");
    s.fake.lock().unwrap().held = false;
    let gone = s.until(30.0, |v| v["word"] == "fine").unwrap();
    assert!((5.0..=12.0).contains(&gone), "{gone}");
    // The PC cannot follow. The line is not to blame.
    for _ in 0..10 {
        s.fake.lock().unwrap().late += 5;
        s.pass(0.5);
    }
    assert_eq!(s.work.view()["word"], "pc_busy");
}

#[test]
fn a_stream_begins_whole_or_not_at_all_and_ends_at_once() {
    let fake = Arc::new(Mutex::new(Fake { refuses_to_begin: true, ..Fake::default() }));
    let problem = Guard::start(world(&fake), other(), targets("rtmp://live.example/app")).err().unwrap();
    assert_eq!(problem, "The engine said no.");
    assert!(fake.lock().unwrap().places.is_empty() && fake.lock().unwrap().ends.len() == 2);

    fake.lock().unwrap().refuses_to_begin = false;
    let guard = Guard::start(world(&fake), other(), targets("rtmp://live.example/app")).unwrap();
    let begun = Instant::now();
    while guard.view()["places"]["b"]["now"] != "sending" {
        assert!(begun.elapsed() < Duration::from_secs(30), "{}", guard.view());
        std::thread::sleep(Duration::from_millis(50));
    }
    let begun = Instant::now();
    guard.end().unwrap();
    // Far more than it needs. A PC that is busy with other work is no fault.
    assert!(begun.elapsed() < Duration::from_secs(5), "{:?}", begun.elapsed());
    let count = {
        let fake = fake.lock().unwrap();
        assert!(fake.places.is_empty() && fake.ends[2..].iter().all(|e| e["gently"] == true) && fake.ends.len() == 4);
        fake.connects.len()
    };
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(fake.lock().unwrap().connects.len(), count, "nobody connects after the end");
}

#[test]
fn odd_settings_become_the_careful_choice() {
    for odd in [json!(null), json!({}), json!({"plan":"relay","by_itself":"yes","kbps":9e9}), json!({"plan":true,"line":"","kbps":10})] {
        assert_eq!(Choice::read(&odd), Choice::default(), "{odd}");
    }
    let wanted = Choice { other: true, line: Some("{x}".into()), by_itself: true, kbps: 2_500 };
    assert_eq!(Choice::read(&json!({"plan":"other","line":"{x}","by_itself":true,"kbps":2500})), wanted);
}

#[test]
fn addresses_are_read_as_the_engine_reads_them() {
    for (url, host, port) in [
        ("rtmp://live.example/app", "live.example", 1935),
        ("rtmps://live.example/app", "live.example", 443),
        ("rtmp://127.0.0.1:1999/live", "127.0.0.1", 1999),
        ("rtmp://[::1]:1999/live", "::1", 1999),
        ("RTMPS://[2001:db8::1]/live", "2001:db8::1", 443),
    ] {
        assert_eq!(host_and_port(url), Some((host.to_owned(), port)), "{url}");
    }
    assert!(host_and_port("live.example/app").is_none() && host_and_port("rtmp://x:99999/a").is_none());
    assert_eq!(second_address("rtmp://a.rtmp.youtube.com/live2/").as_deref(), Some("rtmp://b.rtmp.youtube.com/live2?backup=1"));
    for other in ["rtmps://b.rtmps.youtube.com/live2?backup=1", "rtmps://a.rtmps.youtube.com.evil.example/live2", "rtmp://live.example/live2"] {
        assert_eq!(second_address(other), None);
    }
}

#[test]
fn a_question_leaves_over_the_chosen_line() {
    let place = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = place.local_addr().unwrap().port();
    let url = format!("rtmp://127.0.0.1:{port}/live");
    let second = Duration::from_secs(1);
    for ip in ["127.0.0.2", "127.0.0.3"] {
        assert!(answers(&url, Some(ip.parse().unwrap()), second));
        assert_eq!(place.accept().unwrap().1.ip().to_string(), ip);
    }
    assert!(answers(&url, None, second));
    // An address that this PC does not have.
    assert!(!answers(&url, Some("203.0.113.5".parse().unwrap()), second));
    drop(place);
    let begun = Instant::now();
    assert!(!answers(&url, Some("127.0.0.2".parse().unwrap()), second));
    assert!(begun.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_lines_of_this_pc_can_be_told_apart() {
    let lines = lines_of_this_pc();
    let names: BTreeSet<_> = lines.iter().map(|l| &l.name).collect();
    let ids: BTreeSet<_> = lines.iter().map(|l| &l.id).collect();
    assert!(names.len() == lines.len() && ids.len() == lines.len());
    assert!(lines.iter().all(|l| !l.name.is_empty() && !l.ip.is_loopback()));
    // Only how many. What they are called is nobody's business here.
    eprintln!("{} lines lead to the internet", lines.len());
}
