//! Two computers on this one: one drives and the other one obeys, on 127.0.0.x.
use serde_json::{json, Value};
use std::io;
use std::fs;
use std::path::{Path, PathBuf};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU16, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use vado::border::{Border, Item, Rect};
use vado::clipboard::{from_png, to_png, Board, Clip};
use vado::input::Event;
use vado::keys;
use vado::service::{Role, Service, Settings};
use vado::session::Hands;

static PORT: AtomicU16 = AtomicU16::new(48800);
type Middle = Arc<Mutex<Vec<(TcpStream, TcpStream, Arc<Mutex<()>>)>>>;
type Done = Arc<Mutex<Vec<(Instant, Event)>>>;

struct Pretend(Done);
impl Hands for Pretend {
    fn does(&mut self, event: Event) -> io::Result<()> {
        self.0.lock().unwrap().push((Instant::now(), event));
        Ok(())
    }
}

/// What is on a clipboard, and how many times it was put there from the other computer.
type Paper = Arc<Mutex<(Option<Clip>, u32)>>;
/// The files that are on it, which are asked first.
type Files = Arc<Mutex<Option<Vec<PathBuf>>>>;
struct Pretended(Paper, Files);
impl Board for Pretended {
    fn get(&mut self) -> Option<Clip> {
        self.0.lock().unwrap().0.clone()
    }
    fn set(&mut self, clip: &Clip) -> Result<(), String> {
        let mut paper = self.0.lock().unwrap();
        *paper = (Some(clip.clone()), paper.1 + 1);
        *self.1.lock().unwrap() = None;
        Ok(())
    }
    fn files(&mut self) -> Option<Vec<PathBuf>> {
        self.1.lock().unwrap().clone()
    }
    fn set_files(&mut self, paths: &[PathBuf]) -> Result<(), String> {
        *self.1.lock().unwrap() = Some(paths.to_vec());
        Ok(())
    }
}

struct Two { papers: [Paper; 2], files: [Files; 2], told: Arc<Mutex<Vec<String>>>, pc: Arc<Service>, deck: Arc<Service>, done: Done, size: Arc<Mutex<(u16, u16)>>, able: Arc<Mutex<bool>>, port: u16 }

fn settings(name: &str, role: Role, host: &'static str, port: u16) -> Settings {
    let folder = std::env::temp_dir().join(format!("vado-test-{port}-{name}"));
    let _ = std::fs::remove_dir_all(&folder);
    Settings { name: name.into(), kind: if role == Role::Drives { "windows" } else { "deck" }, role, folder, port, host: Some(host), bluetooth: false, hands: Box::new(|| Err(io::ErrorKind::Unsupported.into())), size: Box::new(|| (1280, 800)), board: Box::new(|| Err("none".into())), tell: Box::new(|_, _, _| ()) }
}

