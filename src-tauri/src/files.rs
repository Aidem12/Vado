//! The files that are copied go to the other computer too, over a connection of their own, so that the mouse never waits
//! behind them. See "Files" in docs/protocol.md.
use crate::network;
use crate::service::{log, Role, Service};
use crate::tls::Link;
use crate::wire::*;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The most that goes by itself: it starts as soon as the cursor goes over, before anybody asks to paste it.
pub const MOST: u64 = 2 << 30;
pub const MANY: usize = 10_000;
const CHUNK: usize = 32 * 1024;
/// How many chunks can be on their way. With more, they would fill the line of the WiFi, where the mouse waits too.
const WINDOW: u64 = 4;
/// What a file counts apart from what it has inside, so that many empty ones wait too.
const EACH: u64 = 256;
const PATIENCE: Duration = Duration::from_secs(30);
/// Something that takes longer than this is told.
const LONG: Duration = Duration::from_millis(1500);
const DAY: u64 = 24 * 60 * 60 * 1000;

struct Entry { path: PathBuf, parts: Vec<String>, folder: bool, size: u64, time: u64 }

/// What was copied, looked at only once.
pub struct Bundle {
    entries: Vec<Entry>,
    pub count: usize,
    pub size: u64,
    /// The same for the same files, while nobody changes them.
    pub mark: [u8; 32],
}

fn since(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

/// Everything inside of what was copied. Links inside of folders are left out: they can go anywhere, even around.
pub fn gather(paths: &[PathBuf]) -> Result<Bundle> {
    let mut bundle = Bundle { entries: vec![], count: 0, size: 0, mark: [0; 32] };
    let mut left: Vec<(PathBuf, Vec<String>)> = vec![];
    for path in paths.iter().rev() {
        let Some(name) = path.file_name() else { return fail("files_unreadable") };
        left.push((path.clone(), vec![name.to_string_lossy().into_owned()]));
    }
    while let Some((path, parts)) = left.pop() {
        let about = if parts.len() == 1 { fs::metadata(&path)? } else { fs::symlink_metadata(&path)? };
        if about.is_dir() {
            let mut inside = fs::read_dir(&path)?.collect::<std::io::Result<Vec<_>>>()?;
            inside.sort_by_key(|one| std::cmp::Reverse(one.file_name()));
            for one in inside {
                let mut parts = parts.clone();
                parts.push(one.file_name().to_string_lossy().into_owned());
                left.push((one.path(), parts));
            }
            bundle.entries.push(Entry { path, parts, folder: true, size: 0, time: 0 });
        } else if about.is_file() {
            bundle.count += 1;
            bundle.size += about.len();
            bundle.entries.push(Entry { path, parts, folder: false, size: about.len(), time: about.modified().map_or(0, since) });
        }
        if bundle.entries.len() > MANY || bundle.size > MOST {
            return fail("files_too_large");
        }
    }
    if bundle.entries.is_empty() {
        return fail("files_unreadable");
    }
    let all: Vec<_> = bundle.entries.iter().map(|one| format!("{:?} {} {}\n", one.path, one.size, one.time)).collect();
    bundle.mark = sha256(&all.iter().map(|one| one.as_bytes()).collect::<Vec<_>>());
    Ok(bundle)
}

/// Counts what goes, the same on both sides: the one that receives says when each chunk has arrived.
#[derive(Default)]
struct Flow { all: u64, said: u64 }

impl Flow {
    fn went(&mut self, link: &mut Link, size: u64, most: u64) -> Result<()> {
        self.all += size;
        while self.all / CHUNK as u64 - self.said > most {
            link.read_exact(&mut [0])?;
            self.said += 1;
        }
        Ok(())
    }
    fn came(&mut self, link: &mut Link, size: u64) -> Result<()> {
        self.all += size;
        let new = self.all / CHUNK as u64 - self.said;
        self.said += new;
        Ok(link.write_all(&vec![1; new as usize])?)
    }
}

pub fn send(link: &mut Link, bundle: &Bundle, step: impl Fn(u64)) -> Result<()> {
    link.patience(PATIENCE)?;
    send_message(link, "files", json!({ "count": bundle.count, "size": bundle.size }))?;
    let answer = read_message(link, &["go", "reject"])?;
    if answer["type"] == "reject" {
        return fail(answer["reason"].as_str().unwrap_or("protocol"));
    }
    let (mut flow, mut done, mut data) = (Flow::default(), 0, vec![0; CHUNK]);
    for one in &bundle.entries {
        send_message(link, if one.folder { "folder" } else { "file" }, json!({ "path": one.parts, "size": one.size, "time": one.time }))?;
        flow.went(link, EACH, WINDOW)?;
        if one.folder {
            continue;
        }
        let (mut file, mut left) = (File::open(&one.path)?, one.size);
        while left > 0 {
            let piece = &mut data[..left.min(CHUNK as u64) as usize];
            file.read_exact(piece)?;            // when it is shorter now, it is not what was copied
            link.write_all(piece)?;
            left -= piece.len() as u64;
            done += piece.len() as u64;
            flow.went(link, piece.len() as u64, WINDOW)?;
            step(done);
        }
    }
    send_message(link, "end", json!({}))?;
    flow.went(link, 0, 0)?;
    read_message(link, &["done"]).map(drop)
}

/// A name of the other system that can be used on this one. None when it wants to go somewhere else.
pub fn safe(name: &str, windows: bool) -> Option<String> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
        return None;
    }
    let mut name = name.to_string();
    if windows {
        name = name.chars().map(|c| if c.is_control() || "<>:\"\\|?*".contains(c) { '_' } else { c }).collect();
        if name.ends_with(['.', ' ']) {
            name.pop();
            name.push('_');
        }
        let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let numbered = |kind: &str| stem.strip_prefix(kind).is_some_and(|rest| rest.chars().count() == 1 && rest.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
        if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT") {
            name.insert(0, '_');
        }
    }
    // Linux counts the bytes, and leaves room for 255.
    let end = name.rfind('.').filter(|&at| at > 0 && name.len() - at <= 20).map_or(String::new(), |at| name.split_off(at));
    while name.len() + end.len() > 240 {
        name.pop();
    }
    Some(name + &end)
}

