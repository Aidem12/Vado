//! Hears the mouse and the keyboard of Windows before anybody else, and keeps for itself what is for the other computer.
use crate::border::{Act, Border, Desk, Rect};
use crate::{keys, service::log};
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HANDLE, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, UOI_NAME};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::UI::Magnification::{MagInitialize, MagShowSystemCursor};
use windows::Win32::UI::WindowsAndMessaging::*;

const CURSOR: u32 = WM_APP;
const LOOK: u32 = 200;                                      // milliseconds
const AGAIN: Duration = Duration::from_secs(15);            // Windows takes out, without a word, a hook that was slow once
const AWAKE: Duration = Duration::from_secs(20);

/// Only for the tests: when it is not 0, only what is marked with it is looked at, and the rest passes.
pub static ONLY: AtomicUsize = AtomicUsize::new(0);

struct Here {
    border: Border<'static>,
    desk: Arc<Desk>,
    monitors: Vec<Rect>,
    hooks: Vec<HHOOK>,
    /// Where the cursor was when it went away. It is hidden meanwhile.
    home: Option<(i32, i32)>,
    hooked: Instant,
    awake: Instant,
}

thread_local!(static HERE: RefCell<Option<Here>> = const { RefCell::new(None) });

fn cursor() -> (i32, i32) {
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// A game hides the cursor and moves it by itself. Programs also hide it while the person writes, and that is not a game.
fn free() -> bool {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    if unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags == CURSOR_SHOWING {
        return true;
    }
    !confined() && !full_screen()
}

/// Whether a program keeps the cursor inside of a place.
fn confined() -> bool {
    let mut place = RECT::default();
    unsafe {
        GetClipCursor(&mut place).is_ok()
            && (place.right - place.left < GetSystemMetrics(SM_CXVIRTUALSCREEN) || place.bottom - place.top < GetSystemMetrics(SM_CYVIRTUALSCREEN))
    }
}

/// Whether the window that is used covers its whole monitor. One that is maximized does not count, nor the desktop.
fn full_screen() -> bool {
    unsafe {
        let window = GetForegroundWindow();
        let mut name = [0u16; 16];
        let size = GetClassNameW(window, &mut name) as usize;
        if window.is_invalid() || IsZoomed(window).as_bool() || ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&name[..size]).as_str()) {
            return false;
        }
        let (mut place, mut monitor) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        if GetWindowRect(window, &mut place).is_err() || !GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool() {
            return false;
        }
        let whole = monitor.rcMonitor;
        place.left <= whole.left && place.top <= whole.top && place.right >= whole.right && place.bottom >= whole.bottom
    }
}

fn monitors() -> Vec<Rect> {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, place: *mut RECT, all: LPARAM) -> BOOL {
        let place = *place;
        (*(all.0 as *mut Vec<Rect>)).push(Rect { left: place.left, top: place.top, right: place.right, bottom: place.bottom });
        true.into()
    }
    let mut all: Vec<Rect> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all
}

/// Whether the person sees the usual desktop, and not the lock screen or a question of Windows.
fn usual_desktop() -> bool {
    unsafe {
        let Ok(desktop) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else { return false };
        let (mut name, mut size) = ([0u16; 32], 0);
        let known = GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(name.as_mut_ptr() as _), size_of_val(&name) as u32, Some(&mut size)).is_ok();
        let _ = CloseDesktop(desktop);
        known && String::from_utf16_lossy(&name).trim_end_matches('\0').eq_ignore_ascii_case("default")
    }
}

fn put((x, y): (i32, i32)) {
    let _ = unsafe { SetCursorPos(x, y) };
}

/// Windows does not do it from inside of a hook, and says nothing: it has to be from the loop of this thread.
fn show_or_hide_soon() {
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), CURSOR, WPARAM(0), LPARAM(0)) };
}

/// Windows shows it by itself if this program ends.
fn show_or_hide() {
    let away = HERE.with(|here| here.try_borrow().is_ok_and(|here| here.as_ref().is_some_and(|here| here.home.is_some())));
    if !unsafe { MagShowSystemCursor(!away) }.as_bool() {
        log("the cursor could not be hidden or shown");
    }
}

impl Here {
    /// Hides the cursor when it goes away, and shows it when it comes back, for whatever reason.
    fn settle(&mut self) {
        match (self.desk.away(), self.home) {
            (true, None) => {
                self.home = Some(cursor());
                show_or_hide_soon();
                put(self.border.parking());
            }
            (false, Some(home)) => {
                self.home = None;
                put(home);                  // when the border knows a better place, it goes there afterwards
                show_or_hide_soon();
            }
            _ => {}
        }
    }
}

