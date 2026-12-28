//! What the mouse and the keyboard do, without any mouse nor keyboard.
use vado::border::{Act, Border, Desk, Edge, Item, Rect, Side};
use vado::input::{take, Event};
use vado::keys::{self, from_windows};

const MAIN: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
const SECOND: Rect = Rect { left: 1920, top: 100, right: 3200, bottom: 900 };

/// Where the cursor of the other computer goes to be out of sight.
const ASIDE: Event = Event::Move { x: 65535, y: 32768 };

fn desk(side: Side) -> Desk {
    let desk = Desk::default();
    desk.set_side(side);
    desk.set_edge(Edge::Touch);
    desk.set_size(1280, 800);
    desk.connect(true);
    desk
}

fn said(desk: &Desk) -> Vec<Event> {
    desk.items.lock().unwrap().try_iter().filter_map(|item| match item { Item::Event(event) => Some(event), Item::Wake => None }).collect()
}

fn at(x: f64, y: f64) -> Event {
    Event::Move { x: (x / 1279.0 * 65535.0).round() as u16, y: (y / 799.0 * 65535.0).round() as u16 }
}

#[test]
fn goes_and_comes_back_on_every_side() {
    for (side, from, out, there, back, home) in [
        (Side::Right, (1919, 540), (1925, 540), (2.0, 400.0), (-10, 0), (1915, 540)),
        (Side::Left, (0, 540), (-3, 540), (1277.0, 400.0), (10, 0), (4, 540)),
        (Side::Top, (960, 0), (960, -2), (640.0, 2.0f64.mul_add(-1.0, 799.0)), (0, 10), (960, 4)),
        (Side::Bottom, (960, 1079), (960, 1080), (640.0, 2.0), (0, -10), (960, 1075)),
    ] {
        let desk = desk(side);
        let mut border = Border::new(&desk);
        assert_eq!(border.motion((900, 500), (910, 500), 0, &[MAIN], true), Act::Pass);
        assert_eq!(border.motion(from, out, 0, &[MAIN], true), Act::Swallow, "{side:?}");
        assert!(desk.away());
        let events = said(&desk);
        assert_eq!(events[0], Event::Enter);
        let (Event::Move { x, y }, Event::Move { x: right_x, y: right_y }) = (events[1], at(there.0, there.1)) else { panic!("{events:?}") };
        assert!(x.abs_diff(right_x) < 60 && y.abs_diff(right_y) < 60, "{side:?}: {events:?}");
        // The cursor of Windows has not moved: every movement starts from the same place.
        let Act::Back(place) = border.motion(from, (from.0 + back.0, from.1 + back.1), 0, &[MAIN], true) else { panic!("{side:?}") };
        assert!((place.0 - home.0).abs() <= 1 && (place.1 - home.1).abs() <= 1, "{side:?}: {place:?}");
        assert!(!desk.away());
        assert_eq!(said(&desk), [Event::Leave, ASIDE]);
    }
}

#[test]
fn only_the_outer_monitor_has_a_way_out() {
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    // Over the second monitor, which begins lower, there is nothing to the right of the first one.
    assert_eq!(border.motion((1919, 50), (1930, 50), 0, &[MAIN, SECOND], true), Act::Pass);
    assert_eq!(border.motion((3199, 500), (3205, 500), 0, &[MAIN, SECOND], true), Act::Swallow);
    let Act::Back((x, y)) = border.motion((3199, 500), (3100, 500), 0, &[MAIN, SECOND], true) else { panic!() };
    assert_eq!((x, y), (3195, 500));
}

#[test]
fn stays_when_it_should() {
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    assert_eq!(border.motion((1919, 5), (1930, 5), 0, &[MAIN], false), Act::Pass, "a game has the cursor");
    border.key(Some(keys::LEFT), true, (1919, 5), &[MAIN]);
    assert_eq!(border.motion((1919, 5), (1930, 5), 0, &[MAIN], true), Act::Pass, "dragging");
    border.key(Some(keys::LEFT), false, (1919, 5), &[MAIN]);
    desk.pause(true);
    assert_eq!(border.motion((1919, 5), (1930, 5), 0, &[MAIN], true), Act::Pass, "paused");
    desk.pause(false);
    desk.connect(false);
    assert_eq!(border.motion((1919, 5), (1930, 5), 0, &[MAIN], true), Act::Pass, "not connected");
    desk.connect(true);
    assert_eq!(border.motion((1919, 5), (1930, 5), 0, &[MAIN], true), Act::Swallow);
}

