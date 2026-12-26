//! A slow line, a dead line and a second line, all of them inside this PC: 127.0.0.2 plays the main internet,
//! 127.0.0.3 the phone. The slow line is a small relay that lets only so much through.
use super::super::native_delay::tests::{port, World};
use super::*;
use std::{
    io::{Read, Write},
    net::{IpAddr, TcpListener, TcpStream},
    sync::atomic::AtomicU64,
};

struct SlowLine {
    port: u16,
    kbps: Arc<AtomicU64>,
    from: Arc<Mutex<Option<IpAddr>>>,
}
impl SlowLine {
    fn new(to: u16) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let line = Self { port: listener.local_addr()?.port(), kbps: Arc::new(AtomicU64::new(u64::MAX)), from: Arc::default() };
        let (kbps, from) = (line.kbps.clone(), line.from.clone());
        std::thread::spawn(move || {
            let (mut client, peer) = listener.accept().unwrap();
            *from.lock().unwrap() = Some(peer.ip());
            let mut server = TcpStream::connect(("127.0.0.1", to)).unwrap();
            let (mut back, mut answers) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut answers, &mut back));
            let mut some = [0; 2048];
            loop {
                match kbps.load(Ordering::Relaxed) {
                    0 => std::thread::sleep(Duration::from_millis(10)),
                    kbps => {
                        let Ok(n) = client.read(&mut some) else { return };
                        if n == 0 || server.write_all(&some[..n]).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_micros(n as u64 * 8_000 / kbps));
                    }
                }
            }
        });
        Ok(line)
    }
    fn set(&self, kbps: u64) {
        self.kbps.store(kbps, Ordering::Relaxed);
    }
}
impl World {
    fn over(&mut self, id: &str, turn: u32, ip: &str, port: u16, kbps: Option<u64>) -> Result<Duration> {
        let server = self.next(port);
        let begun = Instant::now();
        self.ask("line_connect", json!({"id":id,"turn":turn,"line":ip,"bind_ip":ip,"server_url":server,
            "stream_key":"test","video_kbps":kbps}))?;
        Ok(begun.elapsed())
    }
    fn lines(&mut self) -> Value {
        self.ask("line_state", json!({})).unwrap()
    }
    fn at(&mut self, id: &str) -> Value {
        self.lines()["places"][id].clone()
    }
}

#[test]
#[ignore = "Uses isolated libobs, x264 and the software renderer. Run alone in the native verification slot."]
fn a_slow_line_is_noticed_and_a_dead_one_holds_nobody_up() -> Result<()> {
    let mut w = World::new()?;
    let (home, phone) = (port(), port());
    let first = w.viewer("home", home)?;
    let slow = SlowLine::new(home)?;
    w.over("a", 1, "127.0.0.2", slow.port, None)?;
    w.until("connected over the main line", 10, |w| w.at("a")["link"] == "up");
    assert_eq!(*slow.from.lock().unwrap(), Some("127.0.0.2".parse().unwrap()));
    w.run(6.0);
    let calm = w.at("a");
    eprintln!("          {calm}");
    assert!(calm["held_back"] == false && calm["kbps"] == 1500 && calm["kbps_set"] == 1500);

    slow.set(600);
    let since = Instant::now();
    w.until("the program notices that the line is slow", 10, |w| w.at("a")["held_back"] == true);
    let noticed = since.elapsed();
    w.until("the picture is softer", 20, |w| w.at("a")["softer"] == true);
    let softer = since.elapsed();
    w.run(5.0);
    let weak = w.at("a");
    eprintln!("noticed after {noticed:?}, softer after {softer:?}: {weak}");
    assert!(weak["link"] == "up" && weak["held_back"] == true, "still slow");

    slow.set(0);
    w.run(2.0);
    let before = w.at("a")["bytes"].as_u64();
    w.run(3.0);
    let dead = w.at("a");
    assert!(dead["bytes"].as_u64() == before && dead["link"] == "up", "nobody says that the line is dead: {dead}");

    let second = w.viewer("phone", phone)?;
    let took = w.over("a", 2, "127.0.0.3", phone, Some(900))?;
    let leaving = w.lines()["leaving"].clone();
    w.say(&format!("the change took {took:?}, {leaving} still leaving"));
    assert!(took < Duration::from_millis(700), "the window would stand still");
    w.until("connected over the other line", 8, |w| w.at("a")["link"] == "up");
    w.run(5.0);
    let now = w.at("a");
    assert!(now["turn"] == 2 && now["line"] == "127.0.0.3" && now["kbps_set"] == 900 && now["held_back"] == false, "{now}");
    assert!(second.shown() > 60, "viewers see nothing");
    let gone = Instant::now();
    w.until("the dead connection is gone", 75, |w| w.lines()["leaving"] == 0);
    eprintln!("that took {:?}", gone.elapsed());

    // The other side hangs up, and a place where nobody is.
    second.close(true);
    w.until("the program sees that the place hung up", 8, |w| w.at("a")["link"] == "down");
    w.over("b", 1, "127.0.0.2", port(), None)?;
    w.until("nobody is there", 25, |w| w.at("b")["link"] == "down");
    first.close(true);

    // Many changes leave nothing behind.
    let third = w.viewer("again", phone)?;
    for turn in 3..23 {
        let took = w.over("a", turn, "127.0.0.3", phone, None)?;
        assert!(took < Duration::from_millis(700), "{took:?}");
        w.run(0.1);
    }
    third.close(true);
    for id in ["a", "b"] {
        assert_eq!(w.ask("line_end", json!({"id":id}))?["was_there"], true);
        assert_eq!(w.ask("line_end", json!({"id":id}))?["was_there"], false);
    }
    w.until("everything is gone", 75, |w| w.lines()["leaving"] == 0);
    assert_eq!(w.lines()["places"], json!({}));
    Ok(())
}
