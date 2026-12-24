//! Several windows, one server and a bad network: whatever happens on the
//! way, everyone ends with the same course, it is the one that was saved, and
//! nobody's work is missing from it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_live::*;
use serde_json::{json, Map, Value};

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

struct Window {
    user: String,
    socket: Option<u64>,
    joined: bool,
    shared: Shared,
    doc: Arc<Course>,
    /// On the way there and back.
    out: VecDeque<String>,
    inbox: VecDeque<String>,
}

struct World {
    rng: Rng,
    room: Option<Room>,
    saved: (Arc<Course>, u64),
    windows: Vec<Window>,
    next: u64,
    now: u64,
    /// Names people gave things, which nobody else changed: by thing.
    work: BTreeMap<String, String>,
}

impl World {
    fn new(seed: u64, people: usize) -> Self {
        let v: Value = serde_json::from_str(include_str!("../../../examples/courses/hiking-safety.json")).unwrap();
        let course: Arc<Course> = Arc::new(serde_json::from_value(v).unwrap());
        let windows = (0..people)
            .map(|n| Window { user: format!("u{n}"), socket: None, joined: false, shared: Shared::new(course.clone(), 1), doc: course.clone(), out: VecDeque::new(), inbox: VecDeque::new() })
            .collect();
        World { rng: Rng(seed), room: None, saved: (course, 1), windows, next: 0, now: 1_000, work: BTreeMap::new() }
    }

    fn envelope(w: &Window, room: &str, kind: &str, payload: Map<String, Value>) -> String {
        Envelope::new(kind, room, &w.user, 0, 0, payload).json()
    }

    fn deliver(&mut self, out: Vec<Out>) {
        let room = self.room.as_ref().unwrap();
        for o in out {
            for s in room.reach(&o.to) {
                if let Some(w) = self.windows.iter_mut().find(|w| w.socket == Some(s)) {
                    w.inbox.push_back(o.message.json());
                }
            }
        }
    }

    fn connect(&mut self, n: usize) {
        self.next += 1;
        let id = self.saved.0.id.to_string();
        let room = self.room.get_or_insert_with(|| Room::new(&id));
        let w = &mut self.windows[n];
        room.open(self.next, &w.user, &w.user, true, self.now).unwrap();
        let out = room.found(self.saved.1, self.now);
        w.socket = Some(self.next);
        w.joined = false;
        w.out.clear();
        w.inbox.clear();
        w.out.push_back(Self::envelope(w, &id, "hello", payload(&w.shared.has())));
        self.deliver(out);
    }

    fn drop_connection(&mut self, n: usize) {
        if let Some(s) = self.windows[n].socket.take() {
            self.windows[n].joined = false;
            if self.room.as_mut().unwrap().close(s, self.now).0 {
                self.room = None;
            }
        }
    }

    /// Read the course again and put this window's own work on it.
    fn read_again(&mut self, n: usize) {
        self.drop_connection(n);
        let (course, revision) = self.saved.clone();
        let w = &mut self.windows[n];
        w.doc = w.shared.moved_on(course, revision, &w.doc).expect("nobody changed the same thing");
    }

    fn server_reads(&mut self, n: usize) {
        let (Some(s), Some(text)) = (self.windows[n].socket, self.windows[n].out.pop_front()) else { return };
        let out = self.room.as_mut().unwrap().receive(s, &text, self.now).unwrap();
        self.deliver(out);
    }

    fn window_reads(&mut self, n: usize) {
        let w = &mut self.windows[n];
        let Some(text) = w.inbox.pop_front() else { return };
        let m: Envelope = serde_json::from_str(&text).unwrap();
        match m.kind.as_str() {
            "welcome" => {
                let hi: Welcome = m.read().unwrap();
                if hi.stale {
                    return self.read_again(n);
                }
                w.doc = w.shared.joined(hi.at, hi.saved, hi.edits, &w.doc);
                w.joined = true;
            }
            _ if !w.joined => {}
            "edit" => w.doc = w.shared.received(m.read().unwrap(), &w.doc).unwrap(),
            "placed" => w.shared.placed(m.read::<Placed>().unwrap().seq.expect("nothing is locked")).unwrap(),
            "saved" => {
                let s: Saved = m.read().unwrap();
                if s.at.log == w.shared.at.log {
                    w.shared.saved(s.revision, s.at.seq);
                } else {
                    self.read_again(n);
                }
            }
            _ => {}
        }
    }

    fn send(&mut self, n: usize) {
        let id = self.saved.0.id.to_string();
        let w = &mut self.windows[n];
        if w.joined {
            if let Some((edit, p)) = w.shared.next(&w.doc) {
                let m = Self::envelope(w, &id, "edit", serde_json::from_value(json!({ "id": edit, "patch": p })).unwrap());
                w.out.push_back(m);
            }
        }
    }

    fn save(&mut self, n: usize) {
        let w = &self.windows[n];
        let Some(course) = w.shared.to_save().filter(|_| w.joined) else { return };
        // The store refuses a save of anything but the latest.
        if w.shared.revision != self.saved.1 {
            return;
        }
        let at = Position::from_header(&w.shared.at.header());
        self.saved = (course, self.saved.1 + 1);
        if let Some(room) = &mut self.room {
            let out = room.was_saved(self.saved.1, at, self.now);
            self.deliver(out);
        }
    }