/// Makes a file that did not exist: two names can be the same one on the other system.
fn fresh(path: &Path) -> std::io::Result<(PathBuf, File)> {
    let (stem, end) = (path.file_stem().unwrap_or_default().to_string_lossy(), path.extension().map_or(String::new(), |end| format!(".{}", end.to_string_lossy())));
    for number in 1..1000 {
        let path = if number == 1 { path.to_path_buf() } else { path.with_file_name(format!("{stem} ({number}){end}")) };
        match File::options().write(true).create_new(true).open(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            result => return result.map(|file| (path, file)),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// How many and how large, or why not.
fn announced(head: &Value) -> Result<(usize, u64)> {
    match (head["count"].as_u64(), head["size"].as_u64()) {
        (Some(count), Some(size)) if count <= MANY as u64 && size <= MOST => Ok((count as usize, size)),
        (Some(_), Some(_)) => fail("files_too_large"),
        _ => fail("protocol"),
    }
}

/// Puts what comes in `folder`, which is new. Returns what was copied, without what is inside of it.
fn receive(link: &mut Link, size: u64, folder: &Path, step: impl Fn(u64)) -> Result<Vec<PathBuf>> {
    link.patience(PATIENCE)?;
    fs::create_dir_all(folder)?;
    send_message(link, "go", json!({}))?;
    let (mut flow, mut done, mut data, mut top, mut all) = (Flow::default(), 0, vec![0; CHUNK], vec![], 0);
    loop {
        let message = read_message(link, &["folder", "file", "end"])?;
        if message["type"] == "end" {
            return Ok(top);
        }
        all += 1;
        let parts: Option<Vec<String>> = message["path"].as_array().and_then(|parts| parts.iter().map(|part| safe(part.as_str()?, cfg!(windows))).collect());
        let (Some(parts), Some(mut left)) = (parts.filter(|parts| (1..=100).contains(&parts.len())), message["size"].as_u64()) else { return fail("protocol") };
        if all > MANY || left > size - done {
            return fail("protocol");
        }
        let mut path = parts.iter().fold(folder.to_path_buf(), |path, part| path.join(part));
        flow.came(link, EACH)?;
        if message["type"] == "folder" {
            fs::create_dir_all(&path)?;
        } else {
            let mut file;
            (path, file) = fresh(&path)?;
            while left > 0 {
                let piece = &mut data[..left.min(CHUNK as u64) as usize];
                link.read_exact(piece)?;
                file.write_all(piece)?;
                left -= piece.len() as u64;
                done += piece.len() as u64;
                flow.came(link, piece.len() as u64)?;
                step(done);
            }
            if let Some(time) = message["time"].as_u64().filter(|&time| time > 0).and_then(|time| UNIX_EPOCH.checked_add(Duration::from_millis(time))) {
                let _ = file.set_modified(time);
            }
        }
        if parts.len() == 1 && !top.contains(&path) {
            top.push(path);
        }
    }
}

/// What the session asks for while the cursor goes from one computer to the other.
pub trait Carrier {
    /// Takes them to the other computer. When that one has to come for them, returns what it has to ask for.
    fn carry(&self, bundle: Bundle) -> Option<u32>;
    /// The other one has files for this one.
    fn fetch(&self, offer: u32);
    /// They cannot go.
    fn refuse(&self, reason: &'static str);
    /// Something else was copied since. `mine` when it was here.
    fn stop(&self, mine: bool);
    /// Whether the last ones never got there.
    fn waits(&self) -> bool;
}

/// Who is told, and how many files and how large they are.
pub type Tell = Box<dyn Fn(&str, usize, u64) + Send + Sync>;

struct Now { id: u32, stage: &'static str, coming: bool, count: usize, size: u64, done: u64, sock: Option<Arc<TcpStream>>, at: Instant, told: bool }

/// The files that are on their way. Only the last ones that were copied matter.
pub struct Moving {
    folder: PathBuf,
    tell: Tell,
    ids: AtomicU32,
    offer: Mutex<Option<(u32, Arc<Bundle>)>>,
    now: Mutex<Option<Now>>,
}

impl Moving {
    pub fn new(folder: PathBuf, tell: Tell) -> Moving {
        let moving = Moving { folder, tell, ids: AtomicU32::new(1), offer: Mutex::default(), now: Mutex::default() };
        moving.tidy(|_, age| age > DAY);
        moving
    }

    /// Takes away what came before: `old` gets how many are newer, and its age.
    fn tidy(&self, old: impl Fn(usize, u64) -> bool) {
        let now = since(SystemTime::now());
        let mut all: Vec<u64> = fs::read_dir(&self.folder).into_iter().flatten().flatten().filter_map(|one| one.file_name().to_str()?.parse().ok()).collect();
        all.sort_by_key(|&time| std::cmp::Reverse(time));
        for (newer, time) in all.into_iter().enumerate() {
            if old(newer, now.saturating_sub(time)) {
                let _ = fs::remove_dir_all(self.folder.join(time.to_string()));
            }
        }
    }

    pub fn state(&self) -> Value {
        let now = self.now.lock().unwrap();
        // What is over is only shown for a while.
        let shown = now.as_ref().filter(|now| now.stage == "moving" || now.at.elapsed() < Duration::from_secs(20));
        shown.map_or(Value::Null, |now| json!({ "stage": now.stage, "coming": now.coming, "count": now.count, "size": now.size, "done": now.done }))
    }

    /// The one that receives is who cuts, so that it knows why.
    fn put(&self, stage: &'static str, coming: bool, count: usize, size: u64, sock: Option<Arc<TcpStream>>) -> u32 {
        let id = self.ids.fetch_add(1, SeqCst);
        let old = self.now.lock().unwrap().replace(Now { id, stage, coming, count, size, done: 0, sock, at: Instant::now(), told: false });
        if let Some(Now { sock: Some(sock), coming: was, .. }) = old {
            if coming || was {
                crate::system::cut(&sock);
            }
        }
        id
    }

    /// Err when others came after these.
    fn change(&self, id: u32, work: impl FnOnce(&mut Now)) -> Result<()> {
        match self.now.lock().unwrap().as_mut().filter(|now| now.id == id && now.stage == "moving") {
            Some(now) => Ok(work(now)),
            None => fail("files_stopped"),
        }
    }

    fn step(&self, id: u32, done: u64) {
        let mut tell = None;
        let _ = self.change(id, |now| {
            now.done = done;
            if now.coming && !now.told && now.at.elapsed() > LONG {
                now.told = true;
                tell = Some((now.count, now.size));
            }
        });
        if let Some((count, size)) = tell {
            (self.tell)("coming", count, size);
        }
    }

    /// Returns whether they were still the last ones.
    fn end(&self, id: u32, result: &Result<()>) -> bool {
        let mut about = (false, false, 0, 0);
        let last = self.change(id, |now| {
            now.stage = match result { Ok(()) if now.coming => "ready", Ok(()) => "sent", Err(_) => "failed" };
            log(match result {
                Ok(()) => format!("files: {} {}, {} KB in {:.1} s", now.count, if now.coming { "came" } else { "went" }, now.size / 1024, now.at.elapsed().as_secs_f64()),
                Err(error) => format!("files: {error}, after {} of {} KB", now.done / 1024, now.size / 1024),
            });
            now.sock = None;
            now.at = Instant::now();
            about = (now.coming, now.told, now.count, now.size);
        }).is_ok();
        let (coming, told, count, size) = about;
        if coming && (told || result.is_err()) {
            (self.tell)(if result.is_ok() { "ready" } else { "failed" }, count, size);
        }
        last
    }

    pub fn stop(&self, mine: bool) {
        *self.offer.lock().unwrap() = None;
        let old = self.now.lock().unwrap().take();
        if let Some(Now { sock: Some(sock), coming, .. }) = old {
            if coming || !mine {
                crate::system::cut(&sock);
            }
        }
    }
}

/// Takes the files of a session.
pub struct Porter { pub service: Arc<Service>, pub peer: String }

impl Carrier for Porter {
    fn carry(&self, bundle: Bundle) -> Option<u32> {
        let moving = &self.service.moving;
        if self.service.role == Role::Drives {
            let (service, peer) = (self.service.clone(), self.peer.clone());
            let id = moving.put("moving", false, bundle.count, bundle.size, None);
            thread::spawn(move || service.give(id, &bundle, || service.call(id, &peer)));
            return None;
        }
        // Only the one that drives can start a connection.
        let id = moving.ids.fetch_add(1, SeqCst);
        *moving.offer.lock().unwrap() = Some((id, Arc::new(bundle)));
        Some(id)
    }

    fn fetch(&self, offer: u32) {
        let (service, peer) = (self.service.clone(), self.peer.clone());
        let id = service.moving.put("moving", true, 0, 0, None);
        thread::spawn(move || service.get(id, || {
            let mut link = service.call(id, &peer)?;
            send_message(&mut link, "want", json!({ "offer": offer }))?;
            let head = read_message(&mut link, &["files", "reject"])?;
            if head["type"] == "reject" { fail("files_stopped") } else { Ok((link, head)) }
        }));
    }

    fn refuse(&self, reason: &'static str) {
        log(format_args!("files: {reason}"));
        self.service.moving.put(reason, false, 0, 0, None);
        (self.service.moving.tell)(reason, 0, 0);
    }

    fn stop(&self, mine: bool) {
        self.service.moving.stop(mine);
    }

    fn waits(&self) -> bool {
        self.service.moving.offer.lock().unwrap().is_some() && !self.service.moving.now.lock().unwrap().as_ref().is_some_and(|now| now.stage == "moving")
    }
}

impl Service {
    fn call(&self, id: u32, peer: &str) -> Result<Link> {
        let link = network::connect(&self.me, &self.peers, peer, self.port, self.everybody)?;
        self.moving.change(id, |now| now.sock = Some(link.socket()))?;
        Ok(link)
    }

    fn give(&self, id: u32, bundle: &Bundle, link: impl FnOnce() -> Result<Link>) -> bool {
        let result = link().and_then(|mut link| send(&mut link, bundle, |done| self.moving.step(id, done)));
        if self.moving.end(id, &result) && result.is_err() {
            self.board.lost();
        }
        result.is_ok()
    }

    fn get(&self, id: u32, link: impl FnOnce() -> Result<(Link, Value)>) {
        let folder = self.moving.folder.join(since(SystemTime::now()).to_string());
        let result = link().and_then(|(mut link, head)| {
            let (count, size) = match announced(&head) {
                Ok(about) => about,
                Err(error) => {
                    send_message(&mut link, "reject", json!({ "reason": error.code() }))?;
                    link.finish();
                    return Err(error);
                }
            };
            self.moving.change(id, |now| (now.count, now.size) = (count, size))?;
            // The ones before stay: somebody can still be pasting them.
            self.moving.tidy(|newer, _| newer > 0);
            let top = receive(&mut link, size, &folder, |done| self.moving.step(id, done))?;
            self.moving.change(id, |_| ())?;
            self.board.put_files(top)?;
            send_message(&mut link, "done", json!({}))
        });
        self.moving.end(id, &result);
        if result.is_err() {
            let _ = fs::remove_dir_all(folder);
        }
    }

    /// A connection of the one that drives that is only for files.
    pub(crate) fn answer_files(&self, mut link: Link, request: Value) -> Result<()> {
        if request["type"] == "files" {
            let id = self.moving.put("moving", true, 0, 0, Some(link.socket()));
            self.get(id, || Ok((link, request)));
            return Ok(());
        }
        let offer = self.moving.offer.lock().unwrap().clone().filter(|(id, _)| request["offer"] == json!(id));
        let Some((asked, bundle)) = offer else {
            send_message(&mut link, "reject", json!({ "reason": "files_stopped" }))?;
            link.finish();
            return Ok(());
        };
        let id = self.moving.put("moving", false, bundle.count, bundle.size, Some(link.socket()));
        if self.give(id, &bundle, || Ok(link)) {
            self.moving.offer.lock().unwrap().take_if(|(id, _)| *id == asked);
        }
        Ok(())
    }
}
