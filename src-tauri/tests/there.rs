//! Links with a real Vado on Linux and drives it: VADO_THERE=address cargo test --test there -- --ignored --nocapture
//! Somebody has to open "Link a computer" there, and say yes to the number that is shown here.
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::sync::{Arc, Mutex};
use vado::border::Item;
use vado::clipboard::{Board, Clip};
use vado::input::Event;
use vado::network::PORT;
use vado::service::{Role, Service, Settings};

struct Pretended(Arc<Mutex<Option<Clip>>>);
impl Board for Pretended {
    fn get(&mut self) -> Option<Clip> {
        self.0.lock().unwrap().clone()
    }
    fn set(&mut self, clip: &Clip) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(clip.clone());
        Ok(())
    }
}

#[test]
#[ignore]
fn links_and_drives() {
    // Not the clipboard of the person.
    let paper = Arc::new(Mutex::new(Some(Clip { image: false, data: b"from Windows".to_vec() })));
    let board = Pretended(paper.clone());
    let address = std::env::var("VADO_THERE").expect("VADO_THERE");
    let folder = std::env::temp_dir().join("vado-test-there");
    let _ = std::fs::remove_dir_all(&folder);
    let pc = Service::new(Settings {
        name: "Test PC".into(), kind: "windows", role: Role::Drives, folder, port: PORT, host: Some("127.0.0.1"), bluetooth: false,
        hands: Box::new(|| Err(std::io::ErrorKind::Unsupported.into())), size: Box::new(|| (0, 0)), board: Box::new(|| Ok(Box::new(board))), tell: Box::new(|_, _, _| ()),
    }).unwrap();
    pc.start();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(50);
        while !done() {
            assert!(Instant::now() < end, "{what}: {}", pc.state());
            sleep(Duration::from_millis(20));
        }
    };
    pc.start_linking();
    until("searching", &|| pc.state()["linking"]["looking"] == false);
    pc.pair_with(address, PORT).unwrap();
    until("the number", &|| pc.state()["linking"]["stage"] == "code");
    println!("the number is {}", pc.state()["linking"]["code"]);
    pc.answer_linking(true);
    until("the other yes", &|| pc.state()["linking"]["stage"] == "done");
    pc.stop_linking();
    until("the connection", &|| pc.desk.ready());
    println!("connected: {:?}", pc.desk.size());
    sleep(Duration::from_secs(1));
    let say = |event| { pc.desk.says.send(Item::Event(event)).unwrap(); sleep(Duration::from_millis(50)); };
    say(Event::Enter);
    for at in 0..20 {
        say(Event::Move { x: at * 3000, y: at * 2000 });
    }
    for event in [Event::Key { code: 0x110, down: true }, Event::Key { code: 0x110, down: false }, Event::Wheel { x: 0, y: -120 }, Event::Key { code: 30, down: true }, Event::Key { code: 30, down: false }] {
        say(event);
    }
    say(Event::Key { code: 42, down: true });           // Shift is let go by itself on leaving
    until("the time", &|| pc.state()["session"]["took"].is_number());
    println!("{}", pc.state()["session"]);
    sleep(Duration::from_secs(4));                  // to copy something else there
    say(Event::Leave);
    sleep(Duration::from_secs(1));
    println!("the other clipboard goes to this one, when it knows how: {:?}", paper.lock().unwrap().take());
    sleep(Duration::from_secs(2));
}

