//! From the keys of Windows to those of Linux. They are places on the keyboard, not letters: the layout is chosen on the
//! computer that is driven.

pub const J: u16 = 36;
pub const CTRL: [u16; 2] = [29, 97];
pub const ALT: u16 = 56;
pub const LEFT: u16 = 0x110;
pub const RIGHT: u16 = 0x111;
pub const MIDDLE: u16 = 0x112;
pub const SIDE: u16 = 0x113;
pub const EXTRA: u16 = 0x114;
/// The last key that there can be; from LEFT on they are buttons.
pub const LAST: u16 = 248;

pub fn is_button(code: u16) -> bool {
    code >= LEFT
}

/// `scan` and `extended` as Windows' keyboard hook gives them; `virtual_key` is only for the keys without a place.
pub fn from_windows(virtual_key: u32, scan: u32, extended: bool) -> Option<u16> {
    // These two share a place, told apart by the key.
    match virtual_key {
        0x13 => return Some(119),               // Pause
        0x90 => return Some(69),                // Num Lock
        _ => {}
    }
    // With more than a byte they are not real: the Ctrl that comes with AltGr, or the Shift that comes with the number pad.
    let code = match (scan, extended) {
        (0x36, _) => 54,                        // the right Shift, which the hook calls extended
        (1..=0x53 | 0x56..=0x58, false) => scan as u16,
        (0x59, false) => 117,                   // = of the number pad
        (0x64..=0x6e, false) => 183 + (scan - 0x64) as u16,     // F13 to F23
        (0x70, false) => 93,                    // of Japanese keyboards, as the next ones
        (0x73, false) => 89,
        (0x76, false) => 194,                   // F24
        (0x79, false) => 92,
        (0x7b, false) => 94,
        (0x7d, false) => 124,
        (0x7e, false) => 121,                   // . of Brazilian number pads
        (0x10, true) => 165,                    // previous song
        (0x19, true) => 163,                    // next song
        (0x1c, true) => 96,                     // Enter of the number pad
        (0x1d, true) => 97,                     // right Ctrl
        (0x20, true) => 113,                    // mute
        (0x21, true) => 140,                    // calculator
        (0x22, true) => 164,                    // play and pause
        (0x24, true) => 166,                    // stop
        (0x2e, true) => 114,                    // volume
        (0x30, true) => 115,
        (0x32, true) => 172,                    // home page
        (0x35, true) => 98,                     // / of the number pad
        (0x37, true) => 99,                     // Print Screen
        (0x54, false) => 99,                    // and with Alt
        (0x38, true) => 100,                    // AltGr
        (0x46, true) => 119,                    // Pause with Ctrl
        (0x47, true) => 102,                    // Home
        (0x48, true) => 103,                    // up
        (0x49, true) => 104,                    // Page Up
        (0x4b, true) => 105,                    // left
        (0x4d, true) => 106,                    // right
        (0x4f, true) => 107,                    // End
        (0x50, true) => 108,                    // down
        (0x51, true) => 109,                    // Page Down
        (0x52, true) => 110,                    // Insert
        (0x53, true) => 111,                    // Delete
        (0x5b, true) => 125,                    // the two keys of Windows
        (0x5c, true) => 126,
        (0x5d, true) => 127,                    // menu
        (0x5f, true) => 142,                    // sleep
        (0x65, true) => 217,                    // search
        (0x66, true) => 156,                    // bookmarks
        (0x67, true) => 173,                    // refresh
        (0x69, true) => 159,                    // forward
        (0x6a, true) => 158,                    // back
        (0x6b, true) => 157,                    // this computer
        (0x6c, true) => 155,                    // mail
        (0x6d, true) => 226,                    // music
        (0, _) => match virtual_key {           // some keyboards give no place for these
            0xad => 113, 0xae => 114, 0xaf => 115, 0xb0 => 163, 0xb1 => 165, 0xb2 => 166, 0xb3 => 164,
            _ => return None,
        },
        _ => return None,
    };
    Some(code)
}
