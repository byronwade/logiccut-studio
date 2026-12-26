//! The sound the page shows, written to it packet by packet.
//!
//! A page opens one connection and leaves it open. Every packet the sound engine
//! gets (`obs_bridge::SoundLevels`) is written to it at once. Nothing here asks,
//! waits for a clock or keeps old sound: a page that falls behind goes on with
//! the newest packet. Only this PC can connect, and only with the token.
//!
//! The answer is a row of messages, numbers little endian:
//!   0, 0, size u16, then `size` bytes of JSON: {"rate","step","sources":{number:id}}
//!   1, flags (1 muted, 2 clipped), number u16, columns u16, 0 u16, time f64 (ms since 1970),
//!      then lowest and highest sample of each column as two i16
//!   2, seven zeros: nothing came in for a second, the connection is alive
use obs_bridge::{SoundBlock, SoundLevels, RATE, STEP};
use serde_json::json;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PAGES: usize = 8;
/// About a second of ten sources, for a page that was busy: its wave then has no hole. The page
/// itself decides what is too old to be a level of now.
const KEPT: usize = 1024;
const QUIET: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Feed {
    blocks: VecDeque<SoundBlock>,
    /// Number of the block that comes next.
    next: u64,
    pages: usize,
}
struct Shared {
    levels: Arc<SoundLevels>,
    token: String,
    stop: AtomicBool,
    feed: Mutex<Feed>,
    news: Condvar,
}
impl Shared {
    fn feed(&self) -> MutexGuard<'_, Feed> {
        self.feed.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}
/// One open page. Without any, the engine does not even reduce its packets.
struct Page<'a>(&'a Shared);
impl<'a> Page<'a> {
    fn open(shared: &'a Shared) -> Option<Self> {
        let mut feed = shared.feed();
        if feed.pages >= PAGES {
            return None;
        }
        feed.pages += 1;
        shared.levels.want(true);
        Some(Self(shared))
    }
}
impl Drop for Page<'_> {
    fn drop(&mut self) {
        let mut feed = self.0.feed();
        feed.pages -= 1;
        if feed.pages == 0 {
            self.0.levels.want(false);
        }
    }
}

