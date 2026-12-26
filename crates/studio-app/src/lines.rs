//! Which internet line carries which place. No sockets, no threads, no clock of its own.
//!
//! The program says once or twice a second what it sees. The answer is a short list of things to do: ask a
//! place whether it answers over a line, connect a place over a line, or let a place rest.
//!
//! - A place that stops is not a line that stops. Both lines are asked before anything moves.
//! - The first place in the list is the one that matters most. It moves first and comes back last.
//! - One change at a time, and the next only after calm. A line that failed twice is trusted later.
use std::collections::VecDeque;

pub type Ms = i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Only softer pictures and new tries on the same line.
    Softer,
    /// The same, then the next line in the list.
    OtherLine,
}

#[derive(Clone, Debug)]
pub struct Rules {
    /// Nothing left for so long: the connection is broken.
    pub silent: Ms,
    /// A new connection must stand after so long.
    pub connect: Ms,
    /// Slower than this for `slow`: the line cannot carry a picture.
    pub slow_kbps: i64,
    pub slow: Ms,
    /// A place counts as well again after so long.
    pub calm: Ms,
    /// The main line must answer for so long before it is offered again.
    pub steady: Ms,
    pub steady_most: Ms,
    /// How long a question to a place may take.
    pub probe: Ms,
    /// How often the main line is asked while it is not in use.
    pub look: Ms,
    /// Waits between tries. The last one repeats.
    pub waits: [Ms; 4],
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            silent: 4_000,
            connect: 10_000,
            slow_kbps: 1_000,
            slow: 15_000,
            calm: 10_000,
            steady: 120_000,
            steady_most: 30 * 60_000,
            probe: 2_500,
            look: 10_000,
            waits: [2_000, 3_000, 5_000, 8_000],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Up,
    Down,
    /// The place answered and said no, for example to a wrong key. Trying again would not help.
    Refused,
}

/// What the engine says about one place. `turn` is the number from the last `Connect`, so that news about
/// an older connection is never taken for news about this one.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub place: u32,
    pub turn: u32,
    pub link: Link,
    pub bytes: u64,
    /// The line is what holds the picture back: packets wait, or the quality was turned down.
    pub held_back: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Does this place answer over this line? The answer comes back through `probed`.
    Probe { place: u32, line: usize },
    Connect { place: u32, line: usize, turn: u32 },
    Rest { place: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    Connecting,
    Sending,
    Weak,
    Trying,
    /// Waits for the main line, because the other one has no room for it.
    Waiting,
    Refused,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub place: u32,
    pub line: usize,
    pub now: Now,
}

/// One thing to tell the person, the most important first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Fine,
    PcBusy,
    /// Neither line reaches anything.
    NoInternet,
    /// The main line has answered long enough. Going back is one press.
    MainBack,
    OnOther { line: usize },
    Weak { line: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Cut,
    Slow,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// A connection was asked for, or runs.
    Going,
    Looking { until: Ms, why: Why },
    Pause { until: Ms },
    Resting,
    Refused,
}

struct Place {
    id: u32,
    line: usize,
    turn: u32,
    state: State,
    up: bool,
    asked: Ms,
    bytes: u64,
    /// When bytes last left.
    moved: Ms,
    window: VecDeque<(Ms, u64)>,
    slow: Option<Ms>,
    calm: Option<Ms>,
    tries: usize,
    /// How often a connection broke although the place answered over this line.
    broke: usize,
    /// The place that changed its line last has the highest number.
    order: u32,
    own: Option<bool>,
    other: Option<(usize, Option<bool>)>,
}

#[derive(Clone, Copy, Default)]
struct Line {
    up: bool,
    /// It was left because it failed. Slowness alone does not bring anybody back before this.
    bad_until: Ms,
    fails: u32,
    /// A place had to rest here, so no other may join.
    full: bool,
}

pub struct Keeper {
    pub rules: Rules,
    pub plan: Plan,
    /// Change back without asking.
    pub by_itself: bool,
    places: Vec<Place>,
    lines: Vec<Line>,
    changes: u32,
    pc_busy: bool,
    main_ok: Option<Ms>,
    main_asked: Ms,
    steady: Ms,
    returned: Option<Ms>,
    returning: bool,
    stay: bool,
}

