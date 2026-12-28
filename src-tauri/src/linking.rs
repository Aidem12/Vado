//! Linking with another device, and pairing the two systems for Bluetooth. See "Pairing" in docs/protocol.md.
use crate::identity::Peer;
use crate::network::{self, discover, Search};
use crate::pairing;
use crate::service::{log, Role, Service};
use crate::tls::Link;
use crate::wire::*;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

const ANSWER: Duration = Duration::from_secs(110);
const OPENING: Duration = Duration::from_secs(180);     // to open the linking screen of the other device
const TRY: Duration = Duration::from_secs(6);           // for WiFi, when there is also Bluetooth
const AGAIN: Duration = Duration::from_millis(1500);
const STEP: Duration = Duration::from_millis(200);
const LISTEN: Duration = Duration::from_secs(20);       // what is sent over Bluetooth is only heard now and then
const PAIR: Duration = Duration::from_secs(120);
const BOND: Duration = Duration::from_secs(28);         // Windows gives up at 30

/// A device that is not linked yet, with the ways to it. Heard only over Bluetooth, `id` is just its first 8 bytes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Near {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub address: Option<String>,
    pub port: u16,
    pub bluetooth: Option<String>,
}

/// One entry for each device.
fn together(over_wifi: &[Near], over_bluetooth: &[Near], known: &HashSet<String>) -> Vec<Near> {
    let mut all = over_wifi.to_vec();
    all.sort_by(|one, other| (&one.name, &one.id).cmp(&(&other.name, &other.id)));
    for one in over_bluetooth {
        match all.iter_mut().find(|other| other.id.starts_with(&one.id)) {
            Some(other) => other.bluetooth = one.bluetooth.clone(),
            None => all.push(one.clone()),
        }
    }
    all.retain(|one| !known.iter().any(|id| id.starts_with(&one.id)));
    all
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "stage", rename_all = "lowercase")]
enum Stage {
    /// The one that is driven only waits for the other one, which searches.
    Show,
    Search { found: Vec<Near>, looking: bool },
    /// `closed`: the other device does not have its linking screen open.
    Wait { closed: bool },
    Code { code: String, name: String, kind: String },
    Done { name: String, kind: String },
    Failed { error: String },
}

#[derive(Default)]
struct Inside {
    /// None while the screen is closed.
    stage: Option<Stage>,
    answer: Option<bool>,
    /// The number of a device that is pairing with the system.
    bond: Option<String>,
    bond_answer: Option<bool>,
    /// Goes up with each device that the person picks.
    turn: u64,
}

#[derive(Default)]
pub struct Linking {
    inside: Mutex<Inside>,
    said: Condvar,
}

impl Linking {
    pub fn open(&self) -> bool {
        self.inside.lock().unwrap().stage.is_some()
    }

    pub fn state(&self) -> Value {
        let inside = self.inside.lock().unwrap();
        match (&inside.stage, &inside.bond) {
            (Some(_), Some(code)) => json!({ "stage": "bluetooth", "code": code }),
            (stage, _) => json!(stage),
        }
    }

    fn wait<'a>(&'a self, mut inside: MutexGuard<'a, Inside>, time: Duration, done: impl Fn(&Inside) -> bool) -> MutexGuard<'a, Inside> {
        let end = Instant::now() + time;
        while !done(&inside) && Instant::now() < end {
            inside = self.said.wait_timeout(inside, end.saturating_duration_since(Instant::now())).unwrap().0;
        }
        inside
    }

    /// Shows the six digits and waits for the person.
    fn confirm(&self, code: &str, peer: &Peer, gone: &mut dyn FnMut() -> bool) -> Result<bool> {
        let mut inside = self.inside.lock().unwrap();
        if !matches!(inside.stage, Some(Stage::Show | Stage::Search { .. } | Stage::Wait { .. })) {
            return fail("busy");
        }
        inside.answer = None;
        inside.stage = Some(Stage::Code { code: code.into(), name: peer.name.clone(), kind: peer.kind.clone() });
        let end = Instant::now() + ANSWER;
        while inside.answer.is_none() && Instant::now() < end {
            drop(inside);
            if gone() {
                return Ok(false);
            }
            inside = self.wait(self.inside.lock().unwrap(), STEP, |inside| inside.answer.is_some());
        }
        let accepted = inside.answer == Some(true) && inside.stage.is_some();
        if accepted {
            inside.stage = Some(Stage::Wait { closed: false });
        }
        Ok(accepted)
    }

    /// Shows the number of the system's pairing. Only with the screen open.
    pub fn bond(&self, number: String) -> bool {
        let mut inside = self.inside.lock().unwrap();
        if inside.stage.is_none() || inside.bond.is_some() {
            return false;
        }
        inside.bond = Some(number);
        inside.bond_answer = None;
        let mut inside = self.wait(inside, BOND, |inside| inside.bond_answer.is_some());
        inside.bond = None;
        inside.bond_answer == Some(true)
    }