pub struct LevelServer {
    pub url: String,
    address: SocketAddr,
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}
impl LevelServer {
    pub fn start(levels: Arc<SoundLevels>) -> Result<Self, String> {
        let blocks = levels
            .take_blocks()
            .ok_or("Sound levels are handed out already")?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared {
            levels,
            token: uuid::Uuid::new_v4().to_string(),
            stop: AtomicBool::new(false),
            feed: Mutex::default(),
            news: Condvar::new(),
        });
        let url = format!("http://{address}/levels?token={}", shared.token);
        let mut server = Self {
            url,
            address,
            shared: shared.clone(),
            workers: vec![],
        };
        let hand = shared.clone();
        let hand_out = move || {
            in_front();
            while let Ok(block) = blocks.recv() {
                if hand.stopped() {
                    break;
                }
                let mut feed = hand.feed();
                for block in std::iter::once(block).chain(blocks.try_iter()) {
                    // Number zero only wakes this thread.
                    if block.slot == 0 {
                        continue;
                    }
                    if feed.blocks.len() == KEPT {
                        feed.blocks.pop_front();
                    }
                    feed.blocks.push_back(block);
                    feed.next += 1;
                }
                drop(feed);
                hand.news.notify_all();
            }
        };
        for (name, work) in [
            ("sound-levels", Box::new(hand_out) as Box<dyn FnOnce() + Send>),
            ("sound-pages", Box::new(move || accept(listener, shared))),
        ] {
            server.workers.push(
                thread::Builder::new()
                    .name(name.into())
                    .spawn(work)
                    .map_err(|e| e.to_string())?,
            );
        }
        Ok(server)
    }
}
impl Drop for LevelServer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.levels.nudge();
        {
            // With the lock held no page can miss this between its look and its wait.
            let _feed = self.shared.feed();
            self.shared.news.notify_all();
        }
        // The listener waits for a visitor. This is the last one.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn accept(listener: TcpListener, shared: Arc<Shared>) {
    let mut pages: Vec<JoinHandle<()>> = vec![];
    for stream in listener.incoming() {
        if shared.stopped() {
            break;
        }
        let Ok(stream) = stream else { continue };
        pages.retain(|page| !page.is_finished());
        // Twice the pages, so that a visitor without a token cannot keep the real ones out.
        if pages.len() >= PAGES * 2 {
            continue;
        }
        let shared = shared.clone();
        if let Ok(page) = thread::Builder::new()
            .name("sound-page".into())
            .spawn(move || serve(stream, &shared))
        {
            pages.push(page);
        }
    }
    for page in pages {
        let _ = page.join();
    }
}
fn refuse(mut stream: &TcpStream, status: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
}
/// These threads do next to nothing, but at once: a game that takes the whole
/// processor must not hold up what shows whether the microphone works.
fn in_front() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
        };
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}
fn serve(stream: TcpStream, shared: &Shared) {
    in_front();
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(QUIET));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut stream = &stream;
    let (mut head, mut size, start) = ([0; 4096], 0, Instant::now());
    while !head[..size].windows(4).any(|w| w == b"\r\n\r\n") {
        if size == head.len() || start.elapsed() > QUIET * 2 {
            return refuse(stream, "431 Request Header Fields Too Large");
        }
        match stream.read(&mut head[size..]) {
            Ok(0) | Err(_) => return,
            Ok(count) => size += count,
        }
    }
    let head = String::from_utf8_lossy(&head[..size]);
    let port = stream.local_addr().map_or(0, |a| a.port());
    if crate::security::validate_headers(&head, port, true).is_err() {
        return refuse(stream, "403 Forbidden");
    }
    let mut first = head.split_whitespace();
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if !query
        .split('&')
        .find_map(|part| part.strip_prefix("token="))
        .is_some_and(|token| crate::security::token_equal(token, &shared.token))
    {
        return refuse(stream, "401 Unauthorized");
    }
    if method != "GET" || path != "/levels" {
        return refuse(stream, "404 Not Found");
    }
    // The page has another port, so the browser wants to read that it may see this. The origin was checked above.
    let allowed = match crate::security::header(&head, "origin") {
        Ok(Some(origin)) => format!("Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\n"),
        _ => String::new(),
    };
    let Some(_page) = Page::open(shared) else {
        return refuse(stream, "503 Service Unavailable");
    };
    let mut out = format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n{allowed}Cache-Control: no-store\r\nCross-Origin-Resource-Policy: cross-origin\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n").into_bytes();
    let (mut revision, mut at) = (0, shared.feed().next);
    let mut blocks = Vec::with_capacity(KEPT);
    while !shared.stopped() {
        // Names come before the blocks that use them: a source is entered before its first packet.
        let now = shared.levels.revision();
        if now != revision {
            revision = now;
            names(&mut out, shared);
        }
        if stream.write_all(&out).is_err() {
            return;
        }
        out.clear();
        let feed = shared.feed();
        let (feed, waited) = shared
            .news
            .wait_timeout_while(feed, QUIET, |feed| feed.next == at && !shared.stopped())
            .unwrap_or_else(|p| p.into_inner());
        if waited.timed_out() {
            // Writing is also how a closed page is noticed.
            out.extend([2, 0, 0, 0, 0, 0, 0, 0]);
            continue;
        }
        let missing = (feed.next - at).min(feed.blocks.len() as u64) as usize;
        blocks.clear();
        blocks.extend(feed.blocks.range(feed.blocks.len() - missing..).copied());
        at = feed.next;
        drop(feed);
        // A source that is new in these blocks must have its name in front of them.
        let now = shared.levels.revision();
        if now != revision {
            revision = now;
            names(&mut out, shared);
        }
        for block in &blocks {
            sound(&mut out, block);
        }
    }
}
fn names(out: &mut Vec<u8>, shared: &Shared) {
    let text = json!({"rate":RATE,"step":STEP,"sources":shared.levels.names()}).to_string();
    let Ok(size) = u16::try_from(text.len()) else {
        return;
    };
    out.extend([0, 0]);
    out.extend(size.to_le_bytes());
    out.extend(text.as_bytes());
}
fn sound(out: &mut Vec<u8>, block: &SoundBlock) {
    out.extend([1, block.muted as u8 | (block.clipped as u8) << 1]);
    out.extend(block.slot.to_le_bytes());
    out.extend((block.columns().len() as u16).to_le_bytes());
    out.extend([0, 0]);
    out.extend(block.at_ms.to_le_bytes());
    for [low, high] in block.columns() {
        out.extend(low.to_le_bytes());
        out.extend(high.to_le_bytes());
    }
}