impl Keeper {
    /// `lines` is how many lines there are. The first is the main one.
    pub fn new(plan: Plan, lines: usize) -> Self {
        let rules = Rules::default();
        Self {
            steady: rules.steady,
            rules,
            plan,
            by_itself: false,
            places: vec![],
            lines: vec![Line { up: true, ..Line::default() }; lines.max(1)],
            changes: 0,
            pc_busy: false,
            main_ok: None,
            main_asked: Ms::MIN / 2,
            returned: None,
            returning: false,
            stay: false,
        }
    }

    /// A new place starts on the line that carries the first one, unless that line has no room.
    pub fn add(&mut self, now: Ms, id: u32) -> Do {
        let line = self.places.first().map_or(0, |p| p.line);
        let line = if self.lines[line].full { 0 } else { line };
        self.places.push(Place {
            id,
            line,
            turn: 1,
            state: State::Going,
            up: false,
            asked: now,
            bytes: 0,
            moved: now,
            window: VecDeque::new(),
            slow: None,
            calm: None,
            tries: 0,
            broke: 0,
            order: 0,
            own: None,
            other: None,
        });
        Do::Connect { place: id, line, turn: 1 }
    }
    pub fn remove(&mut self, id: u32) {
        self.places.retain(|p| p.id != id);
    }
    /// The person pressed Try again, for example after a wrong key was corrected.
    pub fn again(&mut self, now: Ms, id: u32) -> Option<Do> {
        let i = self.at(id)?;
        (self.places[i].tries, self.places[i].broke) = (0, 0);
        let mut out = vec![];
        self.connect(i, self.places[i].line, now, &mut out);
        out.pop()
    }
    /// Change back to the main line, one place after the other.
    pub fn go_back(&mut self) {
        self.returning = true;
    }
    /// Do not offer the main line again until it has failed once more.
    pub fn stay(&mut self) {
        self.stay = true;
        self.returning = false;
    }

    pub fn views(&self) -> Vec<View> {
        self.places
            .iter()
            .map(|p| View {
                place: p.id,
                line: p.line,
                now: match p.state {
                    State::Resting => Now::Waiting,
                    State::Refused => Now::Refused,
                    _ if p.up && p.slow.is_some() => Now::Weak,
                    _ if p.up => Now::Sending,
                    State::Going if p.tries == 0 => Now::Connecting,
                    _ => Now::Trying,
                },
            })
            .collect()
    }
    pub fn word(&self) -> Word {
        let trying = |p: &Place| !p.up && matches!(p.state, State::Looking { .. } | State::Pause { .. });
        let silent = |p: &Place| p.own != Some(true) && !matches!(p.other, Some((_, Some(true))));
        let unplugged = self.lines.iter().all(|l| !l.up);
        if unplugged || self.places.len() > 1 && self.places.iter().all(|p| trying(p) && silent(p)) {
            Word::NoInternet
        } else if self.pc_busy {
            Word::PcBusy
        } else if self.offer() {
            Word::MainBack
        } else if let Some(p) = self.places.iter().find(|p| p.line != 0) {
            Word::OnOther { line: p.line }
        } else if let Some(p) = self.places.iter().find(|p| p.up && p.slow.is_some()) {
            Word::Weak { line: p.line }
        } else {
            Word::Fine
        }
    }
    fn offer(&self) -> bool {
        self.away() && !self.stay && !self.returning && self.main_since(self.steady)
    }
    /// Everything has been well on the main line for so long. That is a setup worth keeping.
    pub fn settled(&self, now: Ms, long: Ms) -> bool {
        let well = |p: &Place| p.line == 0 && p.up && p.calm.is_some_and(|t| now - t >= long);
        !self.places.is_empty() && self.places.iter().all(well)
    }

