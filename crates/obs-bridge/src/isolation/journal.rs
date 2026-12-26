//! Capture-time records use integer nanoseconds on the libobs clock. Convert to
//! timeline seconds only for the editor. Each file retains its own visible span.
use super::*;

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Feed {
    number: u8,
    role: Role,
    name: String,
    source: String,
    encoded: [u32; 2],
    original: [u32; 2],
    samples: Samples,
    file: Option<files::Stamp>,
    cutoff: Option<u64>,
    issue: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    version: u8,
    pub(super) id: Uuid,
    pub(super) extension: String,
    pub(super) program_file: files::Stamp,
    rate: Rate,
    program: Samples,
    started_utc: chrono::DateTime<Utc>,
    tracks: Vec<u8>,
    feeds: Vec<Feed>,
    history: layout::History,
    /// Its samples are there but damaged, so nobody can tell whether a file was replaced.
    #[serde(skip)]
    pub(super) unsure: bool,
}

fn seconds(n: u64) -> f64 {
    n as f64 / 1_000_000_000.
}
fn id(n: u8) -> String {
    format!("feed-{n:02}")
}

pub(super) fn identifier(value: &str, kind: &str, fallback: u8) -> String {
    let numeric = value
        .strip_prefix(kind)
        .and_then(|v| v.strip_prefix('-'))
        .is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|c| c.is_ascii_digit()));
    if numeric {
        value.to_owned()
    } else {
        format!("local-{kind}-{fallback}")
    }
}

#[derive(Clone, Copy, Debug)]
struct Span {
    start: u64,
    end: u64,
    source: u64,
}
impl Span {
    fn overlap(master: Samples, other: Samples, step: u64, cutoff: Option<u64>) -> Option<Self> {
        if !master.valid() || !other.valid() {
            return None;
        }
        let start = master.first.max(other.first);
        let end = master
            .first
            .saturating_add(master.span_ns(step))
            .min(other.first.saturating_add(other.span_ns(step)))
            .min(cutoff.unwrap_or(u64::MAX));
        if end.saturating_sub(start) < step / 2 {
            return None;
        }
        Some(Self {
            start: start - master.first,
            end: end - master.first,
            source: start - other.first,
        })
    }
    fn describe(self) -> Value {
        json!({"start":seconds(self.start),"duration":seconds(self.end-self.start),"in":seconds(self.source)})
    }
}

/// Something to check in a take. It lasts zero seconds when no picture is missing.
/// The feed's own ID is kept, since names alone can't say which camera it was.
fn add_issue(
    issues: &mut Vec<Value>,
    (name, source): (&str, Option<&str>),
    text: &str,
    start: u64,
    len: u64,
) {
    issues.push(json!({"name":name,"source":source,"reason":text,
        "start":seconds(start),"duration":seconds(len)}))
}

impl Receipt {
    pub(super) fn build(
        job: &Job,
        program: Samples,
        history: layout::History,
        cameras: &[Camera],
    ) -> Result<Self> {
        if !program.valid() {
            return Err(Error::State(
                "The master video timestamp was not available.".into(),
            ));
        }
        recording::verify_media(&job.files.master)?;
        let feeds = job
            .selected
            .iter()
            .map(|selected| {
                let camera = cameras
                    .iter()
                    .find(|c| c.selected.number == selected.number);
                Feed {
                    number: selected.number,
                    role: selected.role,
                    name: selected.name.clone(),
                    source: identifier(&selected.id, "source", selected.number),
                    encoded: camera.map(|c| c.encoded).unwrap_or_default(),
                    original: camera.map(|c| c.original).unwrap_or_default(),
                    samples: camera.map(|c| c.samples).unwrap_or_default(),
                    file: camera.and_then(|c| c.verified),
                    cutoff: camera.and_then(|c| c.cutoff),
                    issue: camera.and_then(|c| c.problem.map(str::to_owned)),
                }
            })
            .collect();
        Ok(Self {
            version: 1,
            id: job.id,
            extension: job
                .files
                .master
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .into(),
            program_file: files::Stamp::sealed(&job.files.master)?,
            rate: job.rate,
            program,
            started_utc: job.started,
            tracks: job.tracks.clone(),
            feeds,
            history,
            unsure: false,
        })
    }