/// Sound for the tests, made here and fed in where the engine feeds its packets.
/// Every source speaks for 300 ms and is silent for 200 ms, by the clock, so a
/// test knows when a level must rise. No device is opened and nothing is heard.
pub struct MadeSound {
    sources: Arc<Mutex<Vec<Made>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
struct Made {
    id: String,
    muted: Arc<AtomicBool>,
    tap: obs_bridge::SoundTap,
}
pub const SPEAKS_EVERY: u64 = 500;
const SPEAKS_FOR: u64 = 300;
impl MadeSound {
    pub fn start(levels: Arc<SoundLevels>) -> Result<Self, String> {
        let sources: Arc<Mutex<Vec<Made>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (made, end) = (sources.clone(), stop.clone());
        let worker = thread::Builder::new()
            .name("made-sound".into())
            .spawn(move || {
                in_front();
                let packet = Duration::from_millis(10);
                let begun = Instant::now();
                let mut due = begun + packet;
                let mut samples = 0u64;
                while !end.load(Ordering::Acquire) {
                    thread::sleep(due.saturating_duration_since(Instant::now()));
                    // A busy PC wakes this late. Like a sound card it then has all packets
                    // ready. Only after a longer pause it goes on from now.
                    if due.elapsed() > Duration::from_secs(1) {
                        due = Instant::now();
                    }
                    let (made_at, stamp) = (due, (due - begun).as_nanos() as u64);
                    due += packet;
                    if !levels.wanted() {
                        continue;
                    }
                    let clock = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.saturating_sub(made_at.elapsed()).as_millis() as u64);
                    let loud = clock % SPEAKS_EVERY < SPEAKS_FOR;
                    let mut sound = [0f32; RATE as usize / 100];
                    if loud {
                        for sample in &mut sound {
                            samples += 1;
                            let t = samples as f32 / RATE as f32;
                            let turn = std::f32::consts::TAU * t;
                            *sample = 0.5
                                * (turn * 180.).sin()
                                * (0.75 + 0.25 * (turn * 7.).sin());
                        }
                    }
                    for source in made.lock().unwrap_or_else(|p| p.into_inner()).iter() {
                        source.tap.feed(&[&sound, &sound], false, stamp);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            sources,
            stop,
            worker: Some(worker),
        })
    }
    /// The sources there are now, with their volume and whether they are off.
    pub fn follow(&self, levels: &Arc<SoundLevels>, now: &[(String, f32, bool)]) {
        let mut made = self.sources.lock().unwrap_or_else(|p| p.into_inner());
        made.retain(|m| now.iter().any(|(id, ..)| *id == m.id));
        for (id, volume, muted) in now {
            if let Some(m) = made.iter().find(|m| m.id == *id) {
                m.tap.set_volume(*volume);
                m.muted.store(*muted, Ordering::Release);
                continue;
            }
            let off = Arc::new(AtomicBool::new(*muted));
            made.push(Made {
                id: id.clone(),
                muted: off.clone(),
                tap: obs_bridge::SoundTap::new(levels.clone(), id, *volume, off),
            });
        }
    }
}
impl Drop for MadeSound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Reader(TcpStream, Vec<u8>);
    #[derive(Debug, PartialEq)]
    enum Message {
        Names(serde_json::Value),
        Sound { slot: u16, flags: u8, at: f64, columns: Vec<[i16; 2]> },
        Alive,
    }
    impl Reader {
        fn open(url: &str, origin: &str) -> (Self, String) {
            let rest = url.strip_prefix("http://").unwrap();
            let (host, path) = rest.split_once('/').unwrap();
            let mut stream = TcpStream::connect(host).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let origin = if origin.is_empty() {
                String::new()
            } else {
                format!("Origin: {origin}\r\n")
            };
            write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n{origin}\r\n").unwrap();
            let mut head = vec![];
            while !head.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                if stream.read(&mut b).unwrap() == 0 {
                    break;
                }
                head.push(b[0]);
            }
            (Self(stream, vec![]), String::from_utf8(head).unwrap())
        }
        fn need(&mut self, n: usize) -> Vec<u8> {
            while self.1.len() < n {
                let mut b = [0; 1024];
                let count = self.0.read(&mut b).unwrap();
                assert!(count > 0, "the connection ended");
                self.1.extend(&b[..count]);
            }
            self.1.drain(..n).collect()
        }
        fn next(&mut self) -> Message {
            let start = self.need(4);
            let number = u16::from_le_bytes([start[2], start[3]]);
            match start[0] {
                0 => Message::Names(serde_json::from_slice(&self.need(number as usize)).unwrap()),
                1 => {
                    let rest = self.need(12);
                    let count = u16::from_le_bytes([rest[0], rest[1]]) as usize;
                    let columns = self
                        .need(count * 4)
                        .chunks(4)
                        .map(|c| [i16::from_le_bytes([c[0], c[1]]), i16::from_le_bytes([c[2], c[3]])])
                        .collect();
                    Message::Sound {
                        slot: number,
                        flags: start[1],
                        at: f64::from_le_bytes(rest[4..].try_into().unwrap()),
                        columns,
                    }
                }
                2 => {
                    assert_eq!(self.need(4), [0; 4]);
                    Message::Alive
                }
                other => panic!("unknown message {other}"),
            }
        }
    }
    fn setup() -> (Arc<SoundLevels>, LevelServer) {
        let levels = Arc::new(SoundLevels::default());
        let server = LevelServer::start(levels.clone()).unwrap();
        (levels, server)
    }
    fn until(what: &str, yes: impl Fn() -> bool) {
        let start = Instant::now();
        while !yes() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_packet_reaches_the_page_at_once_with_its_name_first() {
        let (levels, server) = setup();
        let (mut page, head) = Reader::open(&server.url, "http://tauri.localhost");
        assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
        assert!(head.contains("Access-Control-Allow-Origin: http://tauri.localhost\r\n"));
        assert_eq!(
            page.next(),
            Message::Names(json!({"rate":48000,"step":120,"sources":{}}))
        );
        let tap = obs_bridge::SoundTap::new(levels.clone(), "mic", 1., Arc::default());
        let mut waits = vec![];
        for round in 0..200 {
            let sent = Instant::now();
            tap.feed(&[&[0.5; 240]], round == 7, 0);
            let mut message = page.next();
            if round == 0 {
                assert_eq!(
                    message,
                    Message::Names(json!({"rate":48000,"step":120,"sources":{"1":"mic"}}))
                );
                message = page.next();
            }
            waits.push(sent.elapsed());
            let Message::Sound { slot, flags, at, columns } = message else {
                panic!("{message:?}")
            };
            assert_eq!((slot, flags), (1, (round == 7) as u8));
            assert_eq!(columns, [[16383, 16383]; 2]);
            assert!(at > 1.7e12);
        }
        waits.sort();
        println!("from the engine to the page: half in {:?}, 95 of 100 in {:?}", waits[100], waits[190]);
        assert!(waits[100] < Duration::from_millis(5), "{:?}", waits[100]);
    }
    #[test]
    fn a_stranger_gets_nothing() {
        let (levels, server) = setup();
        let base = server.url.split('?').next().unwrap().to_string();
        for (url, origin, status) in [
            (base.clone(), "", "401"),
            (format!("{base}?token=wrong"), "", "401"),
            (server.url.clone(), "http://example.org", "403"),
            (server.url.replace("/levels", "/other"), "", "404"),
        ] {
            let (_, head) = Reader::open(&url, origin);
            assert!(head.starts_with(&format!("HTTP/1.1 {status} ")), "{url}: {head}");
            assert!(!head.contains("Access-Control"));
        }
        assert!(!levels.wanted());
    }
    #[test]
    fn the_engine_works_only_while_a_page_looks() {
        let (levels, server) = setup();
        assert!(!levels.wanted());
        let (first, _) = Reader::open(&server.url, "");
        let (mut second, _) = Reader::open(&server.url, "");
        until("a page is open", || levels.wanted() && server.shared.feed().pages == 2);
        drop(first);
        second.next();
        assert_eq!(second.next(), Message::Alive);
        until("one page is left", || server.shared.feed().pages == 1);
        assert!(levels.wanted());
        drop(second);
        until("no page is left", || !levels.wanted());
    }
    #[test]
    fn too_many_pages_are_refused_and_places_come_back() {
        let (_levels, server) = setup();
        let mut open: Vec<_> = (0..PAGES).map(|_| Reader::open(&server.url, "")).collect();
        assert!(open.iter().all(|(_, head)| head.starts_with("HTTP/1.1 200 ")));
        assert!(Reader::open(&server.url, "").1.starts_with("HTTP/1.1 503 "));
        open.pop();
        until("a place is free", || server.shared.feed().pages < PAGES);
        assert!(Reader::open(&server.url, "").1.starts_with("HTTP/1.1 200 "));
    }
    #[test]
    fn a_page_that_does_not_read_harms_nobody() {
        let (levels, server) = setup();
        let (_asleep, _) = Reader::open(&server.url, "");
        let (mut awake, _) = Reader::open(&server.url, "");
        awake.next();
        until("both are open", || server.shared.feed().pages == 2);
        let taps: Vec<_> = (0..30)
            .map(|i| obs_bridge::SoundTap::new(levels.clone(), &format!("s{i}"), 1., Arc::default()))
            .collect();
        let mut longest = Duration::ZERO;
        for _ in 0..300 {
            for tap in &taps {
                let start = Instant::now();
                tap.feed(&[&[0.25; 1920]], false, 0);
                longest = longest.max(start.elapsed());
            }
            while !matches!(awake.next(), Message::Sound { slot: 30, .. }) {}
        }
        println!("longest stay in the engine's thread: {longest:?}");
        assert!(server.shared.feed().blocks.len() <= KEPT);
    }
    #[test]
    fn it_ends_quickly_also_with_open_pages() {
        let (levels, server) = setup();
        let _pages: Vec<_> = (0..3).map(|_| Reader::open(&server.url, "")).collect();
        let start = Instant::now();
        drop(server);
        assert!(start.elapsed() < Duration::from_millis(900), "{:?}", start.elapsed());
        assert!(!levels.wanted());
    }
    #[test]
    fn made_sound_speaks_by_the_clock_and_follows_the_sources() {
        let (levels, server) = setup();
        let made = MadeSound::start(levels.clone()).unwrap();
        made.follow(&levels, &[("a".into(), 1., false), ("b".into(), 0.5, true)]);
        let (mut page, _) = Reader::open(&server.url, "");
        let mut heard = [0; 2];
        while heard.iter().any(|n| *n < 40) {
            let Message::Sound { slot, flags, at, columns } = page.next() else {
                continue;
            };
            let which = slot as usize - 1;
            assert_eq!(flags & 1, which as u8, "b is off");
            heard[which] += 1;
            let since = at as u64 % SPEAKS_EVERY;
            let peak = columns.iter().map(|c| c[1]).max().unwrap();
            // The packets at the change may belong to either side.
            if (15..SPEAKS_FOR - 15).contains(&since) {
                assert!(peak > if which == 0 { 7000 } else { 3500 }, "{peak} at {since}");
            } else if (SPEAKS_FOR + 15..SPEAKS_EVERY - 15).contains(&since) {
                assert_eq!(peak, 0, "at {since}");
            }
        }
        made.follow(&levels, &[("b".into(), 1., false)]);
        assert_eq!(levels.names().into_values().collect::<Vec<_>>(), ["b"]);
    }
}