    /// The answer to a `Probe`.
    pub fn probed(&mut self, now: Ms, place: u32, line: usize, ok: bool) {
        if let Some(i) = self.at(place) {
            let p = &mut self.places[i];
            if matches!(p.state, State::Looking { .. }) {
                if p.line == line {
                    p.own = Some(ok);
                }
                if let Some((l, answer)) = &mut p.other {
                    if *l == line {
                        *answer = Some(ok);
                    }
                }
            }
        }
        if line == 0 {
            self.main_ok = if ok { self.main_ok.or(Some(now)) } else { None };
        }
    }

    /// `up[n]` is false when line n is unplugged or has no address.
    pub fn tick(&mut self, now: Ms, up: &[bool], seen: &[Seen], pc_busy: bool) -> Vec<Do> {
        let mut out = vec![];
        self.pc_busy = pc_busy;
        for (n, line) in self.lines.iter_mut().enumerate() {
            line.up = up.get(n).copied().unwrap_or(false);
        }
        if !self.lines[0].up {
            self.main_ok = None;
        }
        for i in 0..self.places.len() {
            let p = &self.places[i];
            let news = seen.iter().find(|s| s.place == p.id && s.turn == p.turn).copied();
            self.watch(i, now, news, &mut out);
        }
        for i in 0..self.places.len() {
            self.step(i, now, &mut out);
        }
        self.main_line(now, &mut out);
        out
    }

    fn at(&self, id: u32) -> Option<usize> {
        self.places.iter().position(|p| p.id == id)
    }
    fn away(&self) -> bool {
        self.places.iter().any(|p| p.line != 0 || p.state == State::Resting)
    }
    fn main_since(&self, long: Ms) -> bool {
        self.main_ok.is_some_and(|t| self.main_asked.max(t) - t >= long)
    }
    /// Everybody on this line sends and has done so for a while.
    fn is_calm(&self, line: usize, now: Ms) -> bool {
        self.places
            .iter()
            .filter(|p| p.line == line && !matches!(p.state, State::Resting | State::Refused))
            .all(|p| p.up && p.calm.is_some_and(|t| now - t >= self.rules.calm))
    }

    /// Takes in what the engine says, and notices trouble.
    fn watch(&mut self, i: usize, now: Ms, news: Option<Seen>, out: &mut Vec<Do>) {
        let (rules, plugged, busy) = (&self.rules, self.lines[self.places[i].line].up, self.pc_busy);
        let p = &mut self.places[i];
        if !matches!(p.state, State::Going | State::Looking { why: Why::Slow, .. }) {
            return;
        }
        let link = news.map_or(Link::Connecting, |s| s.link);
        if link == Link::Refused {
            (p.state, p.up) = (State::Refused, false);
            return;
        }
        let mut trouble = None;
        if !p.up {
            if link == Link::Up {
                p.up = true;
                p.bytes = news.map_or(0, |s| s.bytes);
                p.moved = now;
                p.calm = Some(now);
            } else if link == Link::Down || !plugged || now - p.asked >= rules.connect {
                trouble = Some(Why::Cut);
            }
        } else {
            let bytes = news.map_or(p.bytes, |s| s.bytes);
            if bytes != p.bytes {
                (p.bytes, p.moved) = (bytes, now);
            }
            p.window.push_back((now, bytes));
            while p.window.len() > 2 && now - p.window[1].0 >= 5_000 {
                p.window.pop_front();
            }
            let (from, before) = p.window[0];
            let kbps = bytes.saturating_sub(before) as i64 * 8 / (now - from).max(1);
            if link == Link::Down || !plugged || now - p.moved >= rules.silent {
                trouble = Some(Why::Cut);
            } else if now - from >= 4_000 && kbps < rules.slow_kbps && news.is_some_and(|s| s.held_back) && !busy {
                if now - *p.slow.get_or_insert(now) >= rules.slow {
                    trouble = Some(Why::Slow);
                }
            } else {
                p.slow = None;
            }
            if p.slow.is_some() || now - p.moved > 1_500 {
                p.calm = None;
            } else {
                p.calm.get_or_insert(now);
            }
            if p.calm.is_some_and(|t| now - t >= rules.calm) {
                (p.tries, p.broke) = (0, 0);
            }
            if p.calm.is_some_and(|t| now - t >= 600_000) {
                self.lines[p.line].fails = 0;
            }
        }
        match trouble {
            Some(Why::Cut) => {
                (p.up, p.calm, p.slow) = (false, None, None);
                p.window.clear();
                // The first look is at once. After a failed try there is a wait.
                if p.tries == 0 {
                    self.look(i, now, Why::Cut, out);
                } else {
                    p.state = State::Pause { until: now + rules.waits[(p.tries - 1).min(3)] };
                }
            }
            Some(Why::Slow) if p.state == State::Going => self.look(i, now, Why::Slow, out),
            _ => {}
        }
    }

