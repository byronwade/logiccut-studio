//! Keeps every place connected while the person is live.
//!
//! `lines.rs` decides, the engine connects, and this file is between them: it knows the internet lines of this
//! PC, asks places whether they answer, and tells the pages what happens. It works on a thread of its own, so
//! neither a dead line nor a busy window can hold it up. Only a person ends a stream.
#[path = "lines.rs"]
mod lines;

use lines::{Do, Keeper, Link, Ms, Now, Plan, Seen, Word};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Condvar, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

const STEP: Duration = Duration::from_millis(500);
/// A setup that ran this long without trouble is worth keeping.
const GOOD: Ms = 10 * 60_000;
/// Windows lets an unused mobile line fall asleep. A look now and then keeps it awake, and shows that it works.
const AWAKE: Ms = 60_000;

/// One way from this PC to the internet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Stays the same when the address changes.
    pub id: String,
    pub name: String,
    pub phone: bool,
    pub ip: IpAddr,
}

/// What the person chose under "If the internet gets weak".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Use the other line when the main one fails.
    pub other: bool,
    /// Which one. Without a choice it is the next one that Windows lists.
    pub line: Option<String>,
    /// Change back without asking.
    pub by_itself: bool,
    /// How much picture the other line gets.
    pub kbps: u64,
}
impl Default for Choice {
    fn default() -> Self {
        Self { other: false, line: None, by_itself: false, kbps: 3_000 }
    }
}
impl Choice {
    /// Anything that is missing or odd becomes the careful answer: nothing leaves over a line that costs money
    /// unless the person said so.
    pub fn read(saved: &Value) -> Self {
        let own = Self::default();
        Self {
            other: saved["plan"] == "other",
            line: saved["line"].as_str().filter(|s| !s.is_empty() && s.len() <= 80).map(str::to_owned),
            by_itself: saved["by_itself"] == true,
            kbps: saved["kbps"].as_u64().filter(|k| (500..=20_000).contains(k)).unwrap_or(own.kbps),
        }
    }
}

/// A place to send to.
#[derive(Clone)]
pub struct Target {
    pub id: String,
    pub url: String,
    pub key: String,
    pub video_kbps: Option<u64>,
    pub audio_kbps: u64,
}

type LineProbe = Arc<dyn Fn(&str, Option<IpAddr>, Duration) -> bool + Send + Sync>;
type ProbeAnswer = (u32, usize, bool);
type Engine = Arc<dyn Fn(&str, Value) -> Result<Value, String> + Send + Sync>;
/// How the program reaches everything around it. The tests bring their own.
#[derive(Clone)]
pub struct World {
    pub engine: Engine,
    /// The lines of this PC, the one that Windows prefers first.
    pub lines: Arc<dyn Fn() -> Vec<Line> + Send + Sync>,
    /// Does this place answer over this line?
    pub ask: LineProbe,
    /// Called once, when everything has been well for a good while.
    pub good: Arc<dyn Fn() + Send + Sync>,
}

enum Wish {
    Back,
    Stay,
    Again(u32),
}
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    wishes: Mutex<Vec<Wish>>,
    wake: Condvar,
}

