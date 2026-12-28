//! With the real mouse hook of Windows. It moves the cursor for a moment, so it only runs when asked: cargo test --test capture -- --ignored
//! Only what this test sends is looked at: what the person does meanwhile goes on as always.
#![cfg(windows)]
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};
use vado::border::{Desk, Edge, Item, Side};
use vado::capture::{start, ONLY};
use vado::input::Event;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MARK: usize = 0x5644;

fn send(input: INPUT) {
    assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
    sleep(Duration::from_millis(15));
}
fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
    send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: MARK } } });
}
/// F24: nothing uses it, in case that it got through.
fn key(up: bool) {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F24, wScan: 0x76, dwFlags: flags, time: 0, dwExtraInfo: MARK } } });
}
fn cursor() -> (i32, i32) {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.unwrap();
    (at.x, at.y)
}

#[test]
#[ignore]
fn the_real_mouse_goes_and_comes_back() {
    unsafe { let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    ONLY.store(MARK, SeqCst);
    let desk = Arc::new(Desk::default());
    desk.set_side(Side::Right);
    desk.set_size(1280, 800);
    desk.set_edge(Edge::Push);
    desk.connect(true);
    start(desk.clone());
    sleep(Duration::from_millis(300));
    let said = || desk.items.lock().unwrap().try_iter().filter_map(|item| match item { Item::Event(event) => Some(event), Item::Wake => None }).collect::<Vec<_>>();
    let home = cursor();
    let right = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) } - 1;
    let began = Instant::now();
    unsafe { SetCursorPos(right, home.1) }.unwrap();
    mouse(-1, 0, 0, MOUSEEVENTF_MOVE);          // from here on the cursor can also be hidden, as when somebody was writing
    mouse(1, 0, 0, MOUSEEVENTF_MOVE);
    // Reaching the edge is not enough, but pushing is.
    for _ in 0..4 {
        mouse(40, 0, 0, MOUSEEVENTF_MOVE);
    }
    let soon = desk.away();
    let mut shown = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut shown) }.unwrap();
    println!("cursor {:?} at {:?}", shown.flags, cursor());
    for _ in 0..30 {
        if !desk.away() {
            mouse(20, 0, 0, MOUSEEVENTF_MOVE);
        }
    }
    let (went, waiting, first) = (desk.away(), cursor(), said());
    // Away, also a movement that goes further out counts whole: Windows does not cut it at the edge of the screen.
    mouse(60, 0, 0, MOUSEEVENTF_MOVE);
    if desk.away() {             // or else the person would get them
        mouse(0, 0, -120, MOUSEEVENTF_WHEEL);
        mouse(0, 0, 0, MOUSEEVENTF_LEFTDOWN);
        mouse(0, 0, 0, MOUSEEVENTF_LEFTUP);
        key(false);
        key(true);
    }
    let (second, still, reached) = (said(), cursor(), unsafe { GetAsyncKeyState(VK_F24.0 as i32) });
    sleep(Duration::from_millis(700));              // to see that the cursor is not there
    for _ in 0..60 {
        if desk.away() {
            mouse(-30, 0, 0, MOUSEEVENTF_MOVE);
        }
    }
    let (away, back, last) = (desk.away(), cursor(), said());
    desk.connect(false);
    unsafe { SetCursorPos(home.0, home.1) }.unwrap();
    println!("in {:?}: {first:?}\n{second:?}\nwaiting at {waiting:?}, still {still:?}, back {back:?}, {} events until coming back", began.elapsed(), last.len());
    assert!(!soon && went && first[0] == Event::Enter);
    let place = |event: &Event| if let Event::Move { x, .. } = event { Some(*x as f64 / 65535.0 * 1279.0) } else { None };
    let (from, to) = (place(&first[1]).unwrap(), second.iter().find_map(place).unwrap());
    assert!(to - from > 20.0, "from {from} to {to}");
    assert_eq!(second[1..], [Event::Wheel { x: 0, y: -120 }, Event::Key { code: 0x110, down: true }, Event::Key { code: 0x110, down: false }, Event::Key { code: 194, down: true }, Event::Key { code: 194, down: false }]);
    assert!(still == waiting && still.0 < right - 200, "the cursor of Windows waits far from the edge");
    assert!((right - 60..=right).contains(&back.0), "and comes back next to it (nobody should touch the mouse meanwhile)");
    assert_eq!(reached, 0, "Windows does not get the key");
    assert!(!away && last[last.len() - 2..] == [Event::Leave, Event::Move { x: 65535, y: 32768 }]);
}