    /// Asks the place over its own line and over the next one.
    fn look(&mut self, i: usize, now: Ms, why: Why, out: &mut Vec<Do>) {
        let (id, line) = (self.places[i].id, self.places[i].line);
        let other = (self.plan == Plan::OtherLine)
            .then(|| {
                let good = |n: &usize| {
                    let l = self.lines[*n];
                    *n != line && l.up && (why == Why::Cut || l.bad_until <= now)
                };
                (0..self.lines.len()).find(good)
            })
            .flatten();
        let plugged = self.lines[line].up;
        if plugged {
            out.push(Do::Probe { place: id, line });
        }
        if let Some(line) = other {
            out.push(Do::Probe { place: id, line });
        }
        let p = &mut self.places[i];
        p.own = (!plugged).then_some(false);
        p.other = other.map(|l| (l, None));
        p.state = State::Looking { until: now + self.rules.probe, why };
    }

    fn step(&mut self, i: usize, now: Ms, out: &mut Vec<Do>) {
        let p = &self.places[i];
        match p.state {
            State::Pause { until } if now >= until => self.look(i, now, Why::Cut, out),
            State::Looking { until, why } => {
                let own = p.own == Some(true);
                let all = p.own.is_some() && p.other.is_none_or(|(_, answer)| answer.is_some());
                let soon = own && why == Why::Cut && p.broke < 3;
                if now > until + 5_000 {
                    self.look(i, now, why, out);
                } else if all || soon || now >= until {
                    let other = p.other.filter(|(_, answer)| *answer == Some(true)).map(|(line, _)| line);
                    match why {
                        Why::Cut => self.after_cut(i, now, own, other, out),
                        Why::Slow => self.after_slow(i, now, other, out),
                    }
                }
            }
            _ => {}
        }
    }

    fn after_cut(&mut self, i: usize, now: Ms, own: bool, other: Option<usize>, out: &mut Vec<Do>) {
        let line = self.places[i].line;
        if !own && line == 0 {
            self.main_ok = None;
        }
        // It answers and still breaks every time. If nobody else is well on this line, the line is to blame.
        let alone = !self.places.iter().any(|p| p.line == line && p.up);
        match other {
            Some(l) if (!own || self.places[i].broke >= 3 && alone) && self.may_move(i, l, now) => {
                self.connect(i, l, now, out);
            }
            // Its turn comes within the next seconds, or the other line has no room.
            Some(_) if !own => {}
            _ => {
                let p = &mut self.places[i];
                p.tries += 1;
                p.broke = if own { p.broke + 1 } else { 0 };
                if own {
                    self.connect(i, line, now, out);
                } else {
                    p.state = State::Pause { until: now + self.rules.waits[(p.tries - 1).min(3)] };
                }
            }
        }
    }

