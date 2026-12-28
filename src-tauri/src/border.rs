//! Which computer the cursor is on, and what happens with each thing that the mouse and the keyboard do. Nothing here
//! belongs to a system: src/capture.rs brings what Windows says and does what this answers.
use crate::input::Event;
use crate::keys;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

/// Where the other computer is, seen from this one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side { Left, Right, Top, Bottom }

impl Side {
    pub const ALL: [(&'static str, Side); 4] = [("left", Side::Left), ("right", Side::Right), ("top", Side::Top), ("bottom", Side::Bottom)];
    pub fn from(name: &str) -> Option<Side> {
        Self::ALL.iter().find(|one| one.0 == name).map(|one| one.1)
    }
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|one| one.1 == self).unwrap().0
    }
}

/// How the edge lets the cursor through, both ways. At the edge there are things to use too, like a taskbar that hides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge { Touch, Push, Firm }

impl Edge {
    pub const ALL: [(&'static str, Edge); 3] = [("touch", Edge::Touch), ("push", Edge::Push), ("firm", Edge::Firm)];
    pub fn from(name: &str) -> Option<Edge> {
        Self::ALL.iter().find(|one| one.0 == name).map(|one| one.1)
    }
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|one| one.1 == self).unwrap().0
    }
    /// For how many milliseconds and pixels the mouse has to push against it. A quick move that ends there does not last
    /// that long, however far it goes.
    fn asks(self) -> (u32, f64) {
        match self { Edge::Touch => (0, 0.0), Edge::Push => (250, 150.0), Edge::Firm => (500, 300.0) }
    }
}

/// The mouse pushing against the edge.
#[derive(Default)]
struct Push { last: Option<u32>, time: u32, far: f64 }

const STEP: u32 = 40;               // a movement that comes later than this is not part of the same push
const REST: u32 = 700;              // without pushing for this long, it starts again

impl Push {
    /// The mouse went `far` past the edge, at `now` in milliseconds. Whether that is enough.
    fn more(&mut self, far: f64, now: u32, edge: Edge) -> bool {
        let past = self.last.map_or(0, |last| now.wrapping_sub(last));
        if past > REST {
            *self = Push::default();
        } else if past <= STEP {
            self.time += past;
            self.far += far.min(past as f64);       // or else a very fast one would already be far enough
        }
        self.last = Some(now);
        let (time, enough) = edge.asks();
        let done = self.time >= time && self.far >= enough;
        if done {
            *self = Push::default();
        }
        done
    }
}

pub enum Item {
    Event(Event),
    /// The other computer said something.
    Wake,
}

/// What the capture and the connection share.
pub struct Desk {
    connected: AtomicBool,
    paused: AtomicBool,
    sharing: AtomicBool,
    away: AtomicBool,
    side: AtomicU8,
    edge: AtomicU8,
    speed: AtomicU32,
    size: AtomicU32,
    pub says: Sender<Item>,
    pub items: Mutex<Receiver<Item>>,
}

impl Default for Desk {
    fn default() -> Self {
        let (says, items) = channel();
        Desk { connected: false.into(), paused: false.into(), sharing: true.into(), away: false.into(), side: (Side::Right as u8).into(), edge: (Edge::Push as u8).into(), speed: 100.into(), size: 0.into(), says, items: Mutex::new(items) }
    }
}

impl Desk {
    pub fn side(&self) -> Side {
        Side::ALL[self.side.load(SeqCst) as usize].1
    }
    pub fn set_side(&self, side: Side) {
        self.side.store(side as u8, SeqCst);
    }
    pub fn edge(&self) -> Edge {
        Edge::ALL[self.edge.load(SeqCst) as usize].1
    }
    pub fn set_edge(&self, edge: Edge) {
        self.edge.store(edge as u8, SeqCst);
    }
    /// How fast the cursor goes on the other computer, in percent.
    pub fn speed(&self) -> u32 {
        self.speed.load(SeqCst)
    }
    pub fn set_speed(&self, speed: u32) {
        self.speed.store(speed.clamp(25, 400), SeqCst);
    }
    pub fn size(&self) -> (u16, u16) {
        let size = self.size.load(SeqCst);
        ((size >> 16) as u16, size as u16)
    }
    pub fn set_size(&self, width: u16, height: u16) {
        self.size.store((width as u32) << 16 | height as u32, SeqCst);
    }
    pub fn paused(&self) -> bool {
        self.paused.load(SeqCst)
    }
    pub fn pause(&self, on: bool) {
        self.paused.store(on, SeqCst);
    }
    /// Whether what is copied goes to the other computer too.
    pub fn sharing(&self) -> bool {
        self.sharing.load(SeqCst)
    }
    pub fn share(&self, on: bool) {
        self.sharing.store(on, SeqCst);
    }
    pub fn connect(&self, on: bool) {
        self.connected.store(on, SeqCst);
    }
    /// Whether the cursor can be on the other computer.
    pub fn ready(&self) -> bool {
        let (width, height) = self.size();
        self.connected.load(SeqCst) && !self.paused() && width > 1 && height > 1
    }
    /// Whether it is there now.
    pub fn away(&self) -> bool {
        self.away.load(SeqCst)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }

impl Rect {
    fn has(&self, (x, y): (i32, i32)) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
}

/// What to do with what the mouse or the keyboard did.
#[derive(Debug, PartialEq)]
pub enum Act {
    /// It is for this computer.
    Pass,
    Swallow,
    /// The cursor comes back, to this point.
    Back((i32, i32)),
}

pub struct Border<'a> {
    desk: &'a Desk,
    /// Where the cursor is on the other computer, in its pixels.
    at: (f64, f64),
    /// The monitor that it left.
    door: Rect,
    push: Push,
    /// Held since before leaving: this computer has to know when they are let go.
    here: HashSet<u16>,
    /// Held on the other computer.
    there: HashSet<u16>,
    /// Pressed there and still held after coming back: this computer never knew.
    after: HashSet<u16>,
}

