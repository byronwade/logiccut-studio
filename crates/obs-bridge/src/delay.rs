//! What viewers may see, and when. No engine calls, no threads, no clock of its own.
//!
//! The encoders feed a hold. Every packet that is about to leave for a place is a slot: it keeps its
//! time stamps and gets the contents of an older packet, or of the card. A slot's own contents are never
//! an answer here, so a fault can show the card but never the present.
//!
//! Three rules carry everything:
//! - a picture leaves only when it is at least as old as the delay, and not hidden;
//! - pictures are changed only where no earlier picture still waits for its turn (a clean cut);
//! - held pictures come back only at a key frame, and nothing is shown twice.
use std::collections::{BTreeMap, VecDeque};

pub type Us = i64;
/// Off still means a moment: long enough that the hold always has the picture before it is due.
pub const LEAST: Us = 500_000;
pub const MOST: Us = 15 * 60 * 1_000_000;
/// One AAC frame at 48 kHz.
const SOUND: Us = 21_333;
/// Silence reaches this far around everything hidden, because a sound frame carries some of its neighbor.
const MARGIN: Us = 2 * SOUND;
/// Sound that is this far from its picture is lined up again.
const ADRIFT: Us = 60_000;
/// A return that just missed its key frame may still take it, that many pictures late.
const LATE: i64 = 5;
const FOREVER: Us = Us::MAX;

/// `at` is the engine's own time of the packet (`sys_dts_usec`), the same in every output of an encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub dts: i64,
    pub pts: i64,
    pub at: Us,
    pub key: bool,
    pub size: usize,
}

struct Entry<P> {
    stamp: Stamp,
    /// No picture before this one is shown after it.
    clean: bool,
    packet: P,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// Until somebody releases it.
    Open,
    /// Until the first key frame at or after this moment, because only there held pictures can come back.
    KeyAfter(Us),
    At(Us),
}
#[derive(Clone, Copy, Debug)]
struct Hidden {
    from: Us,
    end: End,
}

/// The packets of the last minutes, with numbers that stay when old ones are forgotten.
struct Hold<P> {
    frame: f64,
    step: i64,
    first: i64,
    video: VecDeque<Entry<P>>,
    keys: VecDeque<i64>,
    lead: Option<i64>,
    top: i64,
    sound_first: i64,
    sound: VecDeque<Entry<P>>,
    hidden: Vec<Hidden>,
    bytes: usize,
}