    fn after_slow(&mut self, i: usize, now: Ms, other: Option<usize>, out: &mut Vec<Do>) {
        let line = self.places[i].line;
        if let Some(l) = other {
            if self.may_move(i, l, now) {
                self.connect(i, l, now, out);
                self.start_over(line);
            }
            return;
        }
        // The other line is too narrow for everybody on it. Whoever came last waits.
        let here = |p: &&Place| p.line == line && p.state != State::Resting && p.state != State::Refused;
        if line != 0 && self.places.iter().filter(here).count() > 1 {
            let last = self.places.iter().filter(here).max_by_key(|p| p.order).map(|p| p.id);
            if let Some(last) = last.and_then(|id| self.at(id)) {
                let p = &mut self.places[last];
                (p.state, p.up, p.calm, p.slow) = (State::Resting, false, None, None);
                p.window.clear();
                out.push(Do::Rest { place: p.id });
                self.lines[line].full = true;
            }
        }
        self.start_over(line);
    }
    /// The load on this line has changed, so slowness is counted from the beginning.
    fn start_over(&mut self, line: usize) {
        for p in self.places.iter_mut().filter(|p| p.line == line) {
            p.slow = None;
            p.window.clear();
            if matches!(p.state, State::Looking { why: Why::Slow, .. }) {
                p.state = State::Going;
            }
        }
    }

    /// One at a time, the most important first, and only onto a line that is calm.
    fn may_move(&self, i: usize, to: usize, now: Ms) -> bool {
        let line = self.places[i].line;
        let before = |p: &Place| match p.state {
            State::Looking { until, .. } => p.line == line && now < until,
            State::Going => p.line == line && p.up && now - p.moved > 1_000,
            _ => false,
        };
        !self.lines[to].full && self.is_calm(to, now) && !self.places[..i].iter().any(before)
    }

    fn connect(&mut self, i: usize, line: usize, now: Ms, out: &mut Vec<Do>) {
        let from = self.places[i].line;
        if from != line {
            self.changes += 1;
            if self.places[i].state != State::Going && self.places[i].state != State::Resting {
                // Each failure keeps it out for twice as long, so that two bad lines do not take turns.
                let l = &mut self.lines[from];
                l.bad_until = now + (self.rules.steady << l.fails.min(4)).min(self.rules.steady_most);
                l.fails += 1;
            }
            if from == 0 {
                // It failed again soon after the return, so it has to prove itself for longer.
                if self.returned.take().is_some_and(|t| now - t < 600_000) {
                    self.steady = (self.steady * 2).min(self.rules.steady_most);
                }
                (self.main_ok, self.returning, self.stay) = (None, false, false);
            }
        }
        let p = &mut self.places[i];
        if from != line {
            (p.order, p.tries, p.broke) = (self.changes, 0, 0);
        }
        p.turn += 1;
        p.line = line;
        p.state = State::Going;
        p.up = false;
        p.asked = now;
        (p.slow, p.calm) = (None, None);
        p.window.clear();
        out.push(Do::Connect { place: p.id, line, turn: p.turn });
        if !self.places.iter().any(|p| p.line == from) {
            self.lines[from].full = false;
        }
    }

    /// Watches the main line while somebody is not on it, and brings them back.
    fn main_line(&mut self, now: Ms, out: &mut Vec<Do>) {
        if !self.away() {
            (self.returning, self.stay) = (false, false);
            if self.returned.is_some_and(|t| now - t >= self.rules.steady_most) {
                (self.returned, self.steady) = (None, self.rules.steady);
            }
            return;
        }
        if self.lines[0].up && now - self.main_asked >= self.rules.look {
            // A place that is well tells more about the line than one that is down itself.
            let gone = |p: &&Place| p.line != 0 || p.state == State::Resting;
            let ask = self.places.iter().find(|p| p.up).or_else(|| self.places.iter().find(gone));
            if let Some(p) = ask {
                self.main_asked = now;
                out.push(Do::Probe { place: p.id, line: 0 });
            }
        }
        if !self.main_since(self.rules.calm) || !self.is_calm(0, now) {
            return;
        }
        // Whoever rests loses nothing by trying.
        if let Some(i) = self.places.iter().position(|p| p.state == State::Resting) {
            self.connect(i, 0, now, out);
            return;
        }
        if self.returning || self.by_itself && !self.stay && self.main_since(self.steady) {
            self.returning = true;
            // The least important place finds out whether the line really holds.
            if let Some(i) = self.places.iter().rposition(|p| p.line != 0 && p.state != State::Refused) {
                self.returned = Some(now);
                self.connect(i, 0, now, out);
            }
        }
    }
}
