//! The virtual keyboard and mouse with the real uinput of Linux. It needs root: cargo test --test hands -- --ignored
#![cfg(target_os = "linux")]
use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;
use vado::hands::{allowed, Virtual};
use vado::input::Event;
use vado::session::Hands;

/// What the desktop reads of one of them.
fn open(name: &str) -> File {
    for one in fs::read_dir("/sys/class/input").unwrap().flatten() {
        let path = one.path();
        let event = one.file_name().into_string().unwrap();
        if !event.starts_with("event") || fs::read_to_string(path.join("device/name")).unwrap_or_default().trim() != name {
            continue;
        }
        let place = format!("/dev/input/{event}");
        if !Path::new(&place).exists() {                // a container without udev
            let number = fs::read_to_string(path.join("dev")).unwrap();
            let (major, minor) = number.trim().split_once(':').unwrap();
            fs::create_dir_all("/dev/input").unwrap();
            let text = std::ffi::CString::new(place.clone()).unwrap();
            assert_eq!(unsafe { libc::mknod(text.as_ptr(), libc::S_IFCHR | 0o600, libc::makedev(major.parse().unwrap(), minor.parse().unwrap())) }, 0);
        }
        let file = File::open(place).unwrap();
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        return file;
    }
    panic!("there is no {name}");
}

fn read(file: &mut File) -> Vec<(u16, u16, i32)> {
    sleep(Duration::from_millis(30));
    let mut data = vec![];
    let _ = file.read_to_end(&mut data);
    let two = |at: &[u8]| u16::from_ne_bytes(at.try_into().unwrap());
    data.chunks(24).map(|one| (two(&one[16..18]), two(&one[18..20]), i32::from_ne_bytes(one[20..24].try_into().unwrap()))).filter(|one| one.0 != 0).collect()
}

#[test]
#[ignore]
fn linux_gets_what_was_done() {
    assert!(allowed());
    let mut hands = Virtual::new().unwrap();
    sleep(Duration::from_millis(300));
    let (mut mouse, mut keyboard) = (open("Vado mouse"), open("Vado keyboard"));
    let mut does = |event| hands.does(event).unwrap();
    does(Event::Move { x: 100, y: 65535 });
    assert_eq!(read(&mut mouse), [(3, 0, 100), (3, 1, 65535)]);
    does(Event::Wheel { x: 0, y: -120 });
    assert_eq!(read(&mut mouse), [(2, 11, -120), (2, 8, -1)]);
    does(Event::Wheel { x: 0, y: 60 });
    assert_eq!(read(&mut mouse), [(2, 11, 60)]);
    does(Event::Wheel { x: 0, y: 60 });
    assert_eq!(read(&mut mouse), [(2, 11, 60), (2, 8, 1)]);
    does(Event::Key { code: 0x110, down: true });
    does(Event::Key { code: 0x110, down: false });
    assert_eq!(read(&mut mouse), [(1, 0x110, 1), (1, 0x110, 0)]);
    // Every key that Windows can say exists here too.
    for code in 1..=vado::keys::LAST {
        does(Event::Key { code, down: true });
        does(Event::Key { code, down: false });
        assert_eq!(read(&mut keyboard).iter().filter(|one| one.0 == 1).copied().collect::<Vec<_>>(), [(1, code, 1), (1, code, 0)]);
    }
    // What was held is let go when the cursor leaves or the connection is lost.
    does(Event::Key { code: 30, down: true });
    does(Event::Key { code: 0x111, down: true });
    read(&mut keyboard);
    read(&mut mouse);
    does(Event::Leave);
    assert_eq!((read(&mut keyboard), read(&mut mouse)), (vec![(1, 30, 0)], vec![(1, 0x111, 0)]));
}

/// What desktops use to read their devices has to see a mouse and a keyboard, and the places as such. It needs udev and libinput-tools.
#[test]
#[ignore]
fn the_desktop_sees_a_mouse_and_a_keyboard() {
    let mut hands = Virtual::new().unwrap();
    sleep(Duration::from_millis(1000));                 // for udev to look at them
    let place = |name| {
        let file = open(name);
        fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).unwrap()
    };
    let list = std::process::Command::new("timeout").args(["3", "stdbuf", "-oL", "libinput", "debug-events", "--show-keycodes", "--device"]).args([place("Vado mouse"), place("Vado keyboard")])
        .stdout(std::process::Stdio::piped()).spawn().unwrap();
    sleep(Duration::from_millis(1000));
    for event in [
        Event::Move { x: 0, y: 65535 }, Event::Move { x: 32768, y: 32768 }, Event::Key { code: 0x110, down: true }, Event::Key { code: 0x110, down: false },
        Event::Wheel { x: 0, y: -120 }, Event::Key { code: 30, down: true }, Event::Key { code: 30, down: false },
    ] {
        hands.does(event).unwrap();
        sleep(Duration::from_millis(100));
    }
    let said = String::from_utf8(list.wait_with_output().unwrap().stdout).unwrap();
    println!("{said}");
    for what in ["POINTER_MOTION_ABSOLUTE", "BTN_LEFT", "POINTER_SCROLL_WHEEL", "KEY_A"] {
        assert!(said.contains(what), "{what}");
    }
}
