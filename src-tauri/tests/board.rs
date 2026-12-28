//! With a real clipboard: cargo test --test board -- --ignored
//! On Windows it is not the one of the person, but the one of a session that nobody sees. On Linux it is whichever there is,
//! and wl-clipboard or xclip play the other programs.
use std::path::PathBuf;
use vado::clipboard::{from_png, to_png, Clip, Own};

fn text(text: &str) -> Clip {
    Clip { image: false, data: text.as_bytes().to_vec() }
}

fn picture() -> (Vec<u8>, Clip) {
    let rgba: Vec<u8> = (0..300 * 200u32).flat_map(|at| [at as u8, (at / 300) as u8, 77, 255]).collect();
    let clip = Clip { image: true, data: to_png(300, 200, &rgba).unwrap() };
    (rgba, clip)
}

fn two_files() -> Vec<PathBuf> {
    let folder = std::env::temp_dir().join("vado test ñ");
    std::fs::create_dir_all(&folder).unwrap();
    ["uno #1 100%.txt", "dos ñ.txt"].map(|name| { let path = folder.join(name); std::fs::write(&path, name).unwrap(); path }).to_vec()
}

#[test]
#[ignore]
#[cfg(windows)]
fn the_clipboard_of_windows() {
    use windows::core::w;
    use windows::Win32::System::StationsAndDesktops::*;
    let person = vado::system::clipboard_changes();
    unsafe {
        let station = CreateWindowStationW(None, 0, 0x37f, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        SetThreadDesktop(CreateDesktopW(w!("vado"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1ff, None).unwrap()).unwrap();
    }
    // Each session counts its own; what another test left there does not matter.
    assert_ne!(vado::system::clipboard_changes(), person, "this is the clipboard of the person");
    let mut other = arboard::Clipboard::new().unwrap();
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
    // Files, as the Explorer copies them.
    let files = two_files();
    assert_eq!(own.files(), None, "there is an image");
    other.clear().unwrap();
    other.set().file_list(&files).unwrap();
    assert_eq!(own.files(), Some(files.clone()));
    assert_eq!((own.files(), own.get()), (None, None), "nothing new");
    other.set_text("before").unwrap();
    own.set_files(&files[..1]).unwrap();
    assert!(other.get_text().is_err(), "only the files stay");
    assert_eq!((own.files(), own.get()), (None, None), "they came from the other computer");
    assert_eq!(other.get().file_list().unwrap(), files[..1]);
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
    // Files, as Dolphin copies them.
    assert_eq!(own.files(), None);
    let files = two_files();
    let folder = files[0].parent().unwrap().to_string_lossy().replace(' ', "%20").replace('ñ', "%C3%B1");
    copy(format!("file://{folder}/uno%20%231%20100%25.txt\r\nfile://{folder}/dos%20%C3%B1.txt\r\n").as_bytes(), "text/uri-list");
    assert_eq!(own.files(), Some(files.clone()));
    own.set_files(&files).unwrap();
    assert_eq!(own.files(), Some(files.clone()), "the same, so that they do not travel again");
    let list = String::from_utf8(paste("text/uri-list")).unwrap();
    println!("{list}");
    let list: Vec<_> = list.lines().map(|line| line.trim_end().to_string()).collect();
    assert_eq!(list.len(), 2);
    assert!(list[0].starts_with("file:///") && list[0].ends_with("/uno%20%231%20100%25.txt"));
}