#[test]
fn dragging_there_does_not_come_back() {
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    border.motion((1919, 5), (1930, 5), 0, &[MAIN], true);
    border.key(Some(keys::LEFT), true, (0, 0), &[MAIN]);
    assert_eq!(border.motion((1919, 5), (1800, 5), 0, &[MAIN], true), Act::Swallow);
    border.key(Some(keys::LEFT), false, (0, 0), &[MAIN]);
    assert!(matches!(border.motion((1919, 5), (1918, 5), 0, &[MAIN], true), Act::Back(_)));
}

#[test]
fn keys_are_let_go_where_they_were_pressed() {
    const A: Option<u16> = Some(30);
    const SHIFT: Option<u16> = Some(42);
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    let key = |border: &mut Border, code, down| border.key(code, down, (1919, 5), &[MAIN]);
    assert_eq!(key(&mut border, SHIFT, true), Act::Pass);
    border.motion((1919, 5), (1930, 5), 0, &[MAIN], true);
    said(&desk);
    assert_eq!(key(&mut border, SHIFT, false), Act::Pass, "Windows knew that it was held");
    assert_eq!(key(&mut border, A, true), Act::Swallow);
    assert_eq!(key(&mut border, A, true), Act::Swallow);          // repeated
    assert_eq!(said(&desk), [Event::Key { code: 30, down: true }]);
    assert!(matches!(border.motion((1919, 5), (1800, 5), 0, &[MAIN], true), Act::Back(_)));
    assert_eq!(said(&desk), [Event::Leave, ASIDE]);
    assert_eq!(key(&mut border, A, true), Act::Swallow, "still held from there");
    assert_eq!(key(&mut border, A, false), Act::Swallow, "Windows never knew");
    assert_eq!(key(&mut border, A, true), Act::Pass);
    assert_eq!(key(&mut border, A, false), Act::Pass);
    assert!(border.idle() && said(&desk).is_empty());
}

#[test]
fn the_shortcut_goes_and_comes_back() {
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    let key = |border: &mut Border, code, down| border.key(Some(code), down, (900, 5), &[MAIN]);
    assert_eq!((key(&mut border, 29, true), key(&mut border, 56, true)), (Act::Pass, Act::Pass));
    assert_eq!(key(&mut border, keys::J, true), Act::Swallow);
    assert!(desk.away());
    assert_eq!(key(&mut border, keys::J, true), Act::Swallow);
    assert!(desk.away(), "held, it does not go back and forth");
    assert_eq!((key(&mut border, keys::J, false), key(&mut border, 56, false), key(&mut border, 29, false)), (Act::Swallow, Act::Pass, Act::Pass));
    for code in [29, 56, keys::J] {
        key(&mut border, code, true);
    }
    assert!(!desk.away());
    for code in [29, 56, keys::J] {
        assert_eq!(key(&mut border, code, false), Act::Swallow);
    }
    assert!(border.idle());
}

#[test]
fn a_lost_connection_gives_everything_back() {
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    border.motion((1919, 5), (1930, 5), 0, &[MAIN], true);
    desk.connect(false);
    assert_eq!(border.key(Some(30), true, (0, 0), &[MAIN]), Act::Pass);
    assert!(!desk.away());
    desk.connect(true);
    border.motion((1919, 5), (1930, 5), 0, &[MAIN], true);
    border.key(Some(29), true, (0, 0), &[MAIN]);
    border.forget();
    assert!(!desk.away() && border.idle());
}

#[test]
fn events_survive_the_trip() {
    let all = [Event::Move { x: 1, y: 65535 }, Event::Wheel { x: -120, y: 240 }, Event::Key { code: 0x110, down: true }, Event::Key { code: 30, down: false }, Event::Enter, Event::Leave, Event::Ping(123456789), Event::Pong(7), Event::Size { width: 1280, height: 800 }, Event::Fetch, Event::Clip { image: true, size: 0xff_fffe }, Event::Clip { image: false, size: 5 }, Event::Piece([1, 2, 3, 255]), Event::Got(70000), Event::Files(9)];
    let mut data = vec![];
    all.iter().for_each(|event| event.write(&mut data));
    // In two pieces that cut one of them.
    let (mut inbox, mut got) = (data[..13].to_vec(), vec![]);
    got.extend(take(&mut inbox).unwrap());
    inbox.extend_from_slice(&data[13..]);
    got.extend(take(&mut inbox).unwrap());
    assert_eq!(got, all);
    assert!(inbox.is_empty() && take(&mut vec![99, 0, 0, 0, 0]).is_err());
}