/// The stream, as long as it lives. Dropping it lets go of every place.
pub struct Guard {
    shared: Arc<Shared>,
    // The keeper, the slot map and a connect/end form a single operation.
    // This is never held by an external network probe or the thread joining us.
    work: Arc<Mutex<Work>>,
    thread: Option<JoinHandle<()>>,
    engine: Engine,
    ids: Vec<String>,
    pub ticket: Arc<()>,
}
impl Guard {
    /// Connects every place. If the engine refuses one, none stays connected.
    pub fn start(world: World, choice: Choice, targets: Vec<Target>) -> Result<Self, String> {
        let engine = world.engine.clone();
        let ids: Vec<_> = targets.iter().map(|t| t.id.clone()).collect();
        let mut work = Work::new(world, choice, targets);
        if let Err(problem) = work.begin() {
            for id in &ids {
                let _ = engine("line_end", json!({"id":id,"gently":false}));
            }
            return Err(problem);
        }
        let shared = Arc::new(Shared::default());
        let work = Arc::new(Mutex::new(work));
        let running = work.clone();
        let own = shared.clone();
        let thread = std::thread::Builder::new()
            .name("stream-lines".into())
            .spawn(move || Work::run(&running, &own))
            .map_err(|_| "Studio could not watch the stream. Try again.".to_string());
        let mut guard = Self { shared, work, thread: None, engine, ids, ticket: Arc::new(()) };
        guard.thread = Some(thread?);
        Ok(guard)
    }
    pub fn view(&self) -> Value {
        self.work.lock().map(|work| work.view()).unwrap_or_default()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    pub fn add(&mut self, target: Target) -> Result<(), String> {
        if self.ids.iter().any(|id| id == &target.id) {
            return Err("This place is already on.".into());
        }
        let id = target.id.clone();
        self.work.lock().map_err(|_| "Output controls unavailable")?.include(target)?;
        self.ids.push(id);
        Ok(())
    }
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        if !self.ids.iter().any(|x| x == id) {
            return Ok(());
        }
        let mut work = self.work.lock().map_err(|_| "Output controls unavailable")?;
        (self.engine)("line_end", json!({"id":id,"gently":true}))?;
        work.forget(id);
        self.ids.retain(|x| x != id);
        Ok(())
    }
    /// Change back to the main internet, one place after the other.
    pub fn go_back(&self) {
        self.wish(Wish::Back);
    }
    /// Do not offer that again until it has failed once more.
    pub fn stay(&self) {
        self.wish(Wish::Stay);
    }
    pub fn again(&self, id: &str) {
        let slot = self.work.lock().ok().and_then(|work| {
            work.places.iter().find(|p| p.target.id == id).map(|p| p.slot)
        });
        if let Some(slot) = slot {
            self.wish(Wish::Again(slot));
        }
    }
    fn wish(&self, wish: Wish) {
        if let Ok(mut all) = self.shared.wishes.lock() {
            all.push(wish);
        }
        self.shared.wake.notify_all();
    }
    /// The person pressed End. What is on its way still arrives.
    pub fn end(mut self) -> Result<(), String> {
        self.let_go(true)
    }
    fn let_go(&mut self, gently: bool) -> Result<(), String> {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // Only now can nobody connect a place again.
        let mut problems = vec![];
        self.ids.retain(|id| match (self.engine)("line_end", json!({"id":id,"gently":gently})) {
            Ok(_) => false,
            Err(problem) => {
                problems.push(problem);
                true
            }
        });
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.let_go(false);
    }
}

