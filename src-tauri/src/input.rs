//! What travels while a computer drives another one. See "Driving" in docs/protocol.md.
use crate::wire::{fail, Result};

/// Codes of keys and buttons are the ones of Linux (input-event-codes.h).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Where the cursor is: 0 is the left or the top of the desktop, and 65535 the right or the bottom.
    Move { x: u16, y: u16 },
    /// 120 for each step of the wheel, up and right.
    Wheel { x: i16, y: i16 },
    Key { code: u16, down: bool },
    /// The cursor came to this computer.
    Enter,
    /// It left: everything that is held is let go.
    Leave,
    Ping(u32),
    Pong(u32),
    /// The size of the desktop.
    Size { width: u16, height: u16 },
    /// Asks for what is on the other clipboard, when it is new.
    Fetch,
    /// What is on the clipboard comes next, in pieces.
    Clip { image: bool, size: u32 },
    /// The last one can have more than what is missing.
    Piece([u8; 4]),
    /// How much of it has arrived: more is sent only when what is on its way is little.
    Got(u32),
    /// Files were copied, and wait on the computer that obeys for the other one to ask for them with this number.
    Files(u32),
}

/// The largest thing of a clipboard that travels.
pub const CLIP_MAX: usize = 16 * 1024 * 1024 - 1;

impl Event {
    pub fn write(&self, to: &mut Vec<u8>) {
        let mut put = |tag: u8, data: &[u8]| {
            to.push(tag);
            to.extend_from_slice(data);
        };
        let two = |a: [u8; 2], b: [u8; 2]| [a[0], a[1], b[0], b[1]];
        match *self {
            Event::Move { x, y } => put(1, &two(x.to_be_bytes(), y.to_be_bytes())),
            Event::Wheel { x, y } => put(2, &two(x.to_be_bytes(), y.to_be_bytes())),
            Event::Key { code, down } => put(3, &two(code.to_be_bytes(), [0, down as u8])),
            Event::Enter => put(4, &[0; 4]),
            Event::Leave => put(5, &[0; 4]),
            Event::Ping(time) => put(6, &time.to_be_bytes()),
            Event::Pong(time) => put(7, &time.to_be_bytes()),
            Event::Size { width, height } => put(8, &two(width.to_be_bytes(), height.to_be_bytes())),
            Event::Fetch => put(9, &[0; 4]),
            Event::Clip { image, size } => put(10, &((image as u32) << 24 | size).to_be_bytes()),
            Event::Piece(data) => put(11, &data),
            Event::Got(size) => put(12, &size.to_be_bytes()),
            Event::Files(offer) => put(13, &offer.to_be_bytes()),
        }
    }
}

const SIZE: usize = 5;

/// Takes the whole events out of what has arrived; the rest waits for more.
pub fn take(data: &mut Vec<u8>) -> Result<Vec<Event>> {
    let whole = data.len() / SIZE * SIZE;
    let events = data[..whole].chunks_exact(SIZE).map(|item| {
        let (a, b) = (u16::from_be_bytes([item[1], item[2]]), u16::from_be_bytes([item[3], item[4]]));
        let time = u32::from_be_bytes([item[1], item[2], item[3], item[4]]);
        Ok(match item[0] {
            1 => Event::Move { x: a, y: b },
            2 => Event::Wheel { x: a as i16, y: b as i16 },
            3 => Event::Key { code: a, down: b != 0 },
            4 => Event::Enter,
            5 => Event::Leave,
            6 => Event::Ping(time),
            7 => Event::Pong(time),
            8 => Event::Size { width: a, height: b },
            9 => Event::Fetch,
            10 if item[1] < 2 => Event::Clip { image: item[1] == 1, size: time & 0xff_ffff },
            11 => Event::Piece([item[1], item[2], item[3], item[4]]),
            12 => Event::Got(time),
            13 => Event::Files(time),
            _ => return fail("protocol"),
        })
    }).collect();
    data.drain(..whole);
    events
}