#[test]
fn keys_have_their_place() {
    for (key, scan, extended, code) in [
        (0x41, 0x1e, false, 30), (0xa0, 0x2a, false, 42), (0xa1, 0x36, true, 54), (0xa3, 0x1d, true, 97), (0xa5, 0x38, true, 100), (0x25, 0x4b, true, 105), (0x64, 0x4b, false, 75),
        (0x90, 0x45, true, 69), (0x13, 0x45, false, 119), (0x91, 0x46, false, 70), (0x2c, 0x37, true, 99), (0x6a, 0x37, false, 55), (0x5b, 0x5b, true, 125), (0xe2, 0x56, false, 86), (0x7b, 0x58, false, 88), (0xaf, 0x30, true, 115), (0xad, 0, false, 113),
    ] {
        assert_eq!(from_windows(key, scan, extended), Some(code), "{key:x} {scan:x}");
    }
    assert_eq!(from_windows(0xa2, 0x21d, false), None, "the Ctrl that AltGr brings");
    assert_eq!(from_windows(0xa0, 0x22a, false), None);
}

/// Each of `steps` is a movement down, with the milliseconds since the one before. Whether it went over.
fn down(border: &mut Border, desk: &Desk, now: &mut u32, steps: &[(u32, i32)]) -> bool {
    for &(past, far) in steps {
        *now = now.wrapping_add(past);
        border.motion((960, 1079), (960, 1079 + far), *now, &[MAIN], true);
    }
    desk.away()
}

#[test]
fn a_quick_move_to_the_taskbar_stays() {
    let desk = desk(Side::Bottom);
    desk.set_edge(Edge::Push);
    let (mut border, mut now) = (Border::new(&desk), u32::MAX - 1000);        // the clock of Windows starts again after 49 days
    // It gets there very fast, and goes on for a tenth of a second.
    assert!(!down(&mut border, &desk, &mut now, &[(8, 120); 13]));
    // Then the hand trembles over the taskbar, which has just come up.
    assert!(!down(&mut border, &desk, &mut now, &[(100, 1); 30]));
    // It goes up to an icon and comes down again.
    border.motion((960, 1079), (960, 1050), now, &[MAIN], true);
    assert!(!down(&mut border, &desk, &mut now, &[(8, 60); 20]));
    // Several times, with some rest.
    for _ in 0..5 {
        now = now.wrapping_add(1000);
        assert!(!down(&mut border, &desk, &mut now, &[(8, 60); 20]));
    }
    assert!(said(&desk).is_empty());
}

#[test]
fn pushing_goes_over_and_comes_back() {
    for (edge, enough) in [(Edge::Push, 250), (Edge::Firm, 500)] {
        let desk = desk(Side::Bottom);
        desk.set_edge(edge);
        let (mut border, mut now) = (Border::new(&desk), 5000);
        let count = enough / 8;
        assert!(!down(&mut border, &desk, &mut now, &vec![(8, 5); count]), "{edge:?}");
        assert!(down(&mut border, &desk, &mut now, &[(8, 5); 5]), "{edge:?}");
        // Two short pushes, one after the other, are also enough when they add up.
        let mut up = |border: &mut Border, times: usize| (0..times).any(|_| { now += 8; matches!(border.motion((960, 800), (960, 795), now, &[MAIN], true), Act::Back(_)) });
        assert!(!up(&mut border, count / 2) && desk.away());
        assert!(up(&mut border, count) && !desk.away(), "{edge:?}");
    }
}

#[test]
fn what_is_dragged_there_is_let_go_before_the_cursor_goes_out_of_sight() {
    let desk = desk(Side::Right);
    let mut border = Border::new(&desk);
    border.motion((1919, 5), (1930, 5), 0, &[MAIN], true);
    border.key(Some(keys::LEFT), true, (0, 0), &[MAIN]);
    said(&desk);
    border.forget();
    assert_eq!(said(&desk), [Event::Leave, ASIDE]);
}

#[test]
fn the_hidden_cursor_waits_far_from_every_edge() {
    for (side, _) in Side::ALL.map(|one| (one.1, ())) {
        let desk = desk(side);
        let mut border = Border::new(&desk);
        for code in [29, 56, keys::J] {
            border.key(Some(code), true, (900, 5), &[MAIN]);
        }
        let (x, y) = border.parking();
        assert!(desk.away() && (200..1720).contains(&x) && (200..880).contains(&y), "{side:?}: {x} {y}");
    }
}