struct Place {
    // Never reuse a slot. An old reply cannot go to a removed or re-added place.
    slot: u32,
    target: Target,
    turn: u32,
    line: usize,
    /// It has stood on this line before, so a break is news about the place too.
    stood: bool,
    /// Uses the second address that some places have.
    second: bool,
    /// The engine did not even begin with this turn.
    failed: bool,
    link: Link,
    seen: Value,
    /// Until when the pages call it weak. Short enough to be true, long enough not to flicker.
    weak_from: Option<Ms>,
    weak_until: Ms,
}
struct Work {
    world: World,
    choice: Choice,
    keeper: Keeper,
    since: Instant,
    places: Vec<Place>,
    next_slot: u32,
    /// What each line of the keeper is. The first is the main one.
    known: Vec<Option<Line>>,
    up: Vec<bool>,
    looked: Ms,
    answers: (mpsc::Sender<ProbeAnswer>, mpsc::Receiver<ProbeAnswer>),
    awake: Ms,
    other_ready: Option<bool>,
    frames: Vec<(Ms, u64, u64)>,
    told_good: bool,
}
impl Work {
    fn new(world: World, choice: Choice, targets: Vec<Target>) -> Self {
        let plan = if choice.other { Plan::OtherLine } else { Plan::Softer };
        let count = if choice.other { 2 } else { 1 };
        let mut keeper = Keeper::new(plan, count);
        keeper.by_itself = choice.by_itself;
        Self {
            world,
            choice,
            keeper,
            since: Instant::now(),
            next_slot: targets.len() as u32,
            places: targets.into_iter().enumerate().map(|(slot, target)| Self::place(slot as u32, target)).collect(),
            known: vec![None; count],
            up: vec![true; count],
            looked: Ms::MIN / 2,
            answers: mpsc::channel(),
            awake: 0,
            other_ready: None,
            frames: vec![],
            told_good: false,
        }
    }
    fn place(slot: u32, target: Target) -> Place {
        Place {
            slot,
            target,
            turn: 1,
            line: 0,
            stood: false,
            second: false,
            failed: false,
            link: Link::Connecting,
            seen: Value::Null,
            weak_from: None,
            weak_until: 0,
        }
    }
    fn at(&self, slot: u32) -> Option<usize> {
        self.places.iter().position(|p| p.slot == slot)
    }
    fn include(&mut self, target: Target) -> Result<(), String> {
        let slot = self.next_slot;
        self.next_slot = slot.checked_add(1).ok_or("Start a new session before adding a place.")?;
        let now = self.now();
        self.look_at_lines(now);
        let Do::Connect { line, turn, .. } = self.keeper.add(now, slot) else {
            self.keeper.remove(slot);
            return Err("Studio could not start this place.".into());
        };
        let n = self.places.len();
        self.places.push(Self::place(slot, target));
        if let Err(error) = self.connect(n, line, turn) {
            let id = self.places[n].target.id.clone();
            let _ = (self.world.engine)("line_end",json!({"id":id,"gently":false}));
            self.forget(&id);
            return Err(error);
        }
        Ok(())
    }
    fn forget(&mut self, id: &str) {
        if let Some(index) = self.places.iter().position(|p| p.target.id == id) {
            self.keeper.remove(self.places.remove(index).slot);
        }
    }
    fn now(&self) -> Ms {
        self.since.elapsed().as_millis() as Ms
    }
    fn begin(&mut self) -> Result<(), String> {
        let now = self.now();
        self.look_at_lines(now);
        for i in 0..self.places.len() {
            if let Do::Connect { line, turn, .. } = self.keeper.add(now, self.places[i].slot) {
                self.connect(i, line, turn)?;
            }
        }
        Ok(())
    }
    fn run(running: &Mutex<Self>, shared: &Shared) {
        let mut pending = Vec::new();
        while !shared.stop.load(Ordering::Acquire) {
            {
                let Ok(mut work) = running.lock() else { return };
                if shared.stop.load(Ordering::Acquire) {
                    break;
                }
                for wish in pending.drain(..) {
                    work.grant(wish);
                }
                work.step();
            }
            let Ok(wishes) = shared.wishes.lock() else { return };
            let wait = |w: &mut Vec<Wish>| w.is_empty() && !shared.stop.load(Ordering::Acquire);
            let Ok((mut wishes, _)) = shared.wake.wait_timeout_while(wishes, STEP, wait) else { return };
            std::mem::swap(&mut pending, &mut *wishes);
        }
    }
    fn grant(&mut self, wish: Wish) {
        match wish {
            Wish::Back => self.keeper.go_back(),
            Wish::Stay => self.keeper.stay(),
            Wish::Again(id) => {
                let now = self.now();
                if let Some(todo) = self.keeper.again(now, id) {
                    self.act(todo, now);
                }
            }
        }
    }

    /// The main line is the one that Windows prefers when the stream begins. It stays the main one, even if a
    /// phone becomes Windows' favorite later.
    fn look_at_lines(&mut self, now: Ms) {
        if !self.choice.other || now - self.looked < 2_000 {
            return;
        }
        self.looked = now;
        let found = (self.world.lines)();
        for n in 0..self.known.len() {
            let taken = |l: &Line| self.known.iter().enumerate().any(|(m, k)| m != n && k.as_ref().is_some_and(|k| k.id == l.id));
            let line = match &self.known[n] {
                Some(known) => found.iter().find(|l| l.id == known.id),
                None if n == 0 => found.iter().find(|l| Some(&l.id) != self.choice.line.as_ref()),
                None => {
                    let wanted = |l: &&Line| self.choice.line.as_ref().is_none_or(|id| *id == l.id);
                    found.iter().filter(wanted).find(|l| !taken(l))
                }
            }
            .cloned();
            self.up[n] = line.is_some();
            if line.is_some() {
                self.known[n] = line;
            } else if n > 0 {
                self.other_ready = None;
            }
        }
    }
    fn ip(&self, line: usize) -> Option<IpAddr> {
        self.known.get(line)?.as_ref().map(|l| l.ip)
    }