const INSIDE: f64 = 2.0;            // so that the first movement does not bring it back
const LANDING: i32 = 4;
const NEAR: i32 = 3;                // still pushing, although the hand trembles
/// The middle of the right side: an arrow there is all outside, except for its tip, and panels are not there.
const ASIDE: Event = Event::Move { x: 65535, y: 32768 };

impl<'a> Border<'a> {
    pub fn new(desk: &'a Desk) -> Self {
        Border { desk, at: (0.0, 0.0), door: Rect { left: 0, top: 0, right: 1, bottom: 1 }, push: Push::default(), here: HashSet::new(), there: HashSet::new(), after: HashSet::new() }
    }

    fn say(&self, event: Event) {
        let _ = self.desk.says.send(Item::Event(event));
    }

    fn say_place(&self) {
        let (width, height) = self.desk.size();
        let part = |at: f64, size: u16| (at / (size.max(2) - 1) as f64 * 65535.0).round().clamp(0.0, 65535.0) as u16;
        self.say(Event::Move { x: part(self.at.0, width), y: part(self.at.1, height) });
    }

    /// The outermost monitor of that side, where the cursor is or else any of them.
    fn door_from(side: Side, from: (i32, i32), monitors: &[Rect]) -> Option<Rect> {
        let edge = |one: &Rect| match side { Side::Left => -one.left, Side::Right => one.right, Side::Top => -one.top, Side::Bottom => one.bottom };
        let last = monitors.iter().map(edge).max()?;
        let outer: Vec<_> = monitors.iter().filter(|one| edge(one) == last).collect();
        outer.iter().find(|one| one.has(from)).or(outer.first()).map(|one| **one)
    }

    fn enter(&mut self, door: Rect, at: (f64, f64)) {
        self.desk.away.store(true, SeqCst);
        (self.door, self.at, self.push) = (door, at, Push::default());
        self.say(Event::Enter);
        self.say_place();
    }

    fn leave(&mut self) {
        self.desk.away.store(false, SeqCst);
        self.after.extend(self.there.drain());
        self.push = Push::default();
        self.say(Event::Leave);
        self.say(ASIDE);            // after letting go of everything, or it would drag something there
    }

    /// Where the cursor of this computer waits, unseen, while it is away: not at the edge, where it would keep a hidden
    /// taskbar open.
    pub fn parking(&self) -> (i32, i32) {
        let Rect { left, top, right, bottom } = self.door;
        let (x, y) = ((left + right) / 2, (top + bottom) / 2);
        match self.desk.side() { Side::Left => (left + (right - left) / 4, y), Side::Right => (right - (right - left) / 4, y), Side::Top => (x, top + (bottom - top) / 4), Side::Bottom => (x, bottom - (bottom - top) / 4) }
    }

    /// Lets go of everything when the connection is lost or the person pauses it. Returns whether the cursor was away.
    pub fn check(&mut self) -> bool {
        let lost = self.desk.away() && !self.desk.ready();
        if lost {
            self.leave();
        }
        lost
    }

    /// Windows showed something that does not let anybody look at the keyboard, so nobody knows what was let go there.
    pub fn forget(&mut self) {
        if self.desk.away() {
            self.leave();
        }
        self.here.clear();
        self.after.clear();
    }

    pub fn idle(&self) -> bool {
        !self.desk.away() && self.here.is_empty() && self.after.is_empty()
    }

