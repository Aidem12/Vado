//! A keyboard and a mouse that do not exist, made with Linux's uinput. The desktop takes them as real ones, so nobody has to
//! give permission each time. The mouse says places and not movements, as the ones of virtual machines do: that way the other
//! computer always knows where the cursor is.
use crate::input::Event;
use crate::keys;
use crate::session::Hands;
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

const PLACE: &str = "/dev/uinput";
const SYN: u16 = 0;
const KEY: u16 = 1;
const REL: u16 = 2;
const ABS: u16 = 3;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const REL_WHEEL_FINE: u16 = 11;
const REL_HWHEEL_FINE: u16 = 12;
const STEP: i32 = 120;

const UI_DEV_CREATE: u64 = 0x5501;
const UI_DEV_SETUP: u64 = 0x405c_5503;
const UI_ABS_SETUP: u64 = 0x401c_5504;
const UI_SET_EVBIT: u64 = 0x4004_5564;
const UI_SET_KEYBIT: u64 = 0x4004_5565;
const UI_SET_RELBIT: u64 = 0x4004_5566;
const UI_SET_ABSBIT: u64 = 0x4004_5567;

#[repr(C)]
struct Setup { bus: u16, vendor: u16, product: u16, version: u16, name: [u8; 80], effects: u32 }

#[repr(C)]
struct AbsSetup { code: u16, value: i32, minimum: i32, maximum: i32, fuzz: i32, flat: i32, resolution: i32 }

fn ask<T: Copy>(file: &File, what: u64, value: T) -> io::Result<()> {
    if unsafe { libc::ioctl(file.as_raw_fd(), what as _, value) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Whether the person can make them.
pub fn allowed() -> bool {
    OpenOptions::new().write(true).open(PLACE).is_ok()
}

/// One device. It goes away when it is closed.
struct Device(File);

impl Device {
    fn new(name: &str, product: u16, bits: &[(u64, u16)], places: &[u16]) -> io::Result<Device> {
        let file = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(PLACE)?;
        for &(what, bit) in bits {
            ask(&file, what, bit as libc::c_ulong)?;
        }
        for &code in places {
            ask(&file, UI_ABS_SETUP, &AbsSetup { code, value: 0, minimum: 0, maximum: 65535, fuzz: 0, flat: 0, resolution: 0 } as *const AbsSetup)?;
        }
        let mut setup = Setup { bus: 0x06, vendor: 0x5644, product, version: 1, name: [0; 80], effects: 0 };       // 6: virtual
        setup.name[..name.len()].copy_from_slice(name.as_bytes());
        ask(&file, UI_DEV_SETUP, &setup as *const Setup)?;
        ask(&file, UI_DEV_CREATE, 0 as libc::c_ulong)?;
        Ok(Device(file))
    }

    fn send(&mut self, events: &[(u16, u16, i32)]) -> io::Result<()> {
        let mut data = Vec::with_capacity((events.len() + 1) * size_of::<libc::input_event>());
        for &(kind, code, value) in events.iter().chain([&(SYN, 0, 0)]) {
            data.extend_from_slice(&[0; size_of::<libc::timeval>()]);              // the system puts the time
            data.extend_from_slice(&kind.to_ne_bytes());
            data.extend_from_slice(&code.to_ne_bytes());
            data.extend_from_slice(&value.to_ne_bytes());
        }
        self.0.write_all(&data)
    }
}

pub struct Virtual {
    keyboard: Device,
    mouse: Device,
    held: HashSet<u16>,
    /// What is missing for a whole step of each wheel.
    rest: (i32, i32),
}

impl Virtual {
    pub fn new() -> io::Result<Virtual> {
        let mut keyboard = vec![(UI_SET_EVBIT, KEY)];
        keyboard.extend((1..=keys::LAST).map(|code| (UI_SET_KEYBIT, code)));
        let mut mouse = vec![(UI_SET_EVBIT, KEY), (UI_SET_EVBIT, REL), (UI_SET_EVBIT, ABS), (UI_SET_ABSBIT, 0), (UI_SET_ABSBIT, 1)];
        mouse.extend((keys::LEFT..=keys::EXTRA).map(|code| (UI_SET_KEYBIT, code)));
        mouse.extend([REL_HWHEEL, REL_WHEEL, REL_WHEEL_FINE, REL_HWHEEL_FINE].map(|code| (UI_SET_RELBIT, code)));
        Ok(Virtual { keyboard: Device::new("Vado keyboard", 1, &keyboard, &[])?, mouse: Device::new("Vado mouse", 2, &mouse, &[0, 1])?, held: HashSet::new(), rest: (0, 0) })
    }

    fn device(&mut self, code: u16) -> &mut Device {
        if keys::is_button(code) { &mut self.mouse } else { &mut self.keyboard }
    }
}

/// The whole steps in `rest`, which keeps what is left.
fn steps(rest: &mut i32, more: i32) -> i32 {
    if *rest * more < 0 {
        *rest = 0;                  // the other way: it starts again
    }
    *rest += more;
    let whole = *rest / STEP;
    *rest -= whole * STEP;
    whole
}

impl Hands for Virtual {
    fn does(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::Move { x, y } => self.mouse.send(&[(ABS, 0, x as i32), (ABS, 1, y as i32)]),
            Event::Wheel { x, y } => {
                let (x, y) = (x as i32, y as i32);
                let (whole_x, whole_y) = (steps(&mut self.rest.0, x), steps(&mut self.rest.1, y));
                let all = [(REL, REL_HWHEEL_FINE, x), (REL, REL_HWHEEL, whole_x), (REL, REL_WHEEL_FINE, y), (REL, REL_WHEEL, whole_y)];
                self.mouse.send(&all.into_iter().filter(|one| one.2 != 0).collect::<Vec<_>>())
            }
            Event::Key { code, down } => {
                let known = (1..=keys::LAST).contains(&code) || (keys::LEFT..=keys::EXTRA).contains(&code);
                if !known || !(if down { self.held.insert(code) } else { self.held.remove(&code) }) {
                    return Ok(());
                }
                self.device(code).send(&[(KEY, code, down as i32)])
            }
            Event::Leave => {
                for code in std::mem::take(&mut self.held) {
                    self.device(code).send(&[(KEY, code, 0)])?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
