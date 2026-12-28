//! Bluetooth, for when the network does not answer. See "Bluetooth" in docs/protocol.md.
use crate::linking::Near;
use crate::network::IDLE;
use crate::service::{log, Role, Service};
use crate::tls::Link;
use crate::wire::*;
use serde_json::{json, Value};
use std::io;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg_attr(windows, path = "bluetooth/windows.rs")]
#[cfg_attr(target_os = "linux", path = "bluetooth/linux.rs")]
mod system;
pub use system::{radio, system_paired};

const CHANNEL: u8 = 25;
const COMPANY: u16 = 0xffff;                                                        // the one for those that have none
const MARK: &[u8] = b"VDO1";
const LOOK: Duration = Duration::from_secs(5);
const SHOWN: Duration = Duration::from_secs(180);                                   // the most it stays visible

/// Asks the person whether another device that wants to pair shows the same number.
type Confirm = Arc<dyn Fn(String) -> bool + Send + Sync>;

#[derive(Default)]
struct Shown {
    beacon: Option<system::Beacon>,
    door: Option<system::Door>,
    turn: u64,
}

/// What the system says.
#[derive(Default)]
struct System {
    on: AtomicBool,
    looking: AtomicBool,
    paired: Mutex<Vec<String>>,
    looked: Mutex<Option<Instant>>,
}

