//! One file on its way between this PC and the project's place online.
use crate::{extension, fail, fingerprint, free, media, Fail, Job, Result};
use reqwest::blocking::{Body, Client, RequestBuilder, Response};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
        Arc, Mutex,
    },
    thread,
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Small,
    Original,
}
impl Kind {
    pub fn name(self) -> &'static str {
        if self == Kind::Small { "small" } else { "original" }
    }
    pub fn named(name: &str) -> Option<Self> {
        [Kind::Small, Kind::Original].into_iter().find(|k| k.name() == name)
    }
}

/// Where a file belongs online. Checked before anything is sent anywhere.
#[derive(Clone)]
pub struct Place {
    url: String,
    key: String,
    kind: Kind,
}
impl Place {
    pub fn new(server: &str, project: &str, key: &str, mark: &str, kind: Kind) -> Result<Self> {
        let hexed = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let local = server.strip_prefix("http://127.0.0.1:").is_some_and(|p| p.parse::<u16>().is_ok());
        let host = server.strip_prefix("https://").is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)));
        let key_fits = (20..=80).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
        if !(local || host) || !hexed(project, 32) || !hexed(mark, 64) || !key_fits {
            return fail("shape", "This project's address cannot be read.");
        }
        Ok(Self { url: format!("{server}/projects/{project}/files/{mark}/{}", kind.name()), key: key.into(), kind })
    }
}

const LANES: usize = 3;
const WAITS: [u64; 6] = [1000, 2000, 4000, 8000, 15000, 30000];
const LOST: &str = "This file is not online any more.";

fn client() -> Result<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(None)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("LogicCut")
        .build()
        .map_err(|_| Fail { code: "net", text: "This PC cannot reach the internet.".into() })
}

enum Trouble {
    /// Trying again helps: the connection broke or the server was busy.
    Again { slow: bool },
    Final(Fail),
}

fn answer(sent: reqwest::Result<Response>) -> std::result::Result<Response, Trouble> {
    let response = sent.map_err(|e| Trouble::Again { slow: e.is_timeout() })?;
    let status = response.status().as_u16();
    if status == 200 {
        return Ok(response);
    }
    let said: Value = response.json().unwrap_or_default();
    let code = match (status, said["code"].as_str()) {
        (401, _) => "access",
        (404, Some("gone")) => "gone",
        (507, _) => "space",
        (422, _) => "shape",
        (503, Some("off")) => "off",
        _ => return Err(Trouble::Again { slow: false }),
    };
    Err(Trouble::Final(Fail { code, text: said["error"].as_str().unwrap_or("The server refused this file.").chars().take(200).collect() }))
}

/// Until it works, the person stops it, or trying again cannot help.
fn ask(job: &Job, make: impl Fn() -> RequestBuilder) -> Result<Value> {
    let mut tries = 0;
    loop {
        job.check()?;
        match answer(make().timeout(Duration::from_secs(60)).send()).and_then(|r| r.json::<Value>().map_err(|_| Trouble::Again { slow: false })) {
            Ok(value) => {
                job.wait(false);
                return Ok(value);
            }
            Err(Trouble::Final(why)) => return Err(why),
            Err(Trouble::Again { .. }) => pause(job, &mut tries)?,
        }
    }
}
fn pause(job: &Job, tries: &mut usize) -> Result<()> {
    job.wait(true);
    job.nap(WAITS[(*tries).min(WAITS.len() - 1)])?;
    *tries += 1;
    Ok(())
}