    pub fn answer(&self, accepted: bool) {
        let mut inside = self.inside.lock().unwrap();
        if inside.bond.is_some() { inside.bond_answer = Some(accepted) } else { inside.answer = Some(accepted) }
        self.said.notify_all();
    }

    fn set(&self, stage: Stage) {
        let mut inside = self.inside.lock().unwrap();
        if inside.stage.is_some() {
            inside.stage = Some(stage);
        }
    }

    /// Says that the other device has to open its screen; false when this is no longer what the person waits for.
    fn closed(&self, turn: u64) -> bool {
        let mut inside = self.inside.lock().unwrap();
        let waits = inside.turn == turn && matches!(inside.stage, Some(Stage::Wait { .. }));
        if waits {
            inside.stage = Some(Stage::Wait { closed: true });
        }
        waits
    }

    fn close(&self) {
        let mut inside = self.inside.lock().unwrap();
        (inside.stage, inside.answer, inside.bond_answer) = (None, Some(false), Some(false));
        self.said.notify_all();
    }
}

impl Service {
    pub fn start_linking(self: &Arc<Self>) {
        self.linking.inside.lock().unwrap().stage = Some(if self.role == Role::Obeys { Stage::Show } else { Stage::Search { found: vec![], looking: false } });
        let this = self.clone();
        thread::spawn(move || {
            this.bluetooth.show(&this);
            if !this.linking.open() {               // closed in the meantime
                this.bluetooth.hide();
            }
        });
        self.search();
    }

    pub fn search(self: &Arc<Self>) {
        match &mut self.linking.inside.lock().unwrap().stage {
            Some(Stage::Search { looking, .. }) if !*looking => *looking = true,
            _ => return,
        }
        let this = self.clone();
        thread::spawn(move || {
            let mut known = this.peers.ids();
            known.insert(this.me.id.clone());
            let lists = Mutex::new((vec![], vec![]));
            let show = |looking: bool| {
                let lists = lists.lock().unwrap();
                let mut inside = this.linking.inside.lock().unwrap();
                if matches!(inside.stage, Some(Stage::Search { .. })) {
                    inside.stage = Some(Stage::Search { found: together(&lists.0, &lists.1, &known), looking });
                }
            };
            let going = || matches!(this.linking.inside.lock().unwrap().stage, Some(Stage::Search { .. }));
            thread::scope(|scope| {
                scope.spawn(|| {
                    this.bluetooth.nearby(LISTEN, &going, |found| {
                        lists.lock().unwrap().1 = found;
                        show(true);
                    });
                });
                // More than once: at times WiFi only lets something through now and then.
                let end = Instant::now() + if this.everybody { LISTEN } else { Duration::ZERO };
                loop {
                    let found = discover(Search { time: Duration::from_millis(1500), addresses: vec![], everybody: this.everybody, port: this.port, wanted: &HashSet::new(), times: 3 });
                    for (id, info) in found {
                        let near = Near { id, name: info.name, kind: info.kind, address: Some(info.address), port: info.port, bluetooth: None };
                        let all = &mut lists.lock().unwrap().0;
                        all.retain(|other: &Near| other.id != near.id);
                        all.push(near);
                    }
                    show(true);
                    if Instant::now() > end || !going() {
                        break;
                    }
                    thread::sleep(AGAIN);
                }
            });
            show(false);
        });
    }

    /// Starts with one of those that were found.
    pub fn pick(self: &Arc<Self>, id: &str) -> Result<()> {
        let found = match &self.linking.inside.lock().unwrap().stage {
            Some(Stage::Search { found, .. }) => found.iter().find(|one| one.id == id).cloned(),
            _ => None,
        };
        found.map_or(fail("not_found"), |found| self.link_with(found))
    }

    /// Starts with the device at an address that the person typed.
    pub fn pair_with(self: &Arc<Self>, address: String, port: u16) -> Result<()> {
        if address.parse::<std::net::Ipv4Addr>().is_err() || port == 0 {
            return fail("not_found");
        }
        self.link_with(Near { id: String::new(), name: String::new(), kind: String::new(), address: Some(address), port, bluetooth: None })
    }