impl System {
    fn look(&self) {
        let on = radio().is_ok_and(|radio| radio.1);
        self.on.store(on, Ordering::SeqCst);
        let paired = system_paired();
        if on || !paired.is_empty() {
            *self.paired.lock().unwrap() = paired;      // turned off, the system can forget for a while who it is paired with
        }
        self.looking.store(false, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub struct Bluetooth {
    /// Not in the tests.
    pub enabled: bool,
    system: Arc<System>,
    calling: Mutex<()>,             // there can only be one connection from here to each device
    shown: Mutex<Shown>,
}

fn number_of(address: &str) -> Option<u64> {
    u64::from_str_radix(&address.replace(':', ""), 16).ok()
}

pub fn text_of(address: u64) -> String {
    address.to_be_bytes()[2..].iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(":")
}

/// The one that is driven waits for the other one; the one that drives only looks at its own radio.
pub fn start(service: &Arc<Service>) {
    let service = service.clone();
    thread::spawn(move || {
        let mut before = String::new();
        loop {
            match radio() {
                Ok((address, on)) => {
                    *service.me.bluetooth.lock().unwrap() = Some(address);
                    service.bluetooth.system.on.store(on, Ordering::SeqCst);
                    if service.role == Role::Drives {
                        return;
                    }
                    if on {
                        let result = system::take(|| log("Bluetooth ready"), |sock, address| service.serve(sock, None, Some(address)));
                        if let Err(error) = result {
                            log(format_args!("Bluetooth: {error}"));
                        }
                    }
                }
                Err(error) => if error != before {
                    log(format_args!("Bluetooth: {error}"));
                    before = error;
                },
            }
            thread::sleep(Duration::from_secs(5));
        }
    });
}

impl Bluetooth {
    pub fn new(enabled: bool) -> Bluetooth {
        Bluetooth { enabled, ..Default::default() }
    }

    pub fn usable(&self) -> bool {
        self.paired();              // looks again when what it knows is old
        self.enabled && self.system.on.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> Value {
        json!({ "on": self.usable() })
    }

    /// The addresses paired with the system. It never waits: what is old is looked up for the next time.
    pub fn paired(&self) -> Vec<String> {
        let mut looked = self.system.looked.lock().unwrap();
        if self.enabled && looked.is_none_or(|when| when.elapsed() > LOOK) && !self.system.looking.swap(true, Ordering::SeqCst) {
            *looked = Some(Instant::now());
            let system = self.system.clone();
            thread::spawn(move || system.look());
        }
        self.system.paired.lock().unwrap().clone()
    }

    /// To a linked device that is also paired with the system.
    pub fn connect(&self, service: &Service, id: &str) -> Result<Link> {
        let _calling = self.calling.lock().unwrap();
        let Some(peer) = service.peers.get(id) else { return fail("not_paired") };
        // The system would ask to pair with any other.
        let Some(address) = peer.bluetooth.filter(|address| system_paired().contains(address)) else { return fail("not_bonded") };
        let link = system::open(&address).and_then(|sock| Link::to(sock, &service.me, id, IDLE))?;
        service.peers.bluetooth_at(id, &address);
        Ok(link)
    }

    /// Listens for the devices that have their linking screen open; `change` gets the list every time it grows.
    pub fn nearby(&self, time: Duration, going: impl Fn() -> bool, change: impl Fn(Vec<Near>)) {
        if !self.usable() {
            return;
        }
        let (says, heard) = std::sync::mpsc::channel();
        // It listens until it is dropped.
        let _watcher = match system::listen(says) {
            Ok(watcher) => watcher,
            Err(error) => return log(format_args!("Bluetooth, looking for devices: {error}")),
        };
        let (end, mut all) = (Instant::now() + time, Vec::<Near>::new());
        while going() && Instant::now() < end {
            let Some(near) = heard.recv_timeout(Duration::from_millis(200)).ok().and_then(|(data, from)| near_of(&data, from)) else { continue };
            if !all.iter().any(|other| other.id == near.id) {
                all.push(near);
                change(all.clone());
            }
        }
    }

    /// To a device that is not linked yet. Just after pairing the systems, the first connection can fail.
    pub fn open_new(&self, address: &str) -> io::Result<TcpStream> {
        let mut tries = 0;
        loop {
            match system::open(address) {
                Err(error) if tries < 3 => {
                    log(format_args!("Bluetooth, connecting: {error}"));
                    tries += 1;
                    thread::sleep(Duration::from_secs(1));
                }
                result => return result,
            }
        }
    }

    /// While the linking screen is open: lets the two systems pair, and the one that is driven says that Vado is here.
    pub fn show(&self, service: &Arc<Service>) {
        self.hide();
        if !self.usable() {
            return;
        }
        let turn = {
            let mut shown = self.shown.lock().unwrap();
            let host = service.clone();
            match system::open_door(Arc::new(move |number| host.linking.bond(number))) {
                Ok(door) => shown.door = Some(door),
                Err(error) => log(format_args!("Bluetooth, letting others pair: {error}")),
            }
            if service.role == Role::Obeys {
                match system::advertise(&beacon_of(service)) {
                    Ok(beacon) => shown.beacon = Some(beacon),
                    Err(error) => log(format_args!("Bluetooth, being seen: {error}")),
                }
            }
            shown.turn += 1;
            shown.turn
        };
        let service = service.clone();
        thread::spawn(move || {
            thread::sleep(SHOWN);
            if service.bluetooth.shown.lock().unwrap().turn == turn {
                service.bluetooth.hide();
            }
        });
    }

    pub fn hide(&self) {
        let mut shown = self.shown.lock().unwrap();
        shown.turn += 1;
        (shown.beacon, shown.door) = (None, None);          // each one stops when it is dropped
    }

    /// Makes the two systems pair. The other one must have its linking screen open.
    pub fn bond(&self, address: &str) -> Result<()> {
        if !system_paired().iter().any(|other| other == address) {
            system::pair(address)?;
        }
        *self.system.looked.lock().unwrap() = None;
        Ok(())
    }
}

/// The other way of `beacon_of`; `from` is the address that sent it.
pub fn near_of(data: &[u8], from: u64) -> Option<Near> {
    if data.len() != 18 || !data.starts_with(MARK) {
        return None;
    }
    let address = data[12..].iter().fold(0, |rest, &byte| rest << 8 | byte as u64);
    Some(Near { id: hex(&data[4..12]), name: "Linux".into(), kind: "linux".into(), address: None, port: 0, bluetooth: Some(text_of(if address == 0 { from } else { address })) })
}

/// What the others read to know that this is Vado: see "Pairing" in docs/protocol.md.
fn beacon_of(service: &Service) -> Vec<u8> {
    let address = service.me.bluetooth.lock().unwrap().as_deref().and_then(number_of).unwrap_or(0);
    [MARK, &unhex(&service.me.id).unwrap_or_default()[..8], &address.to_be_bytes()[2..]].concat()
}
