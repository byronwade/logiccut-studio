//! Files on their way to a small stand-in for the server, with everything that goes wrong on a real line.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use shared_files::{fetch, mark, send, Job, Kind, Place};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::Duration,
};

const PIECE: usize = 1 << 16;
#[derive(Default)]
struct Online {
    size: usize,
    ext: String,
    pieces: BTreeMap<usize, Vec<u8>>,
    done: bool,
    puts: Vec<usize>,
    gets: Vec<usize>,
    /// What happens to the next requests for a piece: "cut" breaks the line, "wrong" sends other bytes, "busy" says 500.
    trouble: Vec<&'static str>,
    refuse: Option<(u16, &'static str)>,
    slow: u64,
}
struct Server {
    address: String,
    at: Arc<Mutex<Online>>,
}
fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let at = Arc::new(Mutex::new(Online::default()));
        let mine = at.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let at = mine.clone();
                thread::spawn(move || serve(stream, &at));
            }
        });
        Self { address, at }
    }
    fn place(&self, mark: &str) -> Place {
        Place::new(&self.address, &"a".repeat(32), &"k".repeat(24), mark, Kind::Small).unwrap()
    }
    fn at(&self) -> MutexGuard<'_, Online> {
        self.at.lock().unwrap()
    }
    fn puts(&self) -> usize {
        self.at().puts.len()
    }
    fn gets(&self) -> usize {
        self.at().gets.len()
    }
    fn done(&self) -> bool {
        self.at().done
    }
}
fn serve(stream: TcpStream, at: &Mutex<Online>) -> Option<()> {
    let mut read = BufReader::new(stream.try_clone().ok()?);
    let mut write = stream;
    loop {
        let mut first = String::new();
        if read.read_line(&mut first).ok()? == 0 {
            return None;
        }
        let (mut length, mut print) = (0, String::new());
        loop {
            let mut line = String::new();
            read.read_line(&mut line).ok()?;
            let line = line.trim().to_ascii_lowercase();
            if line.is_empty() {
                break;
            }
            if let Some(v) = line.strip_prefix("content-length:") {
                length = v.trim().parse().ok()?;
            }
            if let Some(v) = line.strip_prefix("x-piece:") {
                print = v.trim().into();
            }
        }
        let (method, path) = (first.split(' ').next()?, first.split(' ').nth(1)?);
        let n: Option<usize> = path.rsplit('/').next()?.parse().ok();
        let trouble = if n.is_some() { at.lock().unwrap().trouble.pop() } else { None };
        if trouble == Some("cut") && method == "PUT" {
            read.read_exact(&mut vec![0; length / 2]).ok()?;
            return None;
        }
        let mut body = vec![0; length];
        read.read_exact(&mut body).ok()?;
        let slow = at.lock().unwrap().slow;
        thread::sleep(Duration::from_millis(slow));
        let mut online = at.lock().unwrap();
        let count = online.size.div_ceil(PIECE);
        let state = |o: &Online| json!({"size": o.size, "ext": o.ext, "piece": PIECE, "count": o.size.div_ceil(PIECE), "done": o.done, "have": (0..o.size.div_ceil(PIECE)).map(|n| o.pieces.get(&n).map(|p| sha(p))).collect::<Vec<_>>()});
        let mut raw = None;
        let (status, said) = match (method, n) {
            _ if online.refuse.is_some() => {
                let (status, code) = online.refuse.unwrap();
                (status, json!({"code": code, "error": "No."}))
            }
            _ if trouble == Some("busy") => (500, json!({})),
            ("POST", _) => {
                let q: Value = serde_json::from_slice(&body).ok()?;
                online.size = q["size"].as_u64()? as usize;
                online.ext = q["ext"].as_str()?.into();
                (200, state(&online))
            }
            ("GET", None) if online.size > 0 => (200, state(&online)),
            ("PUT", Some(_)) if sha(&body) != print => (502, json!({"code": "again"})),
            ("PUT", Some(n)) => {
                online.puts.push(n);
                online.pieces.insert(n, body);
                online.done = online.pieces.len() == count;
                (200, json!({"done": online.done}))
            }
            ("GET", Some(n)) if online.pieces.contains_key(&n) => {
                online.gets.push(n);
                let mut bytes = online.pieces[&n].clone();
                if trouble == Some("wrong") {
                    bytes[7] ^= 1;
                }
                raw = Some(bytes);
                (200, json!({}))
            }
            _ => (404, json!({"code": "gone", "error": "This file is not online any more."})),
        };
        drop(online);
        let body = raw.unwrap_or_else(|| said.to_string().into_bytes());
        write!(write, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\n\r\n", body.len()).ok()?;
        if trouble == Some("cut") {
            write.write_all(&body[..body.len() / 2]).ok()?;
            return None;
        }
        write.write_all(&body).ok()?;
    }
}
fn film(folder: &Path, name: &str, size: usize) -> (std::path::PathBuf, Vec<u8>) {
    let bytes: Vec<u8> = (0..size as u32).map(|i| (i.wrapping_mul(2654435761) >> 11) as u8).collect();
    let path = folder.join(name);
    fs::write(&path, &bytes).unwrap();
    (path, bytes)
}
fn job() -> Arc<Job> {
    Job::alone(json!({}))
}

#[test]
fn a_file_arrives_as_it_was() {
    let (dir, server) = (tempfile::tempdir().unwrap(), Server::new());
    for size in [1, PIECE, PIECE * 5 + 77] {
        *server.at() = Online::default();
        let (path, bytes) = film(dir.path(), "Take 1.MP4", size);
        let place = server.place(&mark(&path).unwrap());
        let going = job();
        send(&place, &path, &going).unwrap();
        assert_eq!((going.state()["done"].as_u64(), going.state()["total"].as_u64()), (Some(size as u64), Some(size as u64)));
        let to = dir.path().join(format!("got{size}"));
        let coming = job();
        let got = fetch(&place, &to, &coming).unwrap();
        assert_eq!(got, to.join("small.mp4"));
        assert_eq!(fs::read(&got).unwrap(), bytes);
        assert_eq!(coming.state()["done"].as_u64(), Some(size as u64));
        assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
        // A second time nothing travels.
        let before = server.gets();
        fetch(&place, &to, &job()).unwrap();
        send(&place, &path, &job()).unwrap();
        assert_eq!((server.gets(), server.puts()), (before, size.div_ceil(PIECE)));
    }
}

#[test]
fn a_broken_line_costs_only_the_broken_piece() {
    let (dir, server) = (tempfile::tempdir().unwrap(), Server::new());
    let (path, bytes) = film(dir.path(), "a.mov", PIECE * 6 + 5);
    let place = server.place(&mark(&path).unwrap());
    server.at().trouble = vec!["busy", "cut", "cut"];
    let going = job();
    send(&place, &path, &going).unwrap();
    assert_eq!(server.puts(), 7);
    assert_eq!(going.state()["done"].as_u64(), Some(bytes.len() as u64));
    server.at().trouble = vec!["cut", "wrong", "busy"];
    let coming = job();
    let got = fetch(&place, &dir.path().join("got"), &coming).unwrap();
    assert_eq!(fs::read(got).unwrap(), bytes);
    assert_eq!(coming.state()["done"].as_u64(), Some(bytes.len() as u64));
}

#[test]
fn it_goes_on_where_it_stopped() {
    let (dir, server) = (tempfile::tempdir().unwrap(), Server::new());
    let (path, bytes) = film(dir.path(), "a.mxf", PIECE * 40);
    let place = server.place(&mark(&path).unwrap());
    let stopped = |what: &(dyn Fn(&Arc<Job>) + Sync), enough: &dyn Fn() -> bool| {
        let going = job();
        thread::scope(|s| {
            s.spawn(|| what(&going));
            while !enough() {
                thread::sleep(Duration::from_millis(2));
            }
            going.stop();
        });
    };
    server.at().slow = 15;
    stopped(&|j| assert_eq!(send(&place, &path, j).unwrap_err().code, "stopped"), &|| server.puts() >= 9);
    let there = server.puts();
    assert!(there < 40);
    send(&place, &path, &job()).unwrap();
    // A piece that was on its way when it stopped may arrive twice, at most one for each lane.
    assert!(server.puts() <= 43 && server.done(), "{there} {}", server.puts());
    let to = dir.path().join("got");
    stopped(&|j| assert_eq!(fetch(&place, &to, j).unwrap_err().code, "stopped"), &|| server.gets() >= 9);
    assert!(to.join("small.part").exists() && !to.join("small.mxf").exists());
    // Something damaged one piece of what was there.
    let mut part = fs::read(to.join("small.part")).unwrap();
    part[3] ^= 1;
    fs::write(to.join("small.part"), part).unwrap();
    let got = fetch(&place, &to, &job()).unwrap();
    assert_eq!(fs::read(got).unwrap(), bytes);
    assert!(server.gets() < 60, "{}", server.gets());
}

#[test]
fn it_can_be_fetched_while_it_is_sent() {
    let (dir, server) = (tempfile::tempdir().unwrap(), Server::new());
    let (path, bytes) = film(dir.path(), "a.wav", PIECE * 30 + 1);
    let place = server.place(&mark(&path).unwrap());
    server.at().slow = 25;
    thread::scope(|s| {
        s.spawn(|| send(&place, &path, &job()).unwrap());
        while server.puts() < 3 {
            thread::sleep(Duration::from_millis(2));
        }
        assert!(!server.done());
        assert_eq!(fs::read(fetch(&place, &dir.path().join("got"), &job()).unwrap()).unwrap(), bytes);
    });
}

#[test]
fn it_says_why_it_cannot() {
    let (dir, server) = (tempfile::tempdir().unwrap(), Server::new());
    let (path, _) = film(dir.path(), "a.mp4", PIECE * 3);
    let place = server.place(&mark(&path).unwrap());
    let to = dir.path().join("got");
    assert_eq!(fetch(&place, &to, &job()).unwrap_err().code, "gone");
    for (status, code) in [(401, "access"), (507, "space"), (422, "shape"), (503, "off")] {
        server.at().refuse = Some((status, code));
        assert_eq!(send(&place, &path, &job()).unwrap_err().code, code);
        assert_eq!(fetch(&place, &to, &job()).unwrap_err().code, code);
    }
    server.at().refuse = None;
    let (program, _) = film(dir.path(), "a.exe", 9);
    assert_eq!(send(&place, &program, &job()).unwrap_err().code, "shape");
    assert_eq!(send(&place, &dir.path().join("none.mp4"), &job()).unwrap_err().code, "file");
    // A server that is not honest cannot put a program or a file in another folder on this PC.
    send(&place, &path, &job()).unwrap();
    for ext in ["exe", "mp4/../../x", "", "lnk"] {
        server.at().ext = ext.into();
        assert_eq!(fetch(&place, &to, &job()).unwrap_err().code, "shape");
    }
}

#[test]
fn a_file_that_changes_meanwhile_is_not_sent() {
    let (dir, server) = (tempfile::tempdir().unwrap(), Server::new());
    let (path, _) = film(dir.path(), "a.mp4", PIECE * 40);
    let place = server.place(&mark(&path).unwrap());
    server.at().slow = 15;
    thread::scope(|s| {
        s.spawn(|| assert_eq!(send(&place, &path, &job()).unwrap_err().code, "changed"));
        while server.puts() < 5 {
            thread::sleep(Duration::from_millis(2));
        }
        film(dir.path(), "a.mp4", PIECE * 41);
    });
    assert!(!server.done());
}