    /// WiFi first, and Bluetooth when it is silent.
    fn ask_over(self: &Arc<Self>, near: &Near) -> Result<(Peer, bool)> {
        let shown = std::cell::Cell::new(false);
        let confirm = |code: &str, peer: &Peer, gone: &mut dyn FnMut() -> bool| {
            let accepted = self.linking.confirm(code, peer, gone)?;
            shown.set(true);
            Ok(accepted)
        };
        if let Some(address) = &near.address {
            let result = network::open(address, near.port).and_then(|sock| Link::to_pair(sock, if near.bluetooth.is_some() { TRY } else { PAIR })).map_err(Error::Net)
                .and_then(|mut link| { link.patience(PAIR)?; pairing::ask(&mut link, &self.me, &confirm) });
            // Once the digits have been on the screen it was there: that is a cut, not a silent WiFi.
            match result {
                Err(Error::Net(error)) if near.bluetooth.is_some() && !shown.get() => log(format_args!("linking over WiFi: {error}")),
                result => return Ok((result?, true)),
            }
        }
        let Some(address) = &near.bluetooth else { return fail("unreachable") };
        self.bluetooth.bond(address).map_err(|error| { log(format_args!("Bluetooth, pairing: {error}")); Error::Said("not_bonded".into()) })?;
        let mut link = Link::to_pair(self.bluetooth.open_new(address)?, PAIR)?;
        let peer = pairing::ask(&mut link, &self.me, &confirm)?;
        thread::sleep(Duration::from_secs(1));          // closing at once can lose the last answer, which is on its way
        Ok((peer, false))
    }

    fn link_with(self: &Arc<Self>, near: Near) -> Result<()> {
        let turn = {
            let mut inside = self.linking.inside.lock().unwrap();
            if !matches!(inside.stage, Some(Stage::Search { .. })) {
                return fail("busy");
            }
            inside.stage = Some(Stage::Wait { closed: false });
            inside.turn += 1;
            inside.turn
        };
        let this = self.clone();
        thread::spawn(move || {
            let end = Instant::now() + OPENING;
            let result = loop {
                let result = this.ask_over(&near);
                if Instant::now() > end || !matches!(&result, Err(Error::Said(code)) if code == "pair_closed") {
                    break result;
                }
                if !this.linking.closed(turn) {
                    return;             // the person left, or the other device started by itself
                }
                thread::sleep(AGAIN);
                if !this.linking.closed(turn) {
                    return;             // or did it now: another try would show its code there for nothing
                }
            };
            if let Err(error) = &result {
                log(format_args!("linking: {error}"));
            }
            match result {
                Ok((peer, true)) => this.linked(peer, near.address, None),
                Ok((peer, false)) => this.linked(peer, None, near.bluetooth.as_deref()),
                Err(Error::Said(code)) if code == "busy" => {}       // the other device was first and its code is on the screen
                Err(Error::Said(code)) => this.not_linked(&code),
                Err(_) => this.not_linked("unreachable"),
            }
        });
        Ok(())
    }

    /// Somebody else started.
    pub(crate) fn answer_link(&self, mut link: Link, address: Option<String>, bluetooth: Option<&str>) -> Result<()> {
        link.patience(PAIR)?;
        let shown = std::cell::Cell::new(false);
        let result = pairing::answer(&mut link, &self.me, &|code, peer, gone| {
            let accepted = self.linking.confirm(code, peer, gone)?;       // "busy" when there is another code on the screen
            shown.set(true);
            Ok(accepted)
        });
        match result {
            Ok(peer) => {
                self.linked(peer, address, bluetooth);
                link.finish();
            }
            // Anything else that connects must not end the linking.
            Err(error) if shown.get() || error.code() == "version" => self.not_linked(error.code()),
            Err(_) => {}
        }
        Ok(())
    }

    fn linked(&self, mut peer: Peer, address: Option<String>, bluetooth: Option<&str>) {
        peer.last = Some(if address.is_some() { "wifi" } else { "bluetooth" }.into());
        peer.addresses.extend(address);
        peer.bluetooth = bluetooth.map(String::from).or(peer.bluetooth);
        self.linking.set(Stage::Done { name: peer.name.clone(), kind: peer.kind.clone() });
        self.peers.add(peer);               // the other system can still pair with this one: Bluetooth stays shown
    }

    fn not_linked(&self, error: &str) {
        self.linking.set(Stage::Failed { error: error.into() });
        self.bluetooth.hide();
    }

    pub fn answer_linking(&self, accepted: bool) {
        self.linking.answer(accepted);
    }

    /// Pairs the two systems from here, with a device that shows its linking screen.
    pub fn prepare(self: &Arc<Self>, id: &str) -> Result<()> {
        let Some(peer) = self.peers.get(id) else { return fail("not_paired") };
        let Some(address) = peer.bluetooth else { return fail("no_address") };
        self.linking.inside.lock().unwrap().stage = Some(Stage::Wait { closed: false });
        let this = self.clone();
        thread::spawn(move || {
            this.bluetooth.show(&this);
            match this.bluetooth.bond(&address) {
                Ok(()) => this.linking.set(Stage::Done { name: peer.name, kind: peer.kind }),
                Err(error) => {
                    log(format_args!("Bluetooth, pairing: {error}"));
                    this.linking.set(Stage::Failed { error: "not_bonded".into() });
                }
            }
            this.bluetooth.hide();
        });
        Ok(())
    }

    pub fn stop_linking(&self) {
        self.linking.close();
        self.bluetooth.hide();
    }
}
