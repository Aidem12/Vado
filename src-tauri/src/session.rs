//! One computer drives another one, over a connection that stays open. See "Driving" in docs/protocol.md.
use crate::border::{Desk, Item};
use crate::clipboard::{Clipboard, Exchange};
use crate::files::Carrier;
use crate::input::{take, Event, CLIP_MAX};
use crate::service::log;
use crate::system::readable;
use crate::tls::Link;
use crate::wire::*;
use serde_json::json;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::time::{Duration, Instant};

/// How the clipboard travels. The first way, which nobody uses any more, did not wait for the network.
pub const CLIPBOARD: u64 = 2;
const PING: Duration = Duration::from_millis(500);
const STEP: Duration = Duration::from_millis(100);
const ANSWER: Duration = Duration::from_secs(5);

/// How each way is used.
#[derive(Clone, Copy)]
pub struct Pace {
    /// The least time between two movements: more would only wait in line.
    pub moves: Duration,
    /// Without a word for this long, the other computer is gone, while the cursor is on it.
    pub silence: Duration,
    /// And while it is not, when nobody is waiting: a network that stops for a moment is not a reason to begin again.
    pub calm: Duration,
    /// The most that a clipboard can be, and how much of it can be on its way.
    pub clip: usize,
    pub window: usize,
}
pub const WIFI: Pace = Pace { moves: Duration::from_millis(3), silence: Duration::from_millis(2500), calm: Duration::from_millis(8000), clip: CLIP_MAX, window: 64 * 1024 };
pub const BLUETOOTH: Pace = Pace { moves: Duration::from_millis(10), silence: Duration::from_millis(4000), calm: Duration::from_millis(10000), clip: 512 * 1024, window: 4 * 1024 };

/// What does on this computer what the other one says.
pub trait Hands: Send {
    fn does(&mut self, event: Event) -> io::Result<()>;
}

#[derive(Default)]
struct Inbox(Vec<u8>);

impl Inbox {
    /// What arrived, or nothing when it was silent for as long as the link's patience.
    fn read(&mut self, link: &mut Link) -> Result<Vec<Event>> {
        let mut data = [0; 4096];
        match link.read(&mut data) {
            Ok(0) => Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(count) => {
                self.0.extend_from_slice(&data[..count]);
                take(&mut self.0)
            }
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => Ok(vec![]),
            Err(error) => Err(error.into()),
        }
    }
}

fn silent(heard: Instant, clips: &Option<Exchange>) -> Error {
    let about = clips.as_ref().map(Exchange::about).unwrap_or_default();
    io::Error::new(io::ErrorKind::TimedOut, format!("it no longer answers, for {:.1} s{about}", heard.elapsed().as_secs_f64())).into()
}

/// Says in the log when this computer was the one that stopped.
fn stalled(last: &mut Instant, most: Duration) {
    if last.elapsed() > most {
        log(format_args!("this computer stopped for {:.1} s", last.elapsed().as_secs_f64()));
    }
    *last = Instant::now();
}

/// The desk is connected only while this exists.
struct Connected<'a>(&'a Desk);
impl Drop for Connected<'_> {
    fn drop(&mut self) {
        self.0.connect(false);
    }
}

/// Joins the movements that are together: only the last place matters.
fn add(all: &mut Vec<Event>, event: Event) {
    if let (Some(last @ Event::Move { .. }), Event::Move { .. }) = (all.last_mut(), event) {
        *last = event;
    } else {
        all.push(event);
    }
}

/// Asks to drive the other computer, which says how big its desktop is. `files` is whether they can go
/// this way. Returns whether it knows about clipboards, and whether files can go.
pub fn begin(link: &mut Link, desk: &Desk, files: bool) -> Result<(bool, bool)> {
    link.patience(ANSWER)?;
    send_message(link, "drive", json!({ "protocol": PROTOCOL, "clipboard": CLIPBOARD, "files": files }))?;
    let answer = read_message(link, &["ready", "reject"])?;
    if answer["type"] == "reject" {
        return fail(answer["reason"].as_str().unwrap_or("protocol"));
    }
    let size = |key: &str| answer[key].as_u64().and_then(|value| u16::try_from(value).ok()).unwrap_or(0);
    desk.set_size(size("width"), size("height"));
    Ok((answer["clipboard"] == json!(CLIPBOARD), files && answer["files"] == json!(true)))
}