    fn clips(&self, feed: &Feed, span: Span, path: Option<&Path>) -> Result<Vec<Value>> {
        let changes: Vec<_> = self
            .history
            .events
            .iter()
            .filter(|e| e.feed == feed.number)
            .collect();
        let mut clips = Vec::new();
        let step = self.rate.step();
        let relative = |ns: u64| {
            let elapsed = ns.saturating_sub(self.program.first).min(span.end);
            self.rate.time_ns(self.rate.frame_at(elapsed))
        };
        for (i, event) in changes.iter().enumerate() {
            let start = if i == 0 {
                span.start
            } else {
                relative(event.ns).max(span.start)
            };
            let end = changes
                .get(i + 1)
                .map(|v| relative(v.ns))
                .unwrap_or(span.end)
                .min(span.end);
            if end.saturating_sub(start) < step / 2 {
                continue;
            }
            let art = if feed.role == Role::Graphic {
                let Some(index) = event.art else { continue };
                Some(
                    self.history
                        .art
                        .get(index)
                        .ok_or_else(|| Error::Invalid("Missing overlay revision.".into()))?,
                )
            } else {
                None
            };
            let mut clip = event.place.clip(if art.is_some() {
                event.place.canvas
            } else {
                feed.encoded
            });
            clip["start"] = json!(seconds(start));
            clip["duration"] = json!(seconds(end - start));
            clip["mute"] = json!(true);
            if let Some(path) = path {
                clip["path"] = json!(path);
                clip["in"] = json!(seconds(start - span.start + span.source));
            }
            if let Some(art) = art {
                let mut recipe = serde_json::to_value(art)?;
                let h = clip["h"].as_f64().unwrap_or_default();
                recipe["size"] = json!((recipe["size"].as_f64().unwrap_or(48.) * h
                    / event.place.canvas[1].max(1) as f64)
                    .round()
                    .clamp(8., 512.));
                clip.as_object_mut()
                    .unwrap()
                    .extend(recipe.as_object().unwrap().clone());
            }
            clips.push(clip);
        }
        if clips.is_empty() {
            if let Some(path) = path {
                // A deliberately recorded off-program input remains editable.
                let mut clip = span.describe();
                clip["path"] = json!(path);
                clip["visible"] = json!(false);
                clip["hidden"] = json!(true);
                clip["mute"] = json!(true);
                clip["order"] = json!(0);
                clip["fit"] = json!("contain");
                clips.push(clip);
            }
        }
        Ok(clips)
    }

    fn valid_feeds(&self) -> bool {
        let mut roles = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for f in &self.feeds {
            if !(1..=19).contains(&f.number)
                || roles.insert(f.number, f.role).is_some()
                || !ids.insert(&f.source)
                || identifier(&f.source, "source", f.number) != f.source
                || pick::public_text(&f.name, 80).as_deref() != Some(f.name.as_str())
                || f.issue
                    .as_deref()
                    .is_some_and(|s| pick::public_text(s, 160).as_deref() != Some(s))
            {
                return false;
            }
            if f.file.is_some()
                && (f.role == Role::Graphic
                    || !f.samples.valid()
                    || !f.encoded.into_iter().all(|n| (16..=3840).contains(&n))
                    || !f.original.into_iter().all(|n| (16..=8192).contains(&n)))
            {
                return false;
            }
        }
        let count = |role| roles.values().filter(|&&r| r == role).count();
        count(Role::Clean) <= 1
            && count(Role::Angle) <= 6
            && count(Role::Graphic) <= 12
            && self.history.valid(&roles)
    }

    /// What each feed is called in Edit. Two cameras can share a name, so
    /// those are numbered without taking a name another feed already has.
    pub(super) fn labels(&self) -> BTreeMap<u8, String> {
        let mut used: BTreeSet<String> = self.feeds.iter().map(|f| f.name.clone()).collect();
        let mut labels = BTreeMap::new();
        for f in &self.feeds {
            let shared = self.feeds.iter().filter(|o| o.name == f.name).count() > 1;
            let label = if shared {
                (1..)
                    .map(|n| format!("{} {n}", f.name))
                    .find(|name| used.insert(name.clone()))
                    .unwrap_or_else(|| f.name.clone())
            } else {
                f.name.clone()
            };
            labels.insert(f.number, label);
        }
        labels
    }

    /// The samples to save beside this layout.
    pub(super) fn contents(&self) -> files::Contents {
        let feeds = self.feeds.iter().filter_map(|f| Some((f.number, f.file?.content?)));
        let program = self.program_file.content.map(|content| (0, content));
        program.into_iter().chain(feeds).collect()
    }
    pub(super) fn recall(&mut self, saved: &files::Contents) {
        let feeds = self.feeds.iter_mut().filter_map(|f| Some((f.number, f.file.as_mut()?)));
        for (number, file) in std::iter::once((0, &mut self.program_file)).chain(feeds) {
            file.content = file.content.or(saved.get(&number).copied());
        }
    }

