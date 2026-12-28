//! With a real clipboard: cargo test --test board -- --ignored
//! On Windows it is not the one of the person, but the one of a session that nobody sees. On Linux it is whichever there is,
//! and wl-clipboard or xclip play the other programs.
use vado::clipboard::{from_png, to_png, Clip, Own};

fn text(text: &str) -> Clip {
    Clip { image: false, data: text.as_bytes().to_vec() }
}

fn picture() -> (Vec<u8>, Clip) {
    let rgba: Vec<u8> = (0..300 * 200u32).flat_map(|at| [at as u8, (at / 300) as u8, 77, 255]).collect();
    let clip = Clip { image: true, data: to_png(300, 200, &rgba).unwrap() };
    (rgba, clip)
}

#[test]
#[ignore]
#[cfg(windows)]
fn the_clipboard_of_windows() {
    use windows::core::w;
    use windows::Win32::System::StationsAndDesktops::*;
    unsafe {
        let station = CreateWindowStationW(None, 0, 0x37f, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        SetThreadDesktop(CreateDesktopW(w!("vado"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1ff, None).unwrap()).unwrap();
    }
    let mut other = arboard::Clipboard::new().unwrap();
    assert!(other.get_text().is_err(), "this is the clipboard of the person");
    let mut own = Own::open().unwrap();
    other.set_text("uno\r\ndos ñ ✓").unwrap();
    assert_eq!(own.get(), Some(text("uno\ndos ñ ✓")));
    assert_eq!(own.get(), None, "nothing new");
    own.set(&text("tres\ncuatro")).unwrap();
    assert_eq!(own.get(), None, "it came from the other computer");
    assert_eq!(other.get_text().unwrap(), "tres\r\ncuatro");
    let (rgba, clip) = picture();
    own.set(&clip).unwrap();
    let got = other.get_image().unwrap();
    assert!((got.width, got.height) == (300, 200) && got.bytes[..] == rgba[..]);
    other.set_image(got).unwrap();
    assert!(from_png(&own.get().unwrap().data).unwrap() == (300, 200, rgba));
    // What a password manager does.
    use arboard::SetExtWindows;
    other.set().exclude_from_monitoring().text("secret").unwrap();
    assert_eq!(own.get(), None);
}

#[test]
#[ignore]
#[cfg(target_os = "linux")]
fn the_clipboard_of_linux() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let wayland = std::env::var("WAYLAND_DISPLAY").is_ok_and(|name| !name.is_empty());
    let copy = |data: &[u8], kind: &str| {
        let mut command = if wayland { Command::new("wl-copy") } else { Command::new("xclip") };
        command.args(if wayland { vec!["--type", kind] } else { vec!["-selection", "clipboard", "-t", if kind == "text/plain" { "UTF8_STRING" } else { kind }] });
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(data).unwrap();
        assert!(child.wait().unwrap().success());
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    let paste = |kind: &str| {
        let mut command = if wayland { Command::new("wl-paste") } else { Command::new("xclip") };
        command.args(if wayland { vec!["--no-newline", "--type", kind] } else { vec!["-selection", "clipboard", "-o", "-t", if kind == "text/plain" { "UTF8_STRING" } else { kind }] });
        command.output().unwrap().stdout
    };
    let mut own = Own::open().unwrap();
    copy("uno\ndos ñ ✓".as_bytes(), "text/plain");
    assert_eq!(own.get(), Some(text("uno\ndos ñ ✓")));
    own.set(&text("tres\ncuatro")).unwrap();
    assert_eq!(String::from_utf8(paste("text/plain")).unwrap(), "tres\ncuatro");
    assert_eq!(own.get(), Some(text("tres\ncuatro")), "the same, so that it does not travel again");
    let (rgba, clip) = picture();
    own.set(&clip).unwrap();
    assert!(from_png(&paste("image/png")).unwrap() == (300, 200, rgba));
    assert!(own.get() == Some(clip.clone()), "the same image, byte by byte");
    copy(&clip.data, "image/png");
    assert!(own.get() == Some(clip));
}