fn two() -> Two {
    let port = PORT.fetch_add(4, SeqCst);
    let (done, size, able) = (Done::default(), Arc::new(Mutex::new((1280, 800))), Arc::new(Mutex::new(true)));
    let mut there = settings("deck", Role::Obeys, "127.0.0.2", port);
    let (hands, now, can) = (done.clone(), size.clone(), able.clone());
    there.hands = Box::new(move || if *can.lock().unwrap() { Ok(Box::new(Pretend(hands.clone()))) } else { Err(io::ErrorKind::PermissionDenied.into()) });
    there.size = Box::new(move || *now.lock().unwrap());
    let papers: [Paper; 2] = Default::default();
    let mut here = settings("pc", Role::Drives, "127.0.0.1", port);
    let files: [Files; 2] = Default::default();
    let told = Arc::new(Mutex::new(vec![]));
    for ((one, paper), files) in [&mut here, &mut there].into_iter().zip(&papers).zip(&files) {
        let (paper, files, told, name) = (paper.clone(), files.clone(), told.clone(), one.name.clone());
        one.board = Box::new(move || Ok(Box::new(Pretended(paper, files))));
        one.tell = Box::new(move |what, _, _| told.lock().unwrap().push(format!("{name} {what}")));
    }
    let (pc, deck) = (Service::new(here).unwrap(), Service::new(there).unwrap());
    pc.start();
    deck.start();
    Two { papers, files, told, pc, deck, done, size, able, port }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(12);
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn stage(one: &Service) -> Value {
    one.state()["linking"]["stage"].clone()
}

impl Two {
    fn link(&self, answers: (bool, bool)) {
        self.deck.start_linking();
        self.pc.start_linking();
        assert_eq!(stage(&self.deck), "show");
        until("searching", || self.pc.state()["linking"]["looking"] == json!(false));
        self.pc.pair_with("127.0.0.2".into(), self.port).unwrap();
        until("the codes", || stage(&self.pc) == "code" && stage(&self.deck) == "code");
        assert_eq!(self.pc.state()["linking"]["code"], self.deck.state()["linking"]["code"]);
        self.pc.answer_linking(answers.0);
        self.deck.answer_linking(answers.1);
        let over = |one: &Service| stage(one) == "done" || stage(one) == "failed";
        until("the end of the linking", || over(&self.pc) && over(&self.deck));
    }
    fn close(&self) {
        self.pc.stop_linking();
        self.deck.stop_linking();
    }
    fn connected(&self) {
        until("the connection", || self.pc.desk.ready() && !self.deck.state()["session"].is_null());
    }
    /// From now on it goes through the middle.
    fn through(&self, rate: u32) -> Middle {
        let links = middle("127.0.0.3", self.port, "127.0.0.2", rate);
        let id = self.deck.me.id.clone();
        let mut peer = self.pc.peers.get(&id).unwrap();
        peer.addresses = vec!["127.0.0.3".into()];
        self.pc.forget(&id);
        until("disconnecting", || !self.pc.desk.ready() && self.deck.state()["session"].is_null());
        self.pc.peers.add(peer);
        self.connected();
        links
    }
    fn say(&self, event: Event) {
        self.pc.desk.says.send(Item::Event(event)).unwrap();
    }
    fn did(&self) -> Vec<Event> {
        self.done.lock().unwrap().iter().map(|one| one.1).collect()
    }
}

#[test]
fn links_connects_and_drives() {
    let two = two();
    two.link((true, true));
    assert_eq!((stage(&two.pc), stage(&two.deck)), (json!("done"), json!("done")));
    two.close();
    two.connected();
    assert_eq!(two.pc.desk.size(), (1280, 800));
    two.say(Event::Enter);
    until("being used", || two.deck.state()["session"]["here"] == json!(true));
    // All the keys arrive, in order, among many movements, which are joined; the last place always arrives.
    for at in 0..2000u16 {
        two.say(Event::Move { x: at, y: at });
        if at % 100 == 0 {
            two.say(Event::Key { code: at / 100 + 1, down: true });
        }
    }
    two.say(Event::Wheel { x: 0, y: -120 });
    until("the wheel", || two.did().contains(&Event::Wheel { x: 0, y: -120 }));
    let did = two.did();
    let keys: Vec<_> = did.iter().filter_map(|event| if let Event::Key { code, .. } = event { Some(*code) } else { None }).collect();
    assert_eq!(keys, (1..=20).collect::<Vec<_>>());
    assert_eq!(did.iter().rev().find(|event| matches!(event, Event::Move { .. })), Some(&Event::Move { x: 1999, y: 1999 }));
    two.say(Event::Leave);
    until("letting go", || two.did().last() == Some(&Event::Leave) && two.deck.state()["session"]["here"] == json!(false));
    until("how long it takes", || two.pc.state()["session"]["took"].is_number());
    // A monitor was plugged in.
    *two.size.lock().unwrap() = (3200, 1080);
    until("the new size", || two.pc.desk.size() == (3200, 1080));
    two.pc.forget(two.deck.me.id.as_str());
    until("unlinking", || !two.pc.desk.ready() && two.deck.state()["session"].is_null());
}

#[test]
fn it_is_fast() {
    let two = two();
    two.link((true, true));
    two.close();
    two.connected();
    let mut all = vec![];
    for at in 1..=200u16 {
        let sent = Instant::now();
        two.say(Event::Move { x: at, y: 0 });
        let mine = |one: &&(Instant, Event)| one.1 == Event::Move { x: at, y: 0 };
        until("the movement", || two.done.lock().unwrap().iter().any(|one| mine(&one)));
        all.push(two.done.lock().unwrap().iter().find(mine).unwrap().0 - sent);
        thread::sleep(Duration::from_millis(3));
    }
    all.sort();
    println!("from one computer to the other: half under {:?}, 95 of 100 under {:?}, the worst {:?}", all[100], all[190], all[199]);
    assert!(all[100] < Duration::from_millis(8), "{:?}", all[100]);
}

#[test]
fn what_is_copied_goes_with_the_cursor() {
    let two = two();
    two.link((true, true));
    two.close();
    two.connected();
    let [pc, deck] = &two.papers;
    let text = |text: &str| Clip { image: false, data: text.as_bytes().to_vec() };
    let copy = |paper: &Paper, clip: &Clip| paper.lock().unwrap().0 = Some(clip.clone());
    let has = |paper: &Paper, clip: &Clip| paper.lock().unwrap().0.as_ref() == Some(clip);
    let calm = || thread::sleep(Duration::from_millis(400));
    copy(pc, &text("ñandú ✓\nof five bytes and more"));
    calm();
    assert!(deck.lock().unwrap().0.is_none(), "only with the cursor");
    // The desk says whether the cursor is away, which here nobody moves.
    two.say(Event::Enter);
    until("the text", || has(deck, &text("ñandú ✓\nof five bytes and more")));
    two.say(Event::Leave);
    calm();
    two.say(Event::Enter);
    calm();
    assert_eq!((pc.lock().unwrap().1, deck.lock().unwrap().1), (0, 1), "what they already have does not travel again");
    copy(deck, &text("back"));
    two.say(Event::Leave);
    until("the text of the other one", || has(pc, &text("back")));
    // A large image, like a screenshot, and meanwhile the mouse and the keys go on.
    let mut seed = 7u32;
    let rgba: Vec<u8> = (0..1280 * 800 * 4).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect();
    let image = Clip { image: true, data: to_png(1280, 800, &rgba).unwrap() };
    assert!(from_png(&image.data).unwrap() == (1280, 800, rgba));
    copy(pc, &image);
    let began = Instant::now();
    two.say(Event::Enter);
    let mut worst = Duration::ZERO;
    let mut at = 0;
    while !has(deck, &image) {
        at += 1;
        let sent = Instant::now();
        two.say(Event::Key { code: at % 200 + 1, down: at / 200 % 2 == 0 });
        until("a key meanwhile", || two.did().iter().filter(|event| matches!(event, Event::Key { .. })).count() == at as usize);
        worst = worst.max(sent.elapsed());
        thread::sleep(Duration::from_millis(5));
        assert!(began.elapsed() < Duration::from_secs(20));
    }
    println!("{} KB in {:?}, and the slowest key took {worst:?} among {at}", image.data.len() / 1024, began.elapsed());
    assert!(at > 20 && worst < Duration::from_millis(60), "{at} {worst:?}");
    two.say(Event::Leave);
    // Not when the person does not want it, in either direction.
    two.pc.share(false).unwrap();
    copy(pc, &text("mine"));
    two.say(Event::Enter);
    calm();
    assert!(has(deck, &image));
    copy(deck, &text("yours"));
    two.say(Event::Leave);
    calm();
    assert!(has(pc, &text("mine")));
}

#[test]
fn not_without_both_answers() {
    for answers in [(true, false), (false, true)] {
        let two = two();
        two.link(answers);
        assert_eq!((stage(&two.pc), stage(&two.deck)), (json!("failed"), json!("failed")), "{answers:?}");
        assert!(two.pc.peers.all().is_empty() && two.deck.peers.all().is_empty());
    }
}

#[test]
fn says_when_linux_does_not_allow_it_and_goes_on_when_it_does() {
    let two = two();
    *two.able.lock().unwrap() = false;
    two.link((true, true));
    two.close();
    until("the reason", || two.pc.state()["trouble"] == json!("no_hands"));
    assert!(!two.pc.desk.ready());
    *two.able.lock().unwrap() = true;
    two.connected();
    assert!(two.pc.state()["trouble"].is_null());
}

/// Between the two, so that it can be cut or go silent. `rate` is how many KB pass each second, or 0 for all.
fn middle(listen: &'static str, port: u16, to: &'static str, rate: u32) -> Middle {
    let door = TcpListener::bind((listen, port)).unwrap();
    let all = Arc::new(Mutex::new(vec![]));
    let list = all.clone();
    // All the connections share the same air.
    let air = Arc::new(Mutex::new(()));
    thread::spawn(move || for sock in door.incoming().flatten() {
        let Ok(other) = TcpStream::connect((to, port)) else { continue };
        let pass = Arc::new(Mutex::new(()));
        list.lock().unwrap().push((sock.try_clone().unwrap(), other.try_clone().unwrap(), pass.clone()));
        for (mut from, mut to) in [(sock.try_clone().unwrap(), other.try_clone().unwrap()), (other, sock)] {
            let (pass, air) = (pass.clone(), air.clone());
            thread::spawn(move || {
                let mut data = [0; 4096];
                while let Ok(count) = io::Read::read(&mut from, &mut data) {
                    let _pass = pass.lock().unwrap();
                    if rate > 0 {
                        let _air = air.lock().unwrap();
                        thread::sleep(Duration::from_secs_f64(count as f64 / 1024.0 / rate as f64));
                    }
                    if count == 0 || io::Write::write_all(&mut to, &data[..count]).is_err() {
                        break;
                    }
                }
                let _ = to.shutdown(Shutdown::Both);
            });
        }
    });
    all
}

#[test]
fn a_cut_or_a_silence_lets_go_and_it_comes_back() {
    let two = two();
    two.link((true, true));
    two.pc.stop_linking();
    let links = two.through(0);
    let held = |two: &Two| { two.say(Event::Key { code: 30, down: true }); until("the key", || two.did().last() == Some(&Event::Key { code: 30, down: true })); };
    held(&two);
    let last = links.lock().unwrap().pop().unwrap();
    let _ = (last.0.shutdown(Shutdown::Both), last.1.shutdown(Shutdown::Both));
    until("letting go after a cut", || two.did().last() == Some(&Event::Leave));
    until("noticing the cut", || links.lock().unwrap().len() > 0);
    two.connected();
    // As when WiFi goes away: nothing is closed, and nothing arrives. With the cursor there, it is noticed soon.
    let mut border = Border::new(&two.pc.desk);
    for code in [keys::CTRL[0], keys::ALT, keys::J] {
        border.key(Some(code), true, (5, 5), &[Rect { left: 0, top: 0, right: 1920, bottom: 1080 }]);
    }
    assert!(two.pc.desk.away());
    held(&two);
    let last = links.lock().unwrap().pop().unwrap();
    let silence = last.2.lock().unwrap();
    let began = Instant::now();
    until("noticing the silence", || !two.pc.desk.ready());
    assert!(began.elapsed() < Duration::from_millis(3500), "{:?}", began.elapsed());
    until("letting go after a silence", || two.did().last() == Some(&Event::Leave));
    drop(silence);
    two.connected();
}

#[test]
fn a_pause_of_the_network_cuts_nothing_while_the_cursor_is_at_home() {
    let two = two();
    two.link((true, true));
    two.close();
    let links = two.through(0);
    let pass = links.lock().unwrap().last().unwrap().2.clone();
    let silence = pass.lock().unwrap();
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(4) {
        assert!(two.pc.desk.ready(), "cut after {:?}", began.elapsed());
        thread::sleep(Duration::from_millis(50));
    }
    drop(silence);
    two.say(Event::Move { x: 3, y: 4 });
    until("the movement after the pause", || two.did().contains(&Event::Move { x: 3, y: 4 }));
    thread::sleep(Duration::from_secs(1));
    assert!(two.pc.desk.ready() && links.lock().unwrap().len() == 1);
}

/// An image of `size` noisy pixels, which cannot be made smaller.
fn noise(width: usize, height: usize) -> Clip {
    let mut seed = 7u32;
    let rgba: Vec<u8> = (0..width * height * 4).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect();
    Clip { image: true, data: to_png(width, height, &rgba).unwrap() }
}

/// A large image over a poor WiFi, one way and the other: it takes long, but nothing is cut and the mouse goes on.
fn slowly(back: bool) {
    let two = two();
    two.link((true, true));
    two.close();
    let links = two.through(200);
    let image = noise(550, 550);
    let [pc, deck] = &two.papers;
    let (from, to) = if back { (deck, pc) } else { (pc, deck) };
    from.lock().unwrap().0 = Some(image.clone());
    two.say(Event::Enter);
    if back {
        two.say(Event::Leave);
    }
    let began = Instant::now();
    let (mut worst, mut at) = (Duration::ZERO, 0);
    while to.lock().unwrap().0.as_ref() != Some(&image) {
        at += 1;
        let sent = Instant::now();
        two.say(Event::Move { x: at, y: 7 });
        until("a movement meanwhile", || two.did().contains(&Event::Move { x: at, y: 7 }));
        worst = worst.max(sent.elapsed());
        thread::sleep(Duration::from_millis(50));
        assert!(links.lock().unwrap().len() == 1, "it was cut after {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_secs(30));
    }
    println!("back {back}: {} KB in {:?}, the slowest movement {worst:?}", image.data.len() / 1024, began.elapsed());
    assert!(worst < Duration::from_millis(700), "{worst:?}");
}

#[test]
fn a_large_image_there_over_a_poor_network() {
    slowly(false);
}

#[test]
fn a_large_image_back_over_a_poor_network() {
    slowly(true);
}

/// What is inside of a folder, by its path from there.
fn inside(folder: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let (mut all, mut left) = (vec![], vec![folder.to_path_buf()]);
    while let Some(one) = left.pop() {
        for entry in fs::read_dir(one).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                left.push(path);
                all.push((name, None));
            } else {
                all.push((name, Some(fs::read(&path).unwrap())));
            }
        }
    }
    all.sort();
    all
}