    /// Someone works on something of their own, the way the studio does it.
    fn work(&mut self, n: usize) {
        let count = self.windows.len();
        let mut c = (*self.windows[n].doc).clone();
        let what = self.rng.below(10);
        let tag = format!("work {} of u{n}", self.next + self.now);
        let mut slides: Vec<_> = c.scenes.iter_mut().flat_map(|s| s.slides.iter_mut()).collect();
        let i = self.rng.below(slides.len());
        match what {
            // On any slide, each on their own blocks.
            0..=5 => {
                let slide = &mut slides[i];
                let blocks = &mut slide.base.blocks;
                let own: Vec<usize> = (0..blocks.len()).filter(|b| blocks[*b].id().as_str().bytes().map(usize::from).sum::<usize>() % count == n).collect();
                if own.is_empty() {
                    return;
                }
                let b = &mut blocks[own[self.rng.below(own.len())]];
                b.base.name = Some(tag.clone());
                self.work.insert(b.id().to_string(), tag);
            }
            // A new block, on top or below.
            6 | 7 => {
                let Some(mut b) = slides[i].base.blocks.first().map(scormcraft_edit::with_fresh_ids) else { return };
                b.base.name = Some(tag.clone());
                self.work.insert(b.id().to_string(), tag);
                let at = self.rng.below(slides[i].base.blocks.len() + 1);
                slides[i].base.blocks.insert(at, b);
            }
            // The order of slides, which everyone changes; no work is lost by that.
            _ => {
                let (s, t) = (self.rng.below(c.scenes.len()), self.rng.below(c.scenes.len()));
                if c.scenes[s].slides.len() < 2 {
                    return;
                }
                let k = self.rng.below(c.scenes[s].slides.len());
                let slide = c.scenes[s].slides.remove(k);
                let k = self.rng.below(c.scenes[t].slides.len() + 1);
                c.scenes[t].slides.insert(k, slide);
            }
        }
        self.windows[n].doc = Arc::new(c);
    }

    fn settle(&mut self) {
        for _ in 0..200 {
            for n in 0..self.windows.len() {
                if self.windows[n].socket.is_none() {
                    self.connect(n);
                }
                self.send(n);
                while self.windows[n].socket.is_some() && !(self.windows[n].out.is_empty() && self.windows[n].inbox.is_empty()) {
                    self.server_reads(n);
                    self.window_reads(n);
                }
            }
            let quiet = self.windows.iter().all(|w| w.joined && w.inbox.is_empty() && w.shared.is_sent(&w.doc));
            if quiet && self.windows.iter().all(|w| w.shared.to_save().is_none()) {
                return;
            }
            if quiet {
                self.save(0);
            }
        }
        panic!("it never came to rest");
    }

    fn check(&self, seed: u64) {
        for w in &self.windows {
            assert!(w.doc == self.saved.0, "seed {seed}: {} has something else than what was saved", w.user);
        }
        let blocks: BTreeMap<String, String> =
            self.saved.0.slides().flat_map(|s| s.all_blocks()).map(|b| (b.id().to_string(), b.base.name.clone().unwrap_or_default())).collect();
        for (id, name) in &self.work {
            assert_eq!(blocks.get(id), Some(name), "seed {seed}: someone's work is missing");
        }
    }
}

fn run(seed: u64, restarts: bool) {
    let mut w = World::new(seed * 7919 + 1, 2 + (seed % 3) as usize);
    for _ in 0..70 {
        w.now += 10;
        w.next += 1;
        let n = w.rng.below(w.windows.len());
        match w.rng.below(20) {
            0..=4 => w.work(n),
            5..=7 => w.send(n),
            8..=11 => w.server_reads(n),
            12..=15 => w.window_reads(n),
            16 => w.save(n),
            17 => w.drop_connection(n),
            18 if restarts && w.rng.below(4) == 0 => {
                for n in 0..w.windows.len() {
                    w.windows[n].socket = None;
                    w.windows[n].joined = false;
                }
                w.room = None;
            }
            _ => {
                if w.windows[n].socket.is_none() {
                    w.connect(n);
                }
            }
        }
    }
    w.settle();
    w.check(seed);
}

/// Some runs, at the same time. `SCORMCRAFT_SEEDS=200` tries more of them.
fn runs(from: u64, restarts: bool) {
    let n: u64 = std::env::var("SCORMCRAFT_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(12);
    std::thread::scope(|s| {
        for t in 0..4 {
            s.spawn(move || (from..from + n).filter(|seed| seed % 4 == t).for_each(|seed| run(seed, restarts)));
        }
    });
}

#[test]
fn everyone_ends_with_the_same_course_and_nothing_is_missing() {
    runs(0, false);
}

/// The server forgets the edits it had. Every window still has them.
#[test]
fn a_restarted_server_loses_nothing() {
    runs(100, true);
}