    /// The file saved for one separate feed.
    pub(super) fn recorded(&self, number: u8) -> Option<files::Stamp> {
        self.feeds.iter().find(|f| f.number == number)?.file
    }

    pub(super) fn usable(&self, files: &Files) -> bool {
        self.version == 1
            && self.rate.valid()
            && self.program.valid()
            && self.feeds.len() <= 19
            && self.valid_feeds()
            && files
                .folder
                .as_os_str()
                .len()
                .saturating_mul(self.history.events.len())
                <= files::MAX_BYTES
            && !self.tracks.is_empty()
            && self.tracks.len() <= 6
            && tracks_to_mask(&self.tracks)
                .is_ok_and(|mask| mask.count_ones() as usize == self.tracks.len())
    }

    pub(super) fn export(&self, files: &Files) -> Result<Value> {
        if !self.usable(files) {
            return Err(Error::Invalid(
                "This recording history is incomplete.".into(),
            ));
        }
        let step = self.rate.step();
        let end = self.program.span_ns(step);
        let full = Span {
            start: 0,
            end,
            source: 0,
        };
        let program = json!({"id":"program","path":files.master,"start":0,"in":0,"duration":seconds(end),
            "frames":self.program.count,"audioTracks":self.tracks,"firstNs":self.program.first.to_string()});
        let mut clean = Value::Null;
        let mut layers = Vec::new();
        let mut issues = Vec::new();
        if self.history.truncated {
            add_issue(
                &mut issues,
                ("Layout", None),
                "The layout change limit was reached. Later arrangements need review.",
                0,
                end,
            );
        }
        if self.program.gaps(self.rate) > 0 || self.program.invalid > 0 {
            add_issue(
                &mut issues,
                ("Program", None),
                "Some program frame timings were discontinuous.",
                0,
                0,
            );
        }
        let labels = self.labels();
        for feed in &self.feeds {
            let cid = id(feed.number);
            let name = &labels[&feed.number];
            let who = (name.as_str(), Some(cid.as_str()));
            if let Some(text) = &feed.issue {
                let at = if feed.file.is_none() {
                    0
                } else {
                    let through = feed
                        .samples
                        .first
                        .saturating_add(feed.samples.span_ns(step));
                    feed.cutoff
                        .unwrap_or(through)
                        .min(through)
                        .saturating_sub(self.program.first)
                        .min(end)
                };
                add_issue(&mut issues, who, text, at, end - at);
            }
            if feed.role == Role::Graphic {
                let clips = self.clips(feed, full, None)?;
                if clips.is_empty() {
                    add_issue(
                        &mut issues,
                        who,
                        "The approved graphic was never on the program.",
                        0,
                        end,
                    );
                } else {
                    layers.push(json!({"id":cid,"sourceId":feed.source,"name":name,"role":"title","clips":clips}));
                }
                continue;
            }
            let path = files.angle(feed.number);
            let kept = feed.file.map(|saved| files.keeps(&path, saved));
            // Never build an edit without a camera that is only busy.
            if matches!(kept, Some(files::Kept::Busy | files::Kept::Unread)) {
                return Err(recover::take(recover::BUSY));
            }
            if kept != Some(files::Kept::Same) {
                if feed.issue.is_none() || feed.file.is_some() {
                    add_issue(
                        &mut issues,
                        who,
                        "File missing, incomplete or changed. The other feeds are intact.",
                        0,
                        end,
                    );
                }
                continue;
            }
            let Some(span) = Span::overlap(self.program, feed.samples, step, feed.cutoff) else {
                add_issue(
                    &mut issues,
                    who,
                    "No confirmed video overlaps the program.",
                    0,
                    end,
                );
                continue;
            };
            let mut media = span.describe();
            media["id"] = json!(cid);
            media["sourceId"] = json!(feed.source);
            media["name"] = json!(name);
            media["path"] = json!(path);
            media["frames"] = json!(feed.samples.count);
            media["firstNs"] = json!(feed.samples.first.to_string());
            media["width"] = json!(feed.encoded[0]);
            media["height"] = json!(feed.encoded[1]);
            media["audioTracks"] = json!([self.tracks[0]]);
            media["mute"] = json!(true);
            if span.start > step {
                add_issue(
                    &mut issues,
                    who,
                    "This feed started late. The gap is preserved.",
                    0,
                    span.start,
                );
            }
            if end - span.end > step && feed.issue.is_none() {
                add_issue(
                    &mut issues,
                    who,
                    "The isolated feed ended before the program.",
                    span.end,
                    end - span.end,
                );
            }
            if feed.samples.invalid > 0 || feed.samples.gaps(self.rate) > 0 {
                add_issue(
                    &mut issues,
                    who,
                    "Some frames were missing. Check synchronization.",
                    span.start,
                    0,
                );
            }
            if feed.role == Role::Clean {
                if !clean.is_null() {
                    return Err(Error::Invalid("Unexpected second background.".into()));
                }
                media["fit"] = json!("contain");
                clean = media;
            } else {
                media["clips"] = json!(self.clips(feed, span, Some(&path))?);
                media["role"] = json!("picture");
                layers.push(media);
            }
        }
        let mut cuts = Vec::new();
        for cut in &self.history.cuts {
            let ns = cut.ns.saturating_sub(self.program.first);
            if ns >= end {
                continue;
            }
            let at = seconds(ns);
            if cuts
                .last()
                .is_some_and(|v: &Value| v["at"].as_f64() == Some(at))
            {
                cuts.pop();
            }
            cuts.push(json!({"at":at,"scene":cut.scene}));
        }
        let markers = markers(&files.master, seconds(end));
        Ok(
            json!({"format":"logiccut.isolated/1","id":self.id,"name":self.started_utc.format("Take %Y-%m-%d %H.%M UTC").to_string(),
            "startedUtc":self.started_utc,"width":self.rate.width,"height":self.rate.height,
            "fps":self.rate.fps(),"fpsNum":self.rate.num,"fpsDen":self.rate.den,
            "duration":seconds(end),"program":program,"clean":clean,"layers":layers,
            "cuts":cuts,"markers":markers,"omissions":issues}),
        )
    }
}