impl<P> Hold<P> {
    fn new(fps_num: u32, fps_den: u32) -> Self {
        Self {
            frame: 1e6 * f64::from(fps_den) / f64::from(fps_num),
            step: i64::from(fps_den.max(1)),
            first: 0,
            video: VecDeque::new(),
            keys: VecDeque::new(),
            lead: None,
            top: 0,
            sound_first: 0,
            sound: VecDeque::new(),
            hidden: vec![],
            bytes: 0,
        }
    }
    fn feed_video(&mut self, stamp: Stamp, packet: P) {
        let lead = *self.lead.get_or_insert(stamp.pts - stamp.dts);
        // The time stamps run in steps of the frame rate's divisor: 1, or 1001 at 29.97.
        let clean = match self.video.back() {
            Some(before) => self.top == before.stamp.dts + lead,
            None => stamp.key,
        };
        self.top = if self.video.is_empty() { stamp.pts } else { self.top.max(stamp.pts) };
        if stamp.key {
            self.keys.push_back(self.end());
            for h in &mut self.hidden {
                if matches!(h.end, End::KeyAfter(t) if stamp.at >= t) {
                    h.end = End::At(stamp.at);
                }
            }
        }
        self.bytes += stamp.size;
        self.video.push_back(Entry { stamp, clean, packet });
    }
    fn feed_sound(&mut self, stamp: Stamp, packet: P) {
        self.bytes += stamp.size;
        self.sound.push_back(Entry { stamp, clean: true, packet });
    }
    /// One past the newest picture.
    fn end(&self) -> i64 {
        self.first + self.video.len() as i64
    }
    fn get(&self, i: i64) -> Option<&Entry<P>> {
        usize::try_from(i - self.first).ok().and_then(|n| self.video.get(n))
    }
    fn is_key(&self, i: i64) -> bool {
        self.get(i).is_some_and(|e| e.stamp.key)
    }
    /// The number that belongs to a moment. A slot may be a little ahead of the hold, never before its start.
    fn index_at(&self, at: Us) -> Option<i64> {
        let half = (self.frame / 2.0) as Us;
        let n = self.video.partition_point(|e| e.stamp.at <= at + half);
        let i = n.checked_sub(1)?;
        Some(self.first + i as i64 + ((at - self.video[i].stamp.at) as f64 / self.frame).round() as i64)
    }
    /// The moment at which the camera saw this picture.
    fn seen(&self, e: &Entry<P>) -> Us {
        let late = (e.stamp.pts - e.stamp.dts - self.lead.unwrap_or(0)) / self.step;
        e.stamp.at + (late as f64 * self.frame).round() as Us
    }
    fn is_hidden(&self, t: Us, pad: Us) -> bool {
        self.hidden.iter().any(|h| {
            let end = if let End::At(end) = h.end { end } else { FOREVER };
            t >= h.from.saturating_sub(pad) && t < end.saturating_add(pad)
        })
    }
    /// The whole piece from `i` to its next clean cut is there and not hidden.
    fn open(&self, i: i64) -> bool {
        let mut j = i;
        while let Some(e) = self.get(j) {
            if j > i && e.clean {
                break;
            }
            if self.is_hidden(self.seen(e), 0) {
                return false;
            }
            j += 1;
        }
        j > i
    }
    fn hide(&mut self, from: Us, end: End) {
        let end = match end {
            End::KeyAfter(t) => self.key_after(t).map_or(end, End::At),
            other => other,
        };
        self.hidden.push(Hidden { from, end });
    }
    fn key_after(&self, t: Us) -> Option<Us> {
        self.keys.iter().filter_map(|k| self.get(*k)).map(|e| e.stamp.at).find(|at| *at >= t)
    }
    /// Takes out what nobody needs any more. The caller lets go of it after the lock is open again.
    fn forget(&mut self, keep: i64, out: &mut Vec<P>) {
        while self.first < keep && self.video.len() > 1 {
            let e = self.video.pop_front().unwrap();
            self.bytes -= e.stamp.size;
            self.first += 1;
            out.push(e.packet);
        }
        while self.keys.front().is_some_and(|k| *k < self.first) {
            self.keys.pop_front();
        }
        let Some(from) = self.video.front().map(|e| e.stamp.at) else { return };
        while self.sound.front().is_some_and(|e| e.stamp.at < from - 1_000_000) {
            let e = self.sound.pop_front().unwrap();
            self.bytes -= e.stamp.size;
            self.sound_first += 1;
            out.push(e.packet);
        }
        self.hidden.retain(|h| !matches!(h.end, End::At(end) if end < from - 1_000_000));
    }
}

/// One closed group of the card, and the lengths at which it may be cut.
struct Group<P> {
    packets: Vec<(Stamp, P)>,
    cuts: Vec<usize>,
}
impl<P> Group<P> {
    fn best(&self, sent: usize, room: usize) -> Option<usize> {
        self.cuts.iter().copied().filter(|c| *c > sent && c - sent <= room).max()
    }
}