struct Online {
    size: u64,
    ext: String,
    piece: u64,
    have: Vec<Option<String>>,
    done: bool,
}
impl Online {
    fn read(v: &Value) -> Result<Self> {
        let (size, piece) = (v["size"].as_u64().unwrap_or(0), v["piece"].as_u64().unwrap_or(0));
        let have: Vec<_> = v["have"].as_array().into_iter().flatten().map(|h| h.as_str().map(str::to_owned)).collect();
        if size == 0 || !(1 << 16..=1 << 26).contains(&piece) || have.len() as u64 != size.div_ceil(piece) {
            return fail("shape", "The server gave an answer this version cannot read. Update LogicCut.");
        }
        Ok(Self { size, piece, have, ext: v["ext"].as_str().unwrap_or("").into(), done: v["done"] == true })
    }
    fn len(&self, n: usize) -> usize {
        self.piece.min(self.size - n as u64 * self.piece) as usize
    }
}

/// Several pieces travel at once. On a slow line one at a time gets further.
fn lanes(job: &Job, pieces: Vec<usize>, one: impl Fn(usize, Duration) -> std::result::Result<(), Trouble> + Sync) -> Result<()> {
    let left = Mutex::new(VecDeque::from(pieces));
    let (open, over) = (AtomicUsize::new(LANES), AtomicBool::new(false));
    let end = Mutex::new(Ok(()));
    let next = || left.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
    loop {
        thread::scope(|scope| {
            for lane in 0..LANES {
                let (open, over, end, next, left, one) = (&open, &over, &end, &next, &left, &one);
                scope.spawn(move || {
                    let mut tries = 0;
                    while lane < open.load(Relaxed) && !over.load(Relaxed) {
                        let Some(n) = next() else { break };
                        let time = Duration::from_secs(if open.load(Relaxed) > 1 { 300 } else { 1200 });
                        let why = match job.pass().map_err(Trouble::Final).and_then(|()| one(n, time)) {
                            Ok(()) => {
                                tries = 0;
                                job.wait(false);
                                continue;
                            }
                            Err(Trouble::Again { slow }) => {
                                left.lock().unwrap_or_else(|e| e.into_inner()).push_front(n);
                                if slow {
                                    open.store(1, Relaxed);
                                }
                                pause(job, &mut tries).err()
                            }
                            Err(Trouble::Final(why)) => Some(why),
                        };
                        if let Some(why) = why {
                            over.store(true, Relaxed);
                            let mut end = end.lock().unwrap_or_else(|e| e.into_inner());
                            if end.is_ok() {
                                *end = Err(why);
                            }
                        }
                    }
                });
            }
        });
        let end = end.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if end.is_err() || left.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            return end;
        }
    }
}