/// When the take began, from its own details.
pub(super) fn began(details: &Path) -> Option<chrono::DateTime<Utc>> {
    #[derive(Deserialize)]
    struct Details {
        started_utc: chrono::DateTime<Utc>,
    }
    std::fs::symlink_metadata(details)
        .ok()
        .filter(|m| m.is_file() && m.len() <= files::MAX_BYTES as u64)?;
    let file = std::fs::File::open(details).ok()?;
    serde_json::from_reader::<_, Details>(std::io::BufReader::new(file))
        .ok()
        .map(|d| d.started_utc)
}

fn markers(master: &Path, duration: f64) -> Vec<Value> {
    #[derive(Deserialize)]
    struct Marks {
        #[serde(default)]
        markers: Vec<RecordingMarker>,
    }
    // An interrupted take keeps its marks in the unfinished details.
    let file = Some(master.with_extension("studio.json"))
        .filter(|file| file.exists())
        .unwrap_or_else(|| crate::recording::partial_path(master));
    if !std::fs::symlink_metadata(&file)
        .is_ok_and(|m| m.is_file() && m.len() <= files::MAX_BYTES as u64)
    {
        return Vec::new();
    }
    let Some(data) = std::fs::File::open(file)
        .ok()
        .and_then(|file| serde_json::from_reader::<_, Marks>(std::io::BufReader::new(file)).ok())
    else {
        return Vec::new();
    };
    data.markers
        .into_iter()
        .take(1024)
        .filter_map(|m| {
            let name = pick::public_text(&m.label, 80)?;
            Some(json!({"name":name,"at":(m.offset_ms as f64/1000.).min(duration)}))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_alignment_accounts_for_early_late_and_disconnected_feeds() {
        let first = 10_000_000_000;
        let step = 40_000_000;
        let master = Samples {
            first,
            last: first + step * 24,
            pts: step * 24,
            count: 25,
            invalid: 0,
        };
        let late = Samples {
            first: first + step * 3,
            ..master
        };
        let s = Span::overlap(master, late, step, None).unwrap();
        assert_eq!((s.start, s.end, s.source), (step * 3, step * 25, 0));
        let early = Samples {
            first: first - step * 2,
            ..master
        };
        let s = Span::overlap(master, early, step, Some(first + step * 12)).unwrap();
        assert_eq!((s.start, s.end, s.source), (0, step * 12, step * 2));
        assert!(Span::overlap(master, late, step, Some(first + step)).is_none());
    }
}