    fn step(&mut self) {
        self.look_at_lines(self.now());
        let told = (self.world.engine)("line_state", json!({})).unwrap_or(Value::Null);
        let now = self.now();
        while let Ok((place, line, ok)) = self.answers.1.try_recv() {
            if self.at(place).is_none() {
                continue;
            }
            if line > 0 {
                self.other_ready = Some(ok);
            }
            self.keeper.probed(now, place, line, ok);
        }
        let mut seen = vec![];
        for p in &mut self.places {
            let state = &told["places"][&p.target.id];
            let mine = state["turn"].as_u64() == Some(u64::from(p.turn));
            p.link = match state["link"].as_str() {
                _ if p.failed => Link::Down,
                Some("up") if mine => Link::Up,
                Some("refused") if mine => Link::Refused,
                Some("down") if mine => Link::Down,
                Some(_) if mine => Link::Connecting,
                // The engine lost it, or did not answer. Without news the keeper waits a moment and tries again.
                _ if told["places"].is_object() => Link::Down,
                _ => p.link,
            };
            p.stood |= p.link == Link::Up;
            let held = mine && state["held_back"] == true;
            if held && p.link == Link::Up {
                if now - *p.weak_from.get_or_insert(now) >= 3_000 {
                    p.weak_until = now + 10_000;
                }
            } else {
                p.weak_from = None;
            }
            p.seen = if mine { state.clone() } else { Value::Null };
            seen.push(Seen {
                place: p.slot,
                turn: p.turn,
                link: p.link,
                bytes: state["bytes"].as_u64().unwrap_or(0),
                held_back: held,
            });
        }
        let busy = self.busy(now, &told);
        let up = self.up.clone();
        for todo in self.keeper.tick(now, &up, &seen, busy) {
            self.act(todo, now);
        }
        if self.choice.other && self.up.get(1) == Some(&true) && now >= self.awake && !self.places.is_empty() {
            self.awake = now + AWAKE;
            self.ask(self.places[0].slot, 1);
        }
        if !self.told_good && self.keeper.settled(now, GOOD) {
            self.told_good = true;
            (self.world.good)();
        }
    }
    /// More than one picture in ten came too late: the PC is the problem, not the line.
    fn busy(&mut self, now: Ms, told: &Value) -> bool {
        if let (Some(drawn), Some(late)) = (told["drawn"].as_u64(), told["late"].as_u64()) {
            self.frames.push((now, drawn, late));
            self.frames.retain(|f| now - f.0 <= 5_000);
        }
        match (self.frames.first(), self.frames.last()) {
            (Some(a), Some(b)) if b.1 > a.1 + 60 => b.2.saturating_sub(a.2) * 10 > b.1 - a.1,
            _ => false,
        }
    }
    fn act(&mut self, todo: Do, _now: Ms) {
        match todo {
            Do::Probe { place, line } => self.ask(place, line),
            Do::Rest { place } => {
                let Some(i) = self.at(place) else { return };
                let id = self.places[i].target.id.clone();
                let _ = (self.world.engine)("line_end", json!({"id":id,"gently":false}));
            }
            Do::Connect { place, line, turn } => {
                // The keeper hears of a failure like of any other, and tries again later.
                if let Some(i) = self.at(place) {
                    let _ = self.connect(i, line, turn);
                }
            }
        }
    }
    fn ask(&self, place: u32, line: usize) {
        let Some(i) = self.at(place) else { return };
        let (url, ip) = (self.places[i].target.url.clone(), self.ip(line));
        let (ask, to, long) = (self.world.ask.clone(), self.answers.0.clone(), self.keeper.rules.probe);
        let run = move || {
            let _ = to.send((place, line, ask(&url, ip, Duration::from_millis(long as u64))));
        };
        // Without a thread there is no answer, and the keeper takes that for a no.
        let _ = std::thread::Builder::new().name("ask-a-place".into()).spawn(run);
    }
    fn connect(&mut self, i: usize, line: usize, turn: u32) -> Result<(), String> {
        let ip = self.ip(line);
        let p = &mut self.places[i];
        // The line answers and the place broke: its second address is worth a try. A new line begins with the first.
        let second = second_address(&p.target.url).filter(|_| p.line == line && turn > 1 && !p.second);
        p.second = second.is_some();
        (p.turn, p.line, p.stood, p.link) = (turn, line, false, Link::Connecting);
        let mut args = json!({"id":p.target.id,"server_url":second.as_ref().unwrap_or(&p.target.url),
            "stream_key":p.target.key,"turn":turn,"line":line});
        if self.choice.other {
            match ip {
                Some(ip) => args["bind_ip"] = json!(ip.to_string()),
                // The first line may have no address of the kind we can choose. Then Windows chooses, as before.
                None if line == 0 => {}
                None => {
                    p.failed = true;
                    return Err("This internet line is not connected.".into());
                }
            }
        }
        // A backup line may lower a service's limit. It cannot raise it.
        let kbps = if line > 0 {
            Some(self.choice.kbps.min(p.target.video_kbps.unwrap_or(u64::MAX)))
        } else {
            p.target.video_kbps
        };
        if let Some(kbps) = kbps {
            args["video_kbps"] = json!(kbps);
        }
        args["audio_kbps"] = json!(p.target.audio_kbps);
        args["no_own_retry"] = json!(true);
        let done = (self.world.engine)("line_connect", args).map(drop);
        p.failed = done.is_err();
        done
    }