/// Does what the border says. True when nobody else has to know.
fn does(act: Act) -> bool {
    match act {
        Act::Pass => false,
        Act::Swallow => true,
        Act::Back(place) => {
            put(place);
            true
        }
    }
}

/// Not when Windows calls again from inside of the same thing: that is what we did ourselves.
fn with(work: impl FnOnce(&mut Here) -> Act) -> bool {
    HERE.with(|here| here.try_borrow_mut().ok().and_then(|mut here| here.as_mut().map(|here| {
        let act = work(here);
        here.settle();
        act
    }))).is_some_and(does)
}

fn ours(mark: usize) -> bool {
    let only = ONLY.load(SeqCst);
    only == 0 || only == mark
}

unsafe extern "system" fn on_mouse(code: i32, what: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(info.0 as *const MSLLHOOKSTRUCT);
        let high = (info.mouseData >> 16) as u16;
        let button = |code: u16, down: bool| with(|here| here.border.key(Some(code), down, cursor(), &here.monitors));
        let side = if high == XBUTTON1 { keys::SIDE } else { keys::EXTRA };
        let taken = ours(info.dwExtraInfo) && match what.0 as u32 {
            WM_MOUSEMOVE => with(|here| {
                let away = here.desk.away();
                if !away && !here.desk.ready() {
                    return Act::Pass;               // games move the mouse thousands of times each second
                }
                here.border.motion(cursor(), (info.pt.x, info.pt.y), info.time, &here.monitors, away || free())
            }),
            WM_MOUSEWHEEL => with(|here| here.border.wheel(0, high as i16)),
            WM_MOUSEHWHEEL => with(|here| here.border.wheel(high as i16, 0)),
            WM_LBUTTONDOWN => button(keys::LEFT, true),
            WM_LBUTTONUP => button(keys::LEFT, false),
            WM_RBUTTONDOWN => button(keys::RIGHT, true),
            WM_RBUTTONUP => button(keys::RIGHT, false),
            WM_MBUTTONDOWN => button(keys::MIDDLE, true),
            WM_MBUTTONUP => button(keys::MIDDLE, false),
            WM_XBUTTONDOWN => button(side, true),
            WM_XBUTTONUP => button(side, false),
            _ => false,
        };
        if taken {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, what, info)
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = &*(info.0 as *const KBDLLHOOKSTRUCT);
        let place = keys::from_windows(key.vkCode, key.scanCode, key.flags.contains(LLKHF_EXTENDED));
        if ours(key.dwExtraInfo) && with(|here| here.border.key(place, !key.flags.contains(LLKHF_UP), cursor(), &here.monitors)) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, what, info)
}

fn hook() -> windows::core::Result<Vec<HHOOK>> {
    unsafe {
        let program = GetModuleHandleW(None)?.into();
        Ok(vec![SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(program), 0)?, SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(program), 0)?])
    }
}

fn look() {
    let usual = usual_desktop();
    HERE.with(|here| {
        let Ok(mut here) = here.try_borrow_mut() else { return };
        let Some(here) = here.as_mut() else { return };
        if usual { here.border.check(); } else { here.border.forget(); }
        here.settle();
        here.monitors = monitors();
        if here.desk.away() && here.awake.elapsed() > AWAKE {
            // Windows would think that nobody is there.
            unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
            here.awake = Instant::now();
        }
        if here.hooked.elapsed() > AGAIN && here.border.idle() {
            if let Ok(fresh) = hook() {
                std::mem::replace(&mut here.hooks, fresh).into_iter().for_each(|old| { let _ = unsafe { UnhookWindowsHookEx(old) }; });
            }
            here.hooked = Instant::now();
        }
    });
}

/// Begins to listen, on a thread of its own that does nothing else: Windows waits for it with every movement.
pub fn start(desk: Arc<Desk>) {
    thread::spawn(move || {
        let hooks = match hook() {
            Ok(hooks) => hooks,
            Err(error) => return log(format_args!("the mouse and the keyboard cannot be heard: {error}")),
        };
        // This thread lives as long as the program.
        let shared: &'static Desk = unsafe { &*Arc::into_raw(desk.clone()) };
        let now = Instant::now();
        HERE.with(|here| *here.borrow_mut() = Some(Here { border: Border::new(shared), desk, monitors: monitors(), hooks, home: None, hooked: now, awake: now }));
        unsafe {
            if !MagInitialize().as_bool() {
                log("the cursor cannot be hidden");
            }
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            SetTimer(None, 0, LOOK, None);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_TIMER {
                    look();
                } else if message.message == CURSOR {
                    show_or_hide();
                }
                DispatchMessageW(&message);
            }
        }
        log("the mouse and the keyboard are no longer heard");
    });
}
