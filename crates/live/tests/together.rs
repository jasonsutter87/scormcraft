//! Several windows, one server and a bad network: whatever happens on the
//! way, everyone ends with the same course, it is the one that was saved, and
//! nobody's work is missing from it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_core::Validate;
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
                w.doc = w.shared.joined(hi.at, hi.saved, hi.edits, &w.doc).expect("what was saved is what everyone has");
                w.joined = true;
            }
            _ if !w.joined => {}
            "edit" => w.doc = w.shared.received(m.read().unwrap(), &w.doc).unwrap(),
            "placed" => w.shared.placed(m.read::<Placed>().unwrap().seq.expect("nothing is locked")).unwrap(),
            "saved" => {
                let s: Saved = m.read().unwrap();
                if s.at.log == w.shared.at.log {
                    assert!(w.shared.saved(s.revision, s.at.seq, s.digest.as_deref()), "what was saved is what everyone has");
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
            // What went wrong between two people's moves is put right by whoever sees it.
            if w.doc.check().is_err() {
                let mut c = (*w.doc).clone();
                while let Some(empty) = c.scenes.iter().position(|s| s.slides.is_empty()) {
                    let most = (0..c.scenes.len()).max_by_key(|s| c.scenes[*s].slides.len()).unwrap();
                    let slide = c.scenes[most].slides.pop().unwrap();
                    c.scenes[empty].slides.push(slide);
                }
                w.doc = Arc::new(c);
            }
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
        // As the server reads it.
        let read: Course = serde_json::from_str(&serde_json::to_string(&*course).unwrap()).unwrap();
        let sum = Some(digest(&read));
        self.saved = (course, self.saved.1 + 1);
        if let Some(room) = &mut self.room {
            let out = room.was_saved(self.saved.1, at, sum, self.now);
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

/// An edit that would leave a course nobody can save stays with whoever made it.
#[test]
fn a_mistake_keeps_nobody_else_from_saving() {
    let w = World::new(1, 2);
    let start = w.saved.0.clone();
    let name = |c: &Arc<Course>, name: &str| {
        let mut c = (**c).clone();
        c.scenes[0].name = name.into();
        Arc::new(c)
    };
    let title = |c: &Arc<Course>, title: String| {
        let mut v = serde_json::to_value(&**c).unwrap();
        v["metadata"]["title"]["en"] = json!(title);
        Arc::new(serde_json::from_value::<Course>(v).unwrap())
    };
    let at = Position { log: "log".into(), seq: 0 };
    let window = || {
        let mut s = Shared::new(start.clone(), 1);
        s.joined(at.clone(), None, Vec::new(), &start).unwrap();
        s
    };
    let (mut ana, mut bo) = (window(), window());

    // Her window doesn't send it, and what others do goes on around it.
    let wrong = title(&start, "x".repeat(300_000));
    assert!(wrong.check().is_err() && ana.next(&wrong).is_none());
    let (id, patch) = bo.next(&name(&start, "Bo")).unwrap();
    bo.placed(1).unwrap();
    let doc = ana.received(Edited { seq: 1, id, patch }, &wrong).unwrap();
    assert_eq!((doc.scenes[0].name.as_str(), doc.metadata.title.get("en").map(str::len)), ("Bo", Some(300_000)));
    assert!(ana.to_save().unwrap().check().is_ok() && !ana.is_sent(&doc));
    // Put right, it is sent.
    let (id, patch) = ana.next(&title(&doc, "Right".into())).unwrap();
    ana.placed(2).unwrap();
    bo.received(Edited { seq: 2, id, patch }, &name(&start, "Bo")).unwrap();

    // One sent all the same changes nothing, for anyone, now or for a newcomer.
    let patch = scormcraft_edit::Patch::between(&start, &wrong);
    let bad = Edited { seq: 3, id: "bad".into(), patch };
    for s in [&mut ana, &mut bo] {
        let doc = s.to_save().unwrap();
        assert_eq!(s.received(bad.clone(), &doc).unwrap(), doc);
        assert_eq!(s.to_save().unwrap(), doc);
    }
    let since = ana.has().since;
    let mut new = Shared::new(start.clone(), 1);
    assert_eq!(new.joined(Position { log: "log".into(), seq: 3 }, None, since, &start), ana.to_save());
}

/// Whoever saves says which edits are in it. When they aren't, the others find
/// out, and what they did goes on what was saved.
#[test]
fn a_save_that_leaves_out_what_it_says_it_has_loses_nothing() {
    let start = World::new(1, 1).saved.0;
    let named = |n: &str| {
        let mut c = (*start).clone();
        c.scenes[0].slides[0].base.name = n.into();
        Arc::new(c)
    };
    let at = |seq| Position { log: "log".into(), seq };
    let mut ana = Shared::new(start.clone(), 1);
    ana.joined(at(0), None, Vec::new(), &start).unwrap();
    let doc = named("Ana");
    ana.next(&doc).unwrap();
    ana.placed(1).unwrap();
    let before = payload(&ana.has());

    // Bo saves the old course, with a change of his, as if hers were in it.
    let mut old = (*start).clone();
    old.scenes[0].name = "Bo".into();
    let old = Arc::new(old);
    assert!(!ana.saved(2, 1, Some(&digest(&old))));
    assert_eq!(payload(&ana.has()), before);
    // The same for one who hears of it on coming back.
    let news = Saved { revision: 2, at: at(1), digest: Some(digest(&old)) };
    assert_eq!(ana.joined(at(1), Some(news), Vec::new(), &doc), None);
    let doc = ana.moved_on(old, 2, &doc).unwrap();
    assert_eq!((doc.scenes[0].name.as_str(), doc.scenes[0].slides[0].base.name.as_str()), ("Bo", "Ana"));
    assert!(!ana.is_sent(&doc));
}

/// Nor does anyone make it larger than can be saved.
#[test]
fn a_course_doesnt_grow_past_what_can_be_saved() {
    let start = World::new(1, 1).saved.0;
    let block = start.slides().flat_map(|s| s.all_blocks()).find(|b| serde_json::to_value(b).unwrap()["type"] == "text").unwrap().clone();
    let with = |n: usize| {
        let mut c = (*start).clone();
        let mut v = serde_json::to_value(&block).unwrap();
        v["content"] = json!({ "en": format!("<p>{}</p>", "x".repeat(4_900)) });
        let big: scormcraft_core::schema::Block = serde_json::from_value(v).unwrap();
        let slides = c.scenes[0].slides.len();
        for i in 0..n {
            let mut slide = c.scenes[0].slides[i % slides].clone();
            slide.base.id = scormcraft_core::Id::new();
            slide.base.layers.clear();
            slide.base.timeline = Default::default();
            slide.base.triggers.clear();
            slide.base.blocks = (0..40).map(|_| scormcraft_edit::with_fresh_ids(&big)).collect();
            c.scenes[0].slides.push(slide);
        }
        Arc::new(c)
    };
    let (some, more, most) = (with(1), with(80), with(81));
    assert_eq!(fit(&some, &start), Fit::Fits, "{:?}", some.check());
    assert!(serde_json::to_string(&*more).unwrap().len() > MOST_COURSE);
    assert_eq!(fit(&more, &some), Fit::TooLarge);
    assert_eq!(fit(&more, &most), Fit::Fits, "smaller than it was");
    let mut s = Shared::new(some, 1);
    assert!(s.next(&more).is_none());
}