fn some_files(two: &Two, name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("vado-test-{}-{name}", two.port));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("fotos ñ/vacía")).unwrap();
    fs::create_dir_all(folder.join("fotos ñ/más/hondo")).unwrap();
    let big: Vec<u8> = (0..3_000_001u32).map(|at| (at * 7 / 3) as u8).collect();
    for (name, data) in [("fotos ñ/uno.bin", &big[..]), ("fotos ñ/más/hondo/dos.txt", b"dos"), ("fotos ñ/nada", b""), ("suelto #1 100%.txt", b"suelto")] {
        fs::write(folder.join(name), data).unwrap();
    }
    for at in 0..300 {
        fs::write(folder.join(format!("fotos ñ/más/{at}")), at.to_string()).unwrap();
    }
    folder
}

#[test]
fn files_go_with_the_cursor() {
    let two = two();
    two.link((true, true));
    two.close();
    two.connected();
    let copy = |at: usize, paths: Vec<PathBuf>| *two.files[at].lock().unwrap() = Some(paths);
    let both = |folder: &Path| vec![folder.join("fotos ñ"), folder.join("suelto #1 100%.txt")];
    let came = |at: usize, from: &Path| {
        until("the files", || two.files[at].lock().unwrap().as_ref().is_some_and(|paths| !paths[0].starts_with(from)));
        let paths = two.files[at].lock().unwrap().clone().unwrap();
        let folder = paths[0].parent().unwrap().to_path_buf();
        assert_eq!(paths, both(&folder));
        assert!(inside(&folder) == inside(from), "the same files with the same names");
        let time = |folder: &Path| fs::metadata(folder.join("fotos ñ/uno.bin")).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        assert_eq!(time(&folder), time(from));
        folder
    };
    // There.
    let mine = some_files(&two, "mine");
    copy(0, both(&mine));
    two.say(Event::Enter);
    until("the files", || two.files[1].lock().unwrap().is_some());
    let first = came(1, &mine);
    until("the end", || two.pc.state()["files"]["stage"] == json!("sent"));
    assert_eq!(two.deck.state()["files"], json!({ "stage": "ready", "coming": true, "count": 304, "size": two.pc.state()["files"]["size"], "done": two.pc.state()["files"]["size"] }));
    // They do not come back, nor go again.
    two.say(Event::Leave);
    thread::sleep(Duration::from_millis(300));
    two.say(Event::Enter);
    thread::sleep(Duration::from_millis(300));
    assert!(two.files[0].lock().unwrap().as_ref() == Some(&both(&mine)) && two.files[1].lock().unwrap().as_ref() == Some(&both(&first)));
    // And back, where the one that drives has to come for them.
    let yours = some_files(&two, "yours");
    copy(1, both(&yours));
    copy(0, vec![]);
    two.say(Event::Leave);
    until("the files back", || two.files[0].lock().unwrap().as_ref().is_some_and(|paths| !paths.is_empty()));
    came(0, &yours);
    // Text after files is only text.
    *two.files[0].lock().unwrap() = None;
    two.papers[0].lock().unwrap().0 = Some(Clip { image: false, data: b"text".to_vec() });
    two.say(Event::Enter);
    until("the text", || two.files[1].lock().unwrap().is_none() && two.papers[1].lock().unwrap().0.is_some());
    // The ones before the last ones are not kept.
    for number in 0..3 {
        fs::write(mine.join("suelto #1 100%.txt"), format!("again {number}")).unwrap();
        *two.files[1].lock().unwrap() = None;
        copy(0, vec![mine.join("suelto #1 100%.txt")]);
        two.say(Event::Leave);
        two.say(Event::Enter);
        until("one more", || two.files[1].lock().unwrap().is_some());
    }
    let kept = std::env::temp_dir().join(format!("vado-test-{}-deck/files", two.port));
    assert_eq!(fs::read_dir(kept).unwrap().count(), 2);
    assert!(!first.exists());
    // Too much is said, and nothing goes.
    let huge = fs::File::create(mine.join("huge")).unwrap();
    huge.set_len(3 << 30).unwrap();
    copy(0, vec![mine.join("huge")]);
    two.say(Event::Leave);
    two.say(Event::Enter);
    until("saying it", || two.pc.state()["files"]["stage"] == json!("files_too_large"));
    assert_eq!(*two.told.lock().unwrap(), ["pc files_too_large"]);
    // Not when the person does not want it.
    two.pc.share(false).unwrap();
    copy(1, vec![yours.join("suelto #1 100%.txt")]);
    two.say(Event::Leave);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(*two.files[0].lock().unwrap(), Some(vec![mine.join("huge")]));
    for folder in [mine, yours] {
        fs::remove_dir_all(folder).unwrap();
    }
}

