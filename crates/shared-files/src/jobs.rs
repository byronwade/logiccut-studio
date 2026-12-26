//! What is on its way now. The page asks for the list, shows it and can stop each one.
use crate::{Fail, Result};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

pub struct Job {
    pub id: u64,
    about: Value,
    stop: AtomicBool,
    hold: Arc<AtomicBool>,
    done: AtomicU64,
    total: AtomicU64,
    waiting: AtomicBool,
    step: Mutex<&'static str>,
    end: Mutex<Option<Result<Option<PathBuf>>>>,
}

impl Job {
    pub fn alone(about: Value) -> Arc<Self> {
        Self::new(0, about, Arc::default())
    }
    fn new(id: u64, about: Value, hold: Arc<AtomicBool>) -> Arc<Self> {
        Arc::new(Self { id, about, hold, stop: AtomicBool::new(false), done: AtomicU64::new(0), total: AtomicU64::new(0), waiting: AtomicBool::new(false), step: Mutex::new(""), end: Mutex::new(None) })
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.stopped() { crate::fail("stopped", "Stopped.") } else { Ok(()) }
    }
    pub fn held(&self) -> bool {
        self.hold.load(Relaxed)
    }
    /// Stay here while everything is on hold, because this person records or is live.
    pub fn pass(&self) -> Result<()> {
        while self.held() {
            self.nap(200)?;
        }
        self.check()
    }
    pub fn nap(&self, millis: u64) -> Result<()> {
        for _ in 0..millis.div_ceil(100) {
            self.check()?;
            thread::sleep(Duration::from_millis(100));
        }
        self.check()
    }
    /// What it does now, for work that has more than one part.
    pub fn step(&self, name: &'static str) {
        *self.step.lock().unwrap_or_else(|e| e.into_inner()) = name;
        self.at(0);
        self.size(0);
    }
    pub fn size(&self, total: u64) {
        self.total.store(total, Relaxed);
    }
    pub fn at(&self, done: u64) {
        self.done.store(done, Relaxed);
    }
    pub fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Relaxed);
    }
    pub fn less(&self, bytes: u64) {
        self.done.fetch_sub(bytes, Relaxed);
    }
    /// No connection, or the other PC has not sent more yet.
    pub fn wait(&self, yes: bool) {
        self.waiting.store(yes, Relaxed);
    }
    pub fn finish(&self, end: Result<Option<PathBuf>>) {
        *self.end.lock().unwrap_or_else(|e| e.into_inner()) = Some(end);
    }
    pub fn ended(&self) -> bool {
        self.end.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
    pub fn state(&self) -> Value {
        let mut state = self.about.clone();
        state["id"] = json!(self.id);
        state["step"] = json!(*self.step.lock().unwrap_or_else(|e| e.into_inner()));
        state["done"] = json!(self.done.load(Relaxed));
        state["total"] = json!(self.total.load(Relaxed));
        match &*self.end.lock().unwrap_or_else(|e| e.into_inner()) {
            None if self.held() => state["state"] = json!("hold"),
            None => state["state"] = json!(if self.waiting.load(Relaxed) { "waiting" } else { "going" }),
            Some(Ok(path)) => {
                state["state"] = json!("done");
                if let Some(path) = path {
                    state["path"] = json!(path);
                }
            }
            Some(Err(Fail { code, text })) => {
                state["state"] = json!("failed");
                state["code"] = json!(code);
                state["error"] = json!(text);
            }
        }
        state
    }
}

#[derive(Default)]
pub struct Jobs {
    list: Mutex<Vec<Arc<Job>>>,
    next: AtomicU64,
    hold: Arc<AtomicBool>,
}
const KEEP: usize = 64;

impl Jobs {
    /// Runs in its own thread. `about` is what the page gets back with every state.
    pub fn start(&self, about: Value, work: impl FnOnce(&Arc<Job>) -> Result<Option<PathBuf>> + Send + 'static) -> Result<u64> {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        // The same file is never moved twice at once.
        let same = |j: &&Arc<Job>| !j.ended() && !j.stopped() && !about["mark"].is_null() && ["mark", "kind", "way"].iter().all(|k| j.about[*k] == about[*k]);
        if let Some(job) = list.iter().find(same) {
            return Ok(job.id);
        }
        if list.iter().filter(|j| !j.ended()).count() >= 16 {
            return crate::fail("busy", "Wait until one of the files is done.");
        }
        while list.len() >= KEEP {
            let Some(i) = list.iter().position(|j| j.ended()) else { break };
            list.remove(i);
        }
        let job = Job::new(self.next.fetch_add(1, Relaxed) + 1, about, self.hold.clone());
        let mine = job.clone();
        thread::Builder::new()
            .name("shared-file".into())
            .spawn(move || {
                let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&mine)));
                mine.finish(end.unwrap_or_else(|_| crate::fail("file", "This file could not be moved.")));
            })
            .map_err(|_| Fail { code: "busy", text: "This PC is too busy now.".into() })?;
        list.push(job.clone());
        Ok(job.id)
    }
    pub fn states(&self) -> Value {
        json!(self.list.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|j| j.state()).collect::<Vec<_>>())
    }
    pub fn stop(&self, id: Option<u64>) {
        for job in self.list.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|j| id.is_none_or(|id| id == j.id)) {
            job.stop();
        }
    }
    /// Recording and live shows come first.
    pub fn hold(&self, yes: bool) {
        self.hold.store(yes, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn until(what: impl Fn() -> bool) {
        let start = Instant::now();
        while !what() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_job_reports_waits_and_stops() {
        let jobs = Jobs::default();
        let id = jobs.start(json!({"mark":"a"}), |job| {
            job.size(10);
            job.add(4);
            loop {
                job.pass()?;
                job.nap(100)?;
            }
        }).unwrap();
        until(|| jobs.states()[0]["done"] == 4);
        assert_eq!(jobs.states()[0]["state"], "going");
        jobs.hold(true);
        assert_eq!(jobs.states()[0]["state"], "hold");
        jobs.stop(Some(id));
        until(|| jobs.states()[0]["state"] == "failed");
        assert_eq!(jobs.states()[0]["code"], "stopped");
        jobs.hold(false);
        jobs.start(json!({}), |_| panic!("no")).unwrap();
        until(|| jobs.states()[1]["state"] == "failed");
    }

    #[test]
    fn the_list_stays_short() {
        let jobs = Jobs::default();
        for _ in 0..90 {
            let id = jobs.start(json!({}), |_| Ok(None)).unwrap();
            until(|| jobs.states().as_array().unwrap().iter().any(|j| j["id"] == id && j["state"] == "done"));
        }
        assert!(jobs.states().as_array().unwrap().len() <= KEEP);
    }
}