/// Bytes on their way out. Counted as they leave, and it stops in the middle when the person says so.
struct Leaving {
    bytes: Vec<u8>,
    at: usize,
    job: Arc<Job>,
    sent: Arc<AtomicU64>,
}
impl Read for Leaving {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.job.stopped() {
            return Err(io::Error::other("stopped"));
        }
        let n = into.len().min(self.bytes.len() - self.at).min(64 << 10);
        into[..n].copy_from_slice(&self.bytes[self.at..self.at + n]);
        self.at += n;
        self.job.add(n as u64);
        self.sent.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

fn stamp(path: &Path) -> Result<(u64, Option<SystemTime>)> {
    let meta = fs::metadata(path).map_err(|_| Fail { code: "file", text: "This file is not where it was.".into() })?;
    Ok((meta.len(), meta.modified().ok()))
}
fn unreadable(_: io::Error) -> Fail {
    Fail { code: "file", text: "This file cannot be read now. Close other programs that use it.".into() }
}

pub fn send(place: &Place, path: &Path, job: &Arc<Job>) -> Result<()> {
    let (before, ext, client) = (stamp(path)?, extension(path), client()?);
    if before.0 == 0 || !media(&ext) {
        return fail("shape", "This file cannot be sent.");
    }
    job.size(before.0);
    for _ in 0..4 {
        job.at(0);
        let online = Online::read(&ask(job, || client.post(&place.url).bearer_auth(&place.key).json(&json!({"size": before.0, "ext": ext})))?)?;
        if online.done {
            job.at(before.0);
            return Ok(());
        }
        if online.size != before.0 {
            return fail("shape", "This file changed while it was sent.");
        }
        let finished = AtomicBool::new(false);
        let end = lanes(job, (0..online.have.len()).collect(), |n, time| {
            if stamp(path).map_err(Trouble::Final)? != before {
                return Err(Trouble::Final(Fail { code: "changed", text: "This file changed while it was sent.".into() }));
            }
            let mut bytes = vec![0; online.len(n)];
            File::open(path)
                .and_then(|mut f| f.seek(SeekFrom::Start(n as u64 * online.piece)).and_then(|_| f.read_exact(&mut bytes)))
                .map_err(|e| Trouble::Final(unreadable(e)))?;
            let (print, len) = (fingerprint(&bytes), bytes.len() as u64);
            if online.have[n].as_deref() == Some(&print) {
                job.add(len);
                return Ok(());
            }
            let sent = Arc::new(AtomicU64::new(0));
            let body = Body::sized(Leaving { bytes, at: 0, job: job.clone(), sent: sent.clone() }, len);
            let said = answer(client.put(format!("{}/{n}", place.url)).bearer_auth(&place.key).header("x-piece", print).timeout(time).body(body).send())
                .and_then(|r| r.json::<Value>().map_err(|_| Trouble::Again { slow: false }));
            match said {
                Ok(v) => {
                    if v["done"] == true {
                        finished.store(true, Relaxed);
                    }
                    Ok(())
                }
                Err(why) => {
                    job.less(sent.load(Relaxed));
                    Err(if job.stopped() { Trouble::Final(Fail { code: "stopped", text: "Stopped.".into() }) } else { why })
                }
            }
        });
        match end {
            Ok(()) if finished.load(Relaxed) => return Ok(()),
            // Somebody else began this file again meanwhile, or it was finished by another PC. Ask how it stands.
            Ok(()) => {}
            Err(why) if why.code == "gone" => {}
            Err(why) => return Err(why),
        }
    }
    fail("again", "This file could not be sent. Try again later.")
}

fn unwritable(e: io::Error) -> Fail {
    let full = matches!(e.raw_os_error(), Some(28 | 112));
    Fail { code: "disk", text: if full { "This drive is full. Free some space, then try again." } else { "Studio cannot write in your library folder." }.into() }
}

/// Fetches a file into `folder` and returns where it is. It may still be on its way up: the pieces that are
/// there are fetched, and the rest when they arrive.
pub fn fetch(place: &Place, folder: &Path, job: &Arc<Job>) -> Result<PathBuf> {
    let client = client()?;
    let look = || Online::read(&ask(job, || client.get(&place.url).bearer_auth(&place.key))?);
    fs::create_dir_all(folder).map_err(unwritable)?;
    let part = folder.join(format!("{}.part", place.kind.name()));
    let mut online = look()?;
    'begin: loop {
        if !media(&online.ext) {
            return fail("shape", "This is not a media file, so Studio did not fetch it.");
        }
        let target = folder.join(format!("{}.{}", place.kind.name(), online.ext));
        job.size(online.size);
        if fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() == online.size) {
            job.at(online.size);
            return Ok(target);
        }
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&part).map_err(unwritable)?;
        let old = file.metadata().map_err(unwritable)?.len();
        let need = online.size.saturating_sub(old) + (1 << 30);
        if let Some(free) = free(folder).filter(|free| *free < need) {
            return fail("disk", format!("Free about {:.1} GB on this drive first.", (need - free) as f64 / 1e9 + 0.1));
        }
        // What an earlier try left counts when it is still the same.
        let got: Vec<Mutex<Option<String>>> = online.have.iter().map(|_| Mutex::new(None)).collect();
        let file = Mutex::new(file);
        let is = |n: usize| got[n].lock().unwrap_or_else(|e| e.into_inner()).clone();
        for n in 0..online.have.len() {
            if n as u64 * online.piece + online.len(n) as u64 > old {
                break;
            }
            job.check()?;
            let mut bytes = vec![0; online.len(n)];
            let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
            file.seek(SeekFrom::Start(n as u64 * online.piece)).and_then(|_| file.read_exact(&mut bytes)).map_err(unwritable)?;
            *got[n].lock().unwrap_or_else(|e| e.into_inner()) = Some(fingerprint(&bytes));
        }
        loop {
            let ready = |n: &usize| online.have[*n].is_some() && is(*n) == online.have[*n];
            job.at((0..got.len()).filter(ready).map(|n| online.len(n) as u64).sum());
            let missing: Vec<usize> = (0..got.len()).filter(|n| online.have[*n].is_some() && !ready(n)).collect();
            lanes(job, missing, |n, time| {
                let mut response = answer(client.get(format!("{}/{n}", place.url)).bearer_auth(&place.key).timeout(time).send())?;
                let (mut bytes, mut some, mut came) = (Vec::with_capacity(online.len(n)), [0; 64 << 10], 0);
                let whole = loop {
                    if job.stopped() {
                        return Err(Trouble::Final(Fail { code: "stopped", text: "Stopped.".into() }));
                    }
                    match response.read(&mut some) {
                        Ok(0) => break true,
                        Ok(k) if bytes.len() + k <= online.len(n) => {
                            bytes.extend_from_slice(&some[..k]);
                            came += k as u64;
                            job.add(k as u64);
                        }
                        _ => break false,
                    }
                };
                let print = fingerprint(&bytes);
                if !whole || online.have[n].as_deref() != Some(&print) {
                    job.less(came);
                    return Err(Trouble::Again { slow: false });
                }
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                file.seek(SeekFrom::Start(n as u64 * online.piece)).and_then(|_| file.write_all(&bytes)).map_err(|e| Trouble::Final(unwritable(e)))?;
                *got[n].lock().unwrap_or_else(|e| e.into_inner()) = Some(print);
                Ok(())
            })?;
            if (0..got.len()).all(|n| ready(&n)) {
                break;
            }
            // The other PC is still sending it.
            job.wait(true);
            job.nap(2000)?;
            let now = look()?;
            let other = now.size != online.size || now.ext != online.ext || now.piece != online.piece;
            online = now;
            if other {
                continue 'begin;
            }
        }
        job.wait(false);
        let file = file.into_inner().unwrap_or_else(|e| e.into_inner());
        file.set_len(online.size).and_then(|()| file.sync_all()).map_err(unwritable)?;
        drop(file);
        fs::rename(&part, &target).map_err(unwritable)?;
        if fs::metadata(&target).map_err(unwritable)?.len() != online.size {
            return fail("disk", LOST);
        }
        return Ok(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_only_go_to_a_proper_address() {
        let (p, m, k) = ("a".repeat(32), "b".repeat(64), "k".repeat(24));
        let ok = |server: &str| Place::new(server, &p, &k, &m, Kind::Small).is_ok();
        assert!(ok("https://live.example.com") && ok("http://127.0.0.1:8787"));
        for bad in ["http://live.example.com", "https://", "https://a b", "https://a/b", "https://a@b", "http://127.0.0.1:x", "http://127.0.0.1:80/x", "http://127.0.0.1.evil.com:80", "file:///c:/", ""] {
            assert!(!ok(bad), "{bad}");
        }
        assert!(Place::new("https://a.b", "../x", &k, &m, Kind::Small).is_err());
        assert!(Place::new("https://a.b", &p, "k\r\nx: y", &m, Kind::Small).is_err());
        assert!(Place::new("https://a.b", &p, &k, &"B".repeat(64), Kind::Small).is_err());
        assert_eq!(Place::new("https://a.b", &p, &k, &m, Kind::Original).unwrap().url, format!("https://a.b/projects/{p}/files/{m}/original"));
    }
}