/// Over a poor WiFi, with all of it shared: the mouse goes on and nothing is cut; a new copy takes the place of the one before,
/// and a connection that is lost leaves nothing half done.
#[test]
fn files_over_a_poor_network() {
    let two = two();
    two.link((true, true));
    two.close();
    let links = two.through(700);
    let folder = std::env::temp_dir().join(format!("vado-test-{}-poor", two.port));
    fs::create_dir_all(&folder).unwrap();
    let big = noise(1000, 750).data;
    let copy = |name: &str, data: &[u8]| {
        fs::write(folder.join(name), data).unwrap();
        *two.files[0].lock().unwrap() = Some(vec![folder.join(name)]);
        two.say(Event::Leave);
        two.say(Event::Enter);
    };
    let has = |name: &str| two.files[1].lock().unwrap().as_ref().is_some_and(|paths| paths[0].ends_with(name));
    copy("big", &big);
    let (mut worst, mut at, began) = (Duration::ZERO, 0, Instant::now());
    while !has("big") {
        at += 1;
        let sent = Instant::now();
        two.say(Event::Move { x: at, y: 7 });
        until("a movement meanwhile", || two.did().contains(&Event::Move { x: at, y: 7 }));
        worst = worst.max(sent.elapsed());
        thread::sleep(Duration::from_millis(30));
        assert!(two.pc.desk.ready() && began.elapsed() < Duration::from_secs(20));
    }
    println!("{} KB in {:?}, the slowest movement {worst:?} of {at}", big.len() / 1024, began.elapsed());
    assert!(at > 20 && worst < Duration::from_millis(400), "{worst:?}");
    assert_eq!(*two.told.lock().unwrap(), ["deck coming", "deck ready"]);
    // Another copy while the first one is still going.
    copy("late", &big);
    let done = |least: u64| two.deck.state()["files"]["stage"] == json!("moving") && two.deck.state()["files"]["done"].as_u64().unwrap() > least;
    until("the beginning", || done(100_000));
    copy("small", b"small");
    until("the small one", || has("small"));
    thread::sleep(Duration::from_millis(500));
    assert!(has("small") && two.pc.state()["files"]["stage"] == json!("sent"));
    assert_eq!(two.told.lock().unwrap().len(), 2, "nobody is told about the one that nobody wants");
    // The network goes in the middle: the rest goes on, and it can be tried again.
    copy("late", &big[1..]);
    until("the beginning", || done(100_000));
    let last = links.lock().unwrap().pop().unwrap();
    let _ = (last.0.shutdown(Shutdown::Both), last.1.shutdown(Shutdown::Both));
    until("the failure", || two.deck.state()["files"]["stage"] == json!("failed") && two.pc.state()["files"]["stage"] == json!("failed"));
    assert!(has("small") && two.pc.desk.ready() && two.told.lock().unwrap().last().unwrap() == "deck failed");
    two.say(Event::Leave);
    two.say(Event::Enter);
    until("trying again", || has("late"));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn names_of_the_other_system() {
    let on = |windows| move |name: &str| vado::files::safe(name, windows);
    for name in ["", ".", "..", "a/b", "/etc", "a\0"] {
        assert_eq!((on(true)(name), on(false)(name)), (None, None), "{name}");
    }
    for (name, windows) in [("a.txt", "a.txt"), ("..\\..\\a", ".._.._a"), ("C:evil", "C_evil"), ("a: b?.txt", "a_ b_.txt"), ("con.txt", "_con.txt"), ("COM1", "_COM1"), ("común", "común"), ("end. ", "end._"), (".bashrc", ".bashrc")] {
        assert_eq!(on(true)(name).unwrap(), windows);
        assert_eq!(on(false)(name).unwrap(), name);
    }
    let long = on(false)(&("ñ".repeat(200) + ".jpeg")).unwrap();
    assert!(long.len() <= 240 && long.ends_with("ñ.jpeg"));
}