/// What viewers see while nothing may be shown: a few encoded seconds, and silence.
pub struct Card<P> {
    groups: Vec<Group<P>>,
    silence: Vec<(Stamp, P)>,
}
impl<P> Card<P> {
    /// Every group starts with a key frame and is complete in itself. None if the pictures cannot be used.
    pub fn new(groups: Vec<Vec<(Stamp, P)>>, silence: Vec<(Stamp, P)>) -> Option<Self> {
        if groups.is_empty() || silence.is_empty() {
            return None;
        }
        let groups = groups
            .into_iter()
            .map(|packets| {
                let first = packets.first().filter(|(s, _)| s.key)?.0;
                let (lead, mut top, mut cuts) = (first.pts - first.dts, first.pts, vec![]);
                for (n, (s, _)) in packets.iter().enumerate() {
                    if n > 0 && s.key {
                        return None;
                    }
                    top = top.max(s.pts);
                    if top == s.dts + lead {
                        cuts.push(n + 1);
                    }
                }
                (cuts.last() == Some(&packets.len())).then_some(Group { packets, cuts })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { groups, silence })
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Cursor {
    group: usize,
    sent: usize,
    end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Showing {
    Card,
    Held,
}

/// One connection's way through the hold.
struct Place {
    delay: i64,
    want: Option<i64>,
    /// The last picture that viewers of this place were given.
    shown: i64,
    showing: Showing,
    cursor: Option<Cursor>,
    turn: usize,
    silent: usize,
    sound: Option<i64>,
    last_dts: Option<i64>,
    slot: Option<i64>,
    slot_at: Us,
    actual: Us,
    sees: Option<Us>,
    connections: u32,
}

/// A packet that may leave now, and whether it is the show or the card.
pub struct Picked<'a, P> {
    pub stamp: Stamp,
    pub packet: &'a P,
    pub held: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Viewers get the card at the moment.
    pub card: bool,
    /// The delay that is promised now. Until a longer one has begun this is still the old one.
    pub delay: Us,
    /// When the picture was taken that viewers got last.
    pub sees: Option<Us>,
    pub connections: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hid {
    /// So much of it had left already and cannot be taken back.
    pub missed: Us,
}

pub struct Show<P> {
    hold: Hold<P>,
    card: Card<P>,
    places: BTreeMap<u64, Place>,
    delay: i64,
    pause: bool,
    ending: Option<Us>,
    over: bool,
}

impl<P> Show<P> {
    /// `now` is the moment of Go live. Nothing from before it is ever shown.
    pub fn new(fps_num: u32, fps_den: u32, card: Card<P>, delay: Us, now: Us) -> Self {
        let mut hold = Hold::new(fps_num, fps_den);
        hold.hide(Us::MIN, End::KeyAfter(now));
        let delay = pictures(hold.frame, delay);
        Self { hold, card, places: BTreeMap::new(), delay, pause: false, ending: None, over: false }
    }

    // ---- from the encoders
    pub fn feed_video(&mut self, stamp: Stamp, packet: P) -> Vec<P> {
        self.hold.feed_video(stamp, packet);
        let mut old = vec![];
        if stamp.key {
            let keep = self.needed();
            self.hold.forget(keep, &mut old);
        }
        old
    }
    pub fn feed_sound(&mut self, stamp: Stamp, packet: P) {
        self.hold.feed_sound(stamp, packet);
    }
    /// The oldest picture that somebody may still ask for.
    fn needed(&self) -> i64 {
        let (newest, second) = (self.hold.end(), (1e6 / self.hold.frame).ceil() as i64);
        let now = self.hold.video.back().map_or(0, |e| e.stamp.at);
        let idle = newest - self.delay - 5 * second;
        self.places.values().fold(idle, |keep, p| {
            let most = p.delay.max(p.want.unwrap_or(0));
            let need = match (p.slot, p.showing) {
                // Lost its connection. When it comes back it starts at its delay, not where it stopped.
                (Some(_), _) if now - p.slot_at > 10_000_000 => newest - most,
                (Some(_), Showing::Held) => p.shown,
                (Some(slot), Showing::Card) => slot - most,
                (None, _) => newest - most,
            };
            keep.min(need - 5 * second)
        })
    }
    pub fn bytes(&self) -> usize {
        self.hold.bytes
    }

    // ---- places
    pub fn add(&mut self, id: u64) {
        self.places.insert(
            id,
            Place {
                delay: self.delay,
                want: None,
                shown: -1,
                showing: Showing::Card,
                cursor: None,
                turn: 0,
                silent: 0,
                sound: None,
                last_dts: None,
                slot: None,
                slot_at: Us::MIN / 2,
                actual: 0,
                sees: None,
                connections: 0,
            },
        );
    }
    pub fn remove(&mut self, id: u64) {
        self.places.remove(&id);
    }
    pub fn report(&self, id: u64) -> Option<Report> {
        self.places.get(&id).map(|p| Report {
            card: p.showing == Showing::Card,
            delay: (p.delay as f64 * self.hold.frame).round() as Us,
            sees: p.sees,
            connections: p.connections,
        })
    }

    // ---- what a person can do
    /// Changes the delay while the stream runs. Longer shows the card for the added time and loses
    /// nothing. Shorter is one straight cut.
    pub fn set_delay(&mut self, delay: Us) {
        self.delay = pictures(self.hold.frame, delay);
        for p in self.places.values_mut() {
            p.want = (p.delay != self.delay).then_some(self.delay);
        }
    }
    /// Hides the last seconds. They are gone for good, the show goes on by itself after them.
    pub fn hide_last(&mut self, now: Us, back: Us) -> Hid {
        let from = now.saturating_sub(back.max(0));
        self.hold.hide(from, End::KeyAfter(now));
        self.missed(from, now)
    }
    /// Viewers get the card at once, and nothing of what they have not seen yet.
    pub fn hide_all(&mut self, now: Us) {
        self.hold.hide(Us::MIN, End::KeyAfter(now));
    }
    /// A break that can reach back. What viewers have not seen before it still plays.
    pub fn pause(&mut self, now: Us, back: Us) -> Hid {
        let from = now.saturating_sub(back.max(0));
        if !self.pause {
            self.pause = true;
            self.hold.hide(from, End::Open);
        }
        self.missed(from, now)
    }
    pub fn resume(&mut self, now: Us) {
        if self.pause && self.ending.is_none() {
            self.pause = false;
            self.release(now);
        }
    }
    pub fn paused(&self) -> bool {
        self.pause
    }
    /// The show ends now, and viewers may see it to its end. `rest` says how long that takes.
    pub fn finish(&mut self, now: Us) {
        if self.ending.is_none() {
            self.ending = Some(now);
            self.hold.hide(now, End::Open);
        }
    }
    /// How long the last picture still needs. Zero when it has left for every place that is connected.
    pub fn rest(&self, now: Us) -> Option<Us> {
        let end = self.ending?;
        Some(
            self.places
                .values()
                .filter(|p| p.slot.is_some() && now - p.slot_at < 10_000_000)
                .map(|p| end + (p.delay as f64 * self.hold.frame) as Us - p.slot_at)
                .max()
                .unwrap_or(0)
                .max(0),
        )
    }
    /// Nothing more of the show leaves, whatever happens before the connection is closed.
    pub fn end_now(&mut self, now: Us) {
        self.ending.get_or_insert(now);
        self.over = true;
    }
    fn release(&mut self, now: Us) {
        let end = self.hold.key_after(now).map_or(End::KeyAfter(now), End::At);
        for h in self.hold.hidden.iter_mut().filter(|h| h.end == End::Open) {
            h.end = end;
        }
    }
    fn missed(&self, from: Us, now: Us) -> Hid {
        let last = self.places.values().filter_map(|p| p.sees).max().unwrap_or(from);
        Hid { missed: (last.min(now) - from).max(0) }
    }

    // ---- for each packet that is about to leave
    pub fn video(&mut self, id: u64, slot: Stamp) -> Picked<'_, P> {
        let (hold, card) = (&self.hold, &self.card);
        let Some(p) = self.places.get_mut(&id) else { return first(card) };
        p.slot_at = slot.at;
        // A new connection starts its clock again. It begins with the card, and so with a key frame.
        if p.last_dts.is_none_or(|before| slot.dts <= before) {
            p.connections += 1;
            p.showing = Showing::Card;
            p.cursor = None;
        }
        p.last_dts = Some(slot.dts);
        if self.over {
            p.cover();
            return p.next_card(card, None);
        }
        p.slot = hold.index_at(slot.at);
        let Some(s) = p.slot else {
            p.cover();
            return p.next_card(card, None);
        };
        if p.showing == Showing::Held {
            let mut i = p.shown + 1;
            // Inside a piece the next picture belongs to the one before, so it goes on.
            if hold.get(i).is_none_or(|e| e.clean) {
                match p.want {
                    Some(w) if w > p.delay && hold.is_key(i) => p.cover(),
                    Some(w) if w < p.delay => {
                        let near = |k: &&i64| **k > p.shown && s - **k >= w && s - **k < w + LATE;
                        if let Some(k) = hold.keys.iter().rev().find(near).copied() {
                            (p.delay, p.want, p.sound, i) = (w, None, None, k);
                        }
                    }
                    _ => {}
                }
                if p.showing == Showing::Held && !p.may_show(hold, i, slot.at, s) {
                    p.cover();
                }
            }
            if p.showing == Showing::Held {
                if let Some(e) = hold.get(i) {
                    return p.give(hold, e, i, slot.at);
                }
                p.cover();
            }
        }
        // Behind the card every change of the delay counts at once.
        if let Some(w) = p.want.take() {
            p.delay = w;
        }
        let due = s - p.delay;
        if p.cursor.is_none_or(|c| card.groups[c.group].cuts.contains(&c.sent)) {
            let ready = |k: &&i64| **k > p.shown && **k <= due && **k > due - LATE;
            let k = hold.keys.iter().rev().find(ready).copied();
            if let Some(k) = k.filter(|k| p.may_show(hold, *k, slot.at, s)) {
                p.showing = Showing::Held;
                p.sound = None;
                return p.give(hold, hold.get(k).unwrap(), k, slot.at);
            }
        }
        // The card ends exactly where the show comes back.
        let back = hold.keys.iter().copied().find(|k| *k > due.max(p.shown) && hold.open(*k));
        p.next_card(card, back.map(|k| (k - due) as usize))
    }

    pub fn sound(&mut self, id: u64, slot: Stamp) -> Picked<'_, P> {
        let (hold, card) = (&self.hold, &self.card);
        let Some(p) = self.places.get_mut(&id) else {
            let (stamp, packet) = &card.silence[0];
            return Picked { stamp: *stamp, packet, held: false };
        };
        if p.showing == Showing::Held && !self.over {
            let t = slot.at - p.actual;
            let entry = |i: i64| usize::try_from(i - hold.sound_first).ok().and_then(|n| hold.sound.get(n));
            let old = |e: &Entry<P>| (slot.at - e.stamp.at + SOUND / 2) as f64 >= p.delay as f64 * hold.frame;
            let fine = |e: &Entry<P>| (e.stamp.at - t).abs() < ADRIFT && old(e);
            let next = p.sound.map(|i| i + 1).filter(|i| entry(*i).is_none_or(fine));
            // Out of step, for example after a gap: the sound that belongs to the picture, or the one before it.
            let i = next.unwrap_or_else(|| {
                hold.sound_first + hold.sound.partition_point(|e| e.stamp.at <= t + SOUND / 2 && old(e)) as i64 - 1
            });
            p.sound = Some(i);
            if let Some(e) = entry(i).filter(|e| old(e) && !hold.is_hidden(e.stamp.at, MARGIN)) {
                return Picked { stamp: e.stamp, packet: &e.packet, held: true };
            }
        }
        p.silent = (p.silent + 1) % card.silence.len();
        let (stamp, packet) = &card.silence[p.silent];
        Picked { stamp: *stamp, packet, held: false }
    }
}

/// The first picture of the card: complete in itself, so it is right at any place.
fn first<P>(card: &Card<P>) -> Picked<'_, P> {
    let (stamp, packet) = &card.groups[0].packets[0];
    Picked { stamp: *stamp, packet, held: false }
}

fn pictures(frame: f64, delay: Us) -> i64 {
    (delay.clamp(LEAST, MOST) as f64 / frame - 1e-6).ceil() as i64
}

impl Place {
    fn cover(&mut self) {
        if self.showing == Showing::Held {
            self.cursor = None;
        }
        self.showing = Showing::Card;
        self.sound = None;
    }
    /// Old enough, by count and by clock, and not hidden up to its next clean cut.
    fn may_show<P>(&self, hold: &Hold<P>, i: i64, at: Us, slot: i64) -> bool {
        slot - i >= self.delay
            && hold.get(i).is_some_and(|e| (at - e.stamp.at) as f64 >= (self.delay as f64 - 0.5) * hold.frame)
            && hold.open(i)
    }
    fn give<'a, P>(&mut self, hold: &Hold<P>, e: &'a Entry<P>, i: i64, at: Us) -> Picked<'a, P> {
        self.shown = i;
        self.actual = at - e.stamp.at;
        self.sees = Some(hold.seen(e));
        self.cursor = None;
        Picked { stamp: e.stamp, packet: &e.packet, held: true }
    }
    /// `room`: so many pictures until the show comes back, if that is known.
    fn next_card<'a, P>(&mut self, card: &'a Card<P>, room: Option<usize>) -> Picked<'a, P> {
        let fits = |group: &Group<P>, sent: usize| {
            let all = group.packets.len();
            match room {
                Some(room) if all - sent > room => group.best(sent, room),
                _ => Some(all),
            }
        };
        let mut c = match self.cursor {
            Some(mut c) => {
                let group = &card.groups[c.group];
                if c.sent < group.packets.len() && group.cuts.contains(&c.sent) {
                    c.end = fits(group, c.sent).unwrap_or(c.sent);
                }
                c
            }
            None => Cursor::default(),
        };
        if c.sent >= c.end {
            self.turn = (self.turn + 1) % card.groups.len();
            let group = &card.groups[self.turn];
            c = Cursor { group: self.turn, sent: 0, end: fits(group, 0).unwrap_or(group.packets.len()) };
        }
        let (stamp, packet) = &card.groups[c.group].packets[c.sent];
        c.sent += 1;
        self.cursor = Some(c);
        Picked { stamp: *stamp, packet, held: false }
    }
}
