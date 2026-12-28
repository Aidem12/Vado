//! Messages over any stream of bytes. See "Messages" in docs/protocol.md.
use serde_json::{json, Value};
use std::fmt;
use std::io::{self, Read, Write};

pub const PROTOCOL: u64 = 1;
const MAX: usize = 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    /// The interface shows it in the user's language, by its code.
    Said(String),
    /// The other side went away.
    Net(io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn code(&self) -> &str {
        match self {
            Error::Said(code) => code,
            Error::Net(_) => "lost",
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Net(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Said(code) => f.write_str(code),
            Error::Net(error) => error.fmt(f),
        }
    }
}

pub fn fail<T>(code: &str) -> Result<T> {
    Err(Error::Said(code.into()))
}

pub fn send_message(stream: &mut impl Write, kind: &str, mut values: Value) -> Result<()> {
    values["type"] = json!(kind);
    let data = values.to_string().into_bytes();
    if data.len() > MAX {
        return fail("too_many");
    }
    let mut all = (data.len() as u32).to_be_bytes().to_vec();
    all.extend(data);
    stream.write_all(&all)?;
    Ok(stream.flush()?)
}

fn number(stream: &mut impl Read) -> Result<u32> {
    let mut data = [0; 4];
    stream.read_exact(&mut data)?;
    Ok(u32::from_be_bytes(data))
}

fn exactly(stream: &mut impl Read, size: usize) -> Result<Vec<u8>> {
    let mut data = vec![0; size];
    stream.read_exact(&mut data)?;
    Ok(data)
}

pub fn read_message(stream: &mut impl Read, kinds: &[&str]) -> Result<Value> {
    let size = number(stream)? as usize;
    if size > MAX {
        return fail("protocol");
    }
    match serde_json::from_slice::<Value>(&exactly(stream, size)?) {
        Ok(message) if message["type"].as_str().is_some_and(|kind| kinds.contains(&kind)) => Ok(message),
        _ => fail("protocol"),
    }
}

/// No control characters, nor those that nobody sees or that turn the text around.
pub fn printable(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

/// A short text from the other device, safe to show.
pub fn text(message: &Value, key: &str) -> Result<String> {
    match message[key].as_str() {
        Some(value) => Ok(value.chars().filter(|&c| printable(c)).collect::<String>().trim().chars().take(64).collect()),
        None => fail("protocol"),
    }
}

/// A Bluetooth address as "AA:BB:CC:DD:EE:FF", or None.
pub fn bluetooth_address(value: &Value) -> Option<String> {
    let value = value.as_str()?.to_ascii_uppercase();
    let parts: Vec<_> = value.split(':').collect();
    (parts.len() == 6 && parts.iter().all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))).then_some(value)
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

pub fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    parts.iter().for_each(|part| digest.update(part));
    digest.finish().as_ref().try_into().unwrap()
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut data = [0; N];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut data).expect("random numbers");
    data
}