    /// The cursor was at `from` and wants to be at `to`, at `now` in milliseconds. `free` is false when a game has it.
    pub fn motion(&mut self, from: (i32, i32), to: (i32, i32), now: u32, monitors: &[Rect], free: bool) -> Act {
        self.check();
        let side = self.desk.side();
        let (width, height) = self.desk.size();
        let (width, height) = (width as f64, height as f64);
        if !self.desk.away() {
            if !free || !self.desk.ready() || self.here.iter().any(|&code| keys::is_button(code)) {
                return Act::Pass;
            }
            let Some(door) = Self::door_from(side, from, monitors).filter(|door| door.has(from)) else { return Act::Pass };
            // How far past the edge; negative inside.
            let out = match side { Side::Left => door.left - to.0, Side::Right => to.0 - door.right + 1, Side::Top => door.top - to.1, Side::Bottom => to.1 - door.bottom + 1 };
            if out <= 0 {
                if out < -NEAR {
                    self.push = Push::default();
                }
                return Act::Pass;
            }
            if !self.push.more(out as f64, now, self.desk.edge()) {
                return Act::Pass;
            }
            let part = |at: i32, first: i32, last: i32, size: f64| ((at - first) as f64 / (last - first - 1).max(1) as f64).clamp(0.0, 1.0) * (size - 1.0);
            let (x, y) = (part(to.0, door.left, door.right, width), part(to.1, door.top, door.bottom, height));
            self.enter(door, match side { Side::Left => (width - 1.0 - INSIDE, y), Side::Right => (INSIDE, y), Side::Top => (x, height - 1.0 - INSIDE), Side::Bottom => (x, INSIDE) });
            return Act::Swallow;
        }
        let speed = self.desk.speed() as f64 / 100.0;
        self.at.0 += (to.0 - from.0) as f64 * speed;
        self.at.1 += (to.1 - from.1) as f64 * speed;
        let out = match side { Side::Left => self.at.0 - width + 1.0, Side::Right => -self.at.0, Side::Top => self.at.1 - height + 1.0, Side::Bottom => -self.at.1 };
        // While dragging it stays there.
        let back = out > 0.0 && !self.there.iter().any(|&code| keys::is_button(code)) && self.push.more(out, now, self.desk.edge());
        if out < -NEAR as f64 {
            self.push = Push::default();
        }
        self.at = (self.at.0.clamp(0.0, width - 1.0), self.at.1.clamp(0.0, height - 1.0));
        if back {
            self.leave();
            let door = self.door;
            let part = |at: f64, size: f64, first: i32, last: i32| first + (at / (size - 1.0) * (last - first - 1) as f64).round() as i32;
            let (x, y) = (part(self.at.0, width, door.left, door.right), part(self.at.1, height, door.top, door.bottom));
            return Act::Back(match side { Side::Left => (door.left + LANDING, y), Side::Right => (door.right - 1 - LANDING, y), Side::Top => (x, door.top + LANDING), Side::Bottom => (x, door.bottom - 1 - LANDING) });
        }
        self.say_place();
        Act::Swallow
    }

    pub fn wheel(&mut self, x: i16, y: i16) -> Act {
        self.check();
        if !self.desk.away() {
            return Act::Pass;
        }
        self.say(Event::Wheel { x, y });
        Act::Swallow
    }

    /// A key or a button. None is one that Linux does not have.
    pub fn key(&mut self, code: Option<u16>, down: bool, from: (i32, i32), monitors: &[Rect]) -> Act {
        self.check();
        let away = self.desk.away();
        let Some(code) = code else { return if away { Act::Swallow } else { Act::Pass } };
        if down {
            let held = |code: &u16| self.here.contains(code) || self.there.contains(code);
            if code == keys::J && held(&keys::ALT) && keys::CTRL.iter().any(held) && (away || self.desk.ready()) {
                if !self.after.insert(code) {
                    return Act::Swallow;            // still held
                }
                if away {
                    self.leave();
                } else if let Some(door) = Self::door_from(self.desk.side(), from, monitors) {
                    let (width, height) = self.desk.size();
                    self.enter(door, (width as f64 / 2.0, height as f64 / 2.0));
                }
                return Act::Swallow;
            }
            if self.after.contains(&code) {
                return Act::Swallow;
            }
            if !away {
                self.here.insert(code);
                return Act::Pass;
            }
            // Linux repeats a held key by itself.
            if !self.here.contains(&code) && self.there.insert(code) {
                self.say(Event::Key { code, down });
            }
            return Act::Swallow;
        }
        if self.here.remove(&code) {
            return Act::Pass;
        }
        if self.there.remove(&code) {
            self.say(Event::Key { code, down });
            return Act::Swallow;
        }
        if self.after.remove(&code) || away { Act::Swallow } else { Act::Pass }
    }
}