/// Sends what the desk says, until `over` or an error. `over` is asked with each ping; `took` gets how long an answer takes.
/// `board` is None when the other computer does not know about clipboards, and `carrier` when files cannot go.
pub fn drive(link: &mut Link, desk: &Desk, pace: Pace, board: Option<&Clipboard>, carrier: Option<&dyn Carrier>, over: impl Fn() -> bool, took: impl Fn(Duration)) -> Result<()> {
    link.patience(pace.silence)?;
    let items = desk.items.lock().unwrap();
    while items.try_recv().is_ok() {}
    desk.connect(true);
    let _connected = Connected(desk);
    let (sock, done, told) = (link.socket(), AtomicBool::new(false), AtomicBool::new(false));
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, SeqCst);
        }
    }
    thread::scope(|scope| {
        let _done = Done(&done);
        // Wakes this one when something arrives, so that it can wait for both things at once.
        scope.spawn(|| while !done.load(SeqCst) {
            if told.load(SeqCst) {
                thread::sleep(Duration::from_millis(1));
            } else if readable(&sock, STEP) {
                told.store(true, SeqCst);
                let _ = desk.says.send(Item::Wake);
            }
        });
        let began = Instant::now();
        let (mut inbox, mut heard, mut asked, mut moved) = (Inbox::default(), began, None::<Instant>, began);
        let mut clips = board.map(|board| Exchange::new(board, carrier, pace.clip, pace.window));
        let mut turn = began;
        loop {
            stalled(&mut turn, Duration::from_secs(1));
            let mut batch: Vec<Event> = vec![];
            let mut woke = false;
            let mut put = |item, batch: &mut Vec<Event>| match item { Item::Event(event) => add(batch, event), Item::Wake => woke = true };
            // While the clipboard could have something, it does not sleep for long.
            let wait = match &clips { Some(clips) if clips.busy() => Duration::ZERO, Some(_) if desk.away() => PING / 10, _ => PING / 2 };
            match items.recv_timeout(wait) {
                Ok(item) => put(item, &mut batch),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            items.try_iter().for_each(|item| put(item, &mut batch));
            if matches!(batch[..], [Event::Move { .. }]) {
                if let Some(rest) = pace.moves.checked_sub(moved.elapsed()) {
                    thread::sleep(rest);
                    items.try_iter().for_each(|item| put(item, &mut batch));
                }
                moved = Instant::now();
            }
            if let Some(clips) = clips.as_ref().filter(|_| desk.sharing()) {
                if batch.contains(&Event::Enter) {
                    clips.look();
                }
                if batch.contains(&Event::Leave) {
                    batch.push(Event::Fetch);
                }
            }
            if woke {
                while link.waiting() {
                    for event in inbox.read(link)? {
                        match event {
                            Event::Pong(time) => took(began.elapsed().saturating_sub(Duration::from_millis(time as u64))),
                            Event::Size { width, height } => desk.set_size(width, height),
                            Event::Clip { .. } | Event::Piece(_) | Event::Got(_) | Event::Files(_) => match &mut clips {
                                Some(clips) => clips.take(event, desk.sharing())?,
                                None => return fail("protocol"),
                            },
                            _ => return fail("protocol"),
                        }
                    }
                    heard = Instant::now();
                }
                told.store(false, SeqCst);
            }
            if asked.is_none_or(|when| when.elapsed() >= PING) {
                if heard.elapsed() > if desk.away() { pace.silence } else { pace.calm } {
                    return Err(silent(heard, &clips));
                }
                if over() {
                    return Ok(());
                }
                asked = Some(Instant::now());
                batch.push(Event::Ping(began.elapsed().as_millis() as u32));
            }
            let mut data = vec![];
            batch.iter().for_each(|event| event.write(&mut data));
            if let Some(clips) = &mut clips {
                clips.send(&mut data);
            }
            if !data.is_empty() {
                link.write_all(&data)?;
            }
        }
    })
}

/// Does what the other computer says, until the connection ends. `size` is the one of the desktop, and `here` gets whether
/// the cursor of the other one is on this computer.
/// `board` is None when the other one does not know about clipboards, and `carrier` when files cannot go.
pub fn obey(link: &mut Link, hands: &mut dyn Hands, pace: Pace, board: Option<&Clipboard>, carrier: Option<&dyn Carrier>, size: impl Fn() -> (u16, u16), here: impl Fn(bool)) -> Result<()> {
    let mut last = size();
    send_message(link, "ready", json!({ "width": last.0, "height": last.1, "clipboard": if board.is_some() { CLIPBOARD } else { 0 }, "files": carrier.is_some() }))?;
    link.patience(STEP)?;
    let mut work = || -> Result<()> {
        let (mut inbox, mut heard, mut looked) = (Inbox::default(), Instant::now(), Instant::now());
        let mut clips = board.map(|board| Exchange::new(board, carrier, pace.clip, pace.window));
        let (mut turn, mut patience, mut used) = (Instant::now(), STEP, false);
        loop {
            stalled(&mut turn, Duration::from_secs(1));
            let mut answer = vec![];
            let now = if clips.as_ref().is_some_and(Exchange::busy) { Duration::from_millis(1) } else { STEP };
            if now != patience {
                link.patience(now)?;
                patience = now;
            }
            for event in inbox.read(link)? {
                heard = Instant::now();
                match event {
                    Event::Ping(time) => Event::Pong(time).write(&mut answer),
                    Event::Pong(_) | Event::Size { .. } | Event::Files(_) => return fail("protocol"),
                    Event::Enter => {
                        used = true;
                        here(true);
                    }
                    Event::Fetch | Event::Clip { .. } | Event::Piece(_) | Event::Got(_) => match &mut clips {
                        Some(clips) if event == Event::Fetch => clips.look(),
                        Some(clips) => clips.take(event, true)?,
                        None => return fail("protocol"),
                    },
                    event => {
                        if event == Event::Leave {
                            used = false;
                            here(false);
                        }
                        hands.does(event)?;
                    }
                }
            }
            // What is held has to be let go soon; otherwise the one that drives is who decides.
            if heard.elapsed() > if used { pace.silence } else { pace.calm * 2 } {
                return Err(silent(heard, &clips));
            }
            if looked.elapsed() > Duration::from_secs(2) {
                looked = Instant::now();
                let now = size();
                if now != last {
                    last = now;
                    Event::Size { width: now.0, height: now.1 }.write(&mut answer);
                }
            }
            if let Some(clips) = &mut clips {
                clips.send(&mut answer);
            }
            if !answer.is_empty() {
                link.patience(pace.silence)?;
                link.write_all(&answer)?;
                link.patience(patience)?;
            }
        }
    };
    let result = work();
    // Nothing stays held when the connection is cut.
    let _ = hands.does(Event::Leave);
    here(false);
    result
}