/// With the one that `links_and_drives` linked: goes there and back for a minute, copying on this side, and nothing is cut.
#[test]
#[ignore]
fn stays_connected() {
    let paper = Arc::new(Mutex::new(None));
    let board = Pretended(paper.clone());
    let pc = Service::new(Settings {
        name: "Test PC".into(), kind: "windows", role: Role::Drives, folder: std::env::temp_dir().join("vado-test-there"), port: PORT, host: Some("127.0.0.1"), bluetooth: false,
        hands: Box::new(|| Err(std::io::ErrorKind::Unsupported.into())), size: Box::new(|| (0, 0)), board: Box::new(|| Ok(Box::new(board))), tell: Box::new(|_, _, _| ()),
    }).unwrap();
    pc.start();
    let (began, mut cuts, mut was, mut slow, mut turn) = (Instant::now(), 0, false, 0.0f64, 0);
    let say = |event| { pc.desk.says.send(Item::Event(event)).unwrap(); sleep(Duration::from_millis(20)); };
    while began.elapsed() < Duration::from_secs(60) {
        let now = pc.desk.ready();
        if now != was {
            println!("{:>6} ms: {}", began.elapsed().as_millis(), if now { "connected" } else { "cut" });
            cuts += was as u32;
            was = now;
        }
        if !now {
            sleep(Duration::from_millis(50));
            continue;
        }
        turn += 1;
        *paper.lock().unwrap() = Some(Clip { image: false, data: format!("copy {turn}").into_bytes() });
        say(Event::Enter);
        for at in 0..25u16 {
            say(Event::Move { x: 20000 + at * 500, y: 30000 });
        }
        say(Event::Leave);
        say(Event::Move { x: 65535, y: 32768 });
        for _ in 0..10 {
            sleep(Duration::from_millis(50));
            slow = slow.max(pc.state()["session"]["took"].as_f64().unwrap_or(0.0));
        }
    }
    println!("{turn} times, {cuts} cuts, the slowest answer {slow} ms");
    assert!(was && cuts == 0);
}

/// With the one that `links_and_drives` linked: sends a file of 300 MB there, and it takes back whatever was copied there.
#[test]
#[ignore]
fn carries_files() {
    struct Files(Arc<Mutex<Option<Vec<std::path::PathBuf>>>>);
    impl Board for Files {
        fn get(&mut self) -> Option<Clip> {
            None
        }
        fn set(&mut self, _: &Clip) -> Result<(), String> {
            Ok(())
        }
        fn files(&mut self) -> Option<Vec<std::path::PathBuf>> {
            self.0.lock().unwrap().clone()
        }
        fn set_files(&mut self, paths: &[std::path::PathBuf]) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(paths.to_vec());
            Ok(())
        }
    }
    let file = std::env::temp_dir().join("vado grande ñ.bin");
    std::fs::write(&file, (0..300u32 << 20).map(|at| (at / 5 * 3) as u8).collect::<Vec<_>>()).unwrap();
    let paper = Arc::new(Mutex::new(Some(vec![file.clone()])));
    let board = Files(paper.clone());
    let pc = Service::new(Settings {
        name: "Test PC".into(), kind: "windows", role: Role::Drives, folder: std::env::temp_dir().join("vado-test-there"), port: PORT, host: Some("127.0.0.1"), bluetooth: false,
        hands: Box::new(|| Err(std::io::ErrorKind::Unsupported.into())), size: Box::new(|| (0, 0)), board: Box::new(|| Ok(Box::new(board))), tell: Box::new(|what, _, _| println!("told: {what}")),
    }).unwrap();
    pc.start();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(60);
        while !done() {
            assert!(Instant::now() < end, "{what}: {}", pc.state());
            sleep(Duration::from_millis(10));
        }
    };
    let say = |event| pc.desk.says.send(Item::Event(event)).unwrap();
    until("the connection", &|| pc.desk.ready());
    say(Event::Enter);
    until("the file", &|| {
        say(Event::Move { x: 30000, y: 30000 });
        let state = pc.state();
        SLOW.fetch_max(state["session"]["took"].as_f64().unwrap_or(0.0) as u32, std::sync::atomic::Ordering::SeqCst);
        state["files"]["stage"] == "sent"
    });
    println!("sent; meanwhile the slowest answer took {} ms", SLOW.load(std::sync::atomic::Ordering::SeqCst));
    std::fs::remove_file(&file).unwrap();
    sleep(Duration::from_secs(20));             // to paste it there, and to copy something else
    say(Event::Leave);
    until("something back", &|| paper.lock().unwrap().as_ref().is_some_and(|paths| paths[0] != file));
    for path in paper.lock().unwrap().iter().flatten() {
        println!("came: {:?} {:?}", path.file_name().unwrap(), std::fs::read_to_string(path));
    }
}
static SLOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