    /// For the pages. No address and no key ever gets in here.
    fn view(&self) -> Value {
        let now = self.now();
        let mut places = BTreeMap::new();
        let mut any_weak = false;
        for v in self.keeper.views() {
            let Some(i) = self.at(v.place) else { continue };
            let p = &self.places[i];
            let weak = v.now == Now::Weak || v.now == Now::Sending && now < p.weak_until;
            any_weak |= weak;
            let word = match v.now {
                _ if weak => "weak",
                Now::Connecting => "connecting",
                Now::Sending | Now::Weak => "sending",
                Now::Trying => "trying",
                Now::Waiting => "waiting",
                Now::Refused => "refused",
            };
            let mut one = json!({"now":word,"line":v.line,"over":self.name(v.line),"softer":p.seen["softer"],
                "kbps":p.seen["kbps"],"kbps_set":p.seen["kbps_set"]});
            if v.now == Now::Refused {
                one["reason"] = json!(match p.seen["reason"].as_str() {
                    Some("unreachable") => "unreachable",
                    Some("encoder") => "encoder",
                    _ => "key",
                });
            }
            if let Some(delay) = p.seen.get("delay") {
                one["delay"] = delay.clone();
            }
            places.insert(p.target.id.clone(), one);
        }
        let (word, line) = match self.keeper.word() {
            Word::NoInternet => ("no_internet", None),
            Word::PcBusy => ("pc_busy", None),
            Word::MainBack => ("main_back", None),
            Word::OnOther { line } => ("on_other", Some(line)),
            Word::Weak { line } => ("weak", Some(line)),
            Word::Fine if any_weak => ("weak", Some(0)),
            Word::Fine => ("fine", None),
        };
        let lines: Vec<_> = (0..self.known.len())
            .map(|n| json!({"name":self.name(n),"up":self.up[n],"phone":self.known[n].as_ref().is_some_and(|l| l.phone)}))
            .collect();
        json!({"word":word,"over":line.and_then(|n| self.name(n)),"lines":lines,"places":places,
            "other":self.choice.other,"other_ready":self.other_ready})
    }
    fn name(&self, line: usize) -> Option<String> {
        self.known.get(line)?.as_ref().map(|l| l.name.clone())
    }
}

/// YouTube takes a stream at a second address when the first has trouble.
fn second_address(url: &str) -> Option<String> {
    let url = url.trim_end_matches('/');
    [("rtmps://a.rtmps.youtube.com", "rtmps://b.rtmps.youtube.com"), ("rtmp://a.rtmp.youtube.com", "rtmp://b.rtmp.youtube.com")]
        .iter()
        .find_map(|(first, second)| {
            let rest = url.strip_prefix(first)?;
            matches!(rest, "/live2" | ":443/live2" | ":1935/live2").then(|| format!("{second}{rest}?backup=1"))
        })
}

fn host_and_port(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let usual = if scheme.eq_ignore_ascii_case("rtmps") { 443 } else { 1935 };
    // An address of the newer kind stands in brackets because it has colons of its own.
    let (host, port) = match host.strip_prefix('[').and_then(|h| h.split_once(']')) {
        Some((host, port)) => (host, port.strip_prefix(':')),
        None => host.split_once(':').map_or((host, None), |(host, port)| (host, Some(port))),
    };
    let port = port.map_or(Some(usual), |p| p.parse().ok())?;
    (!host.is_empty()).then(|| (host.to_owned(), port))
}
/// Opens a connection to the place over this line and closes it again. No key, no picture.
pub fn answers(url: &str, from: Option<IpAddr>, long: Duration) -> bool {
    connect_ms(url, from, long).is_some()
}
/// How long that took.
pub fn connect_ms(url: &str, from: Option<IpAddr>, long: Duration) -> Option<u64> {
    let begun = Instant::now();
    let until = begun + long;
    let found = (host_and_port(url)?).to_socket_addrs().ok()?;
    let fits = |a: &SocketAddr| from.is_none_or(|f| f.is_ipv4() == a.is_ipv4());
    for address in found.filter(fits).take(4) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let (domain, kind) = (socket2::Domain::for_address(address), socket2::Type::STREAM);
        let Ok(socket) = socket2::Socket::new(domain, kind, None) else { continue };
        if from.is_some_and(|ip| socket.bind(&SocketAddr::new(ip, 0).into()).is_err()) {
            continue;
        }
        let asked = Instant::now();
        if socket.connect_timeout(&address.into(), left).is_ok() {
            return Some(asked.elapsed().as_millis() as u64);
        }
    }
    None
}

/// The lines that lead to the internet now, the one that Windows prefers first.
#[cfg(windows)]
pub fn lines_of_this_pc() -> Vec<Line> {
    use windows_sys::Win32::{
        NetworkManagement::{
            IpHelper::{
                GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
                GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32_768u32;
    // Whole 8-byte cells, because the list begins with one.
    let mut space: Vec<u64> = vec![];
    let mut done = 1;
    for _ in 0..4 {
        space = vec![0; size as usize / 8 + 1];
        size = (space.len() * 8) as u32;
        // SAFETY: the space is as large as we say, and outlives every pointer into it.
        done = unsafe { GetAdaptersAddresses(u32::from(AF_INET), flags, std::ptr::null(), space.as_mut_ptr().cast(), &mut size) };
        if done != 111 {
            break;
        }
    }
    let mut found = vec![];
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = if done == 0 { space.as_ptr().cast() } else { std::ptr::null() };
    // SAFETY: Windows filled the list. Every pointer leads into it or is null.
    while let Some(a) = unsafe { next.as_ref() } {
        next = a.Next;
        let wide = |text: *const u16| {
            let long = if text.is_null() { 0 } else { (0..256).take_while(|n| unsafe { *text.add(*n) } != 0).count() };
            if long == 0 {
                String::new()
            } else {
                String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, long) })
            }
        };
        // Loopback and tunnels are no way out of their own.
        if a.OperStatus != IfOperStatusUp || matches!(a.IfType, 24 | 131) || a.FirstGatewayAddress.is_null() {
            continue;
        }
        let ip = unsafe { a.FirstUnicastAddress.as_ref() }.and_then(|u| {
            let at = u.Address.lpSockaddr;
            (!at.is_null() && unsafe { (*at).sa_family } == AF_INET).then(|| {
                let four = unsafe { (*at.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr };
                IpAddr::from(four.to_ne_bytes())
            })
        });
        let Some(ip) = ip.filter(|ip| !ip.is_unspecified()) else { continue };
        let id = if a.AdapterName.is_null() {
            continue;
        } else {
            unsafe { std::ffi::CStr::from_ptr(a.AdapterName.cast()) }.to_string_lossy().into_owned()
        };
        let (name, about) = (wide(a.FriendlyName), wide(a.Description).to_lowercase());
        // Networks between machines on this PC have no gateway and are out already. A bridge of Windows' own
        // virtual machines has one, and is then the main line of this PC.
        if ["virtualbox", "vmware"].iter().any(|w| about.contains(w)) {
            continue;
        }
        let phone = matches!(a.IfType, 243 | 244)
            || ["apple mobile", "rndis", "remote ndis", "android", "mobile broadband"].iter().any(|w| about.contains(w));
        let name = match a.IfType {
            _ if phone => "Phone by cable".to_string(),
            71 => "Wi-Fi".to_string(),
            6 => "Network cable".to_string(),
            _ => name,
        };
        found.push((a.Ipv4Metric, Line { id, name, phone, ip }));
    }
    found.sort_by_key(|(metric, _)| *metric);
    let mut found: Vec<_> = found.into_iter().map(|(_, line)| line).collect();
    // Two lines never have the same name on the screen.
    for n in 1..found.len() {
        let same = found[..n].iter().filter(|l| l.name == found[n].name || l.name.starts_with(&format!("{} ", found[n].name))).count();
        if same > 0 {
            found[n].name = format!("{} {}", found[n].name, same + 1);
        }
    }
    found
}
#[cfg(not(windows))]
pub fn lines_of_this_pc() -> Vec<Line> {
    vec![]
}

#[cfg(test)]
#[path = "keeper_tests.rs"]
mod tests;
