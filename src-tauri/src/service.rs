//! Everything the window does, without the window: who is linked, the connection that stays open and the state it shows.
use crate::bluetooth::Bluetooth;
use crate::clipboard::{Board, Clipboard};
use crate::border::{Desk, Edge, Side};
use crate::files::{Carrier, Moving, Porter, Tell};
use crate::identity::{fingerprint, write_whole, Identity, Peer, Peers};
use crate::linking::Linking;
use crate::network;
use crate::session::{self, Hands, Pace};
use crate::tls::Link;
use crate::wire::*;
use serde_json::{json, Value};
use std::io;
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MAX_CONNECTIONS: usize = 8;
const AGAIN: Duration = Duration::from_secs(1);
const BLUETOOTH_AGAIN: Duration = Duration::from_secs(8);       // calling keeps the radio busy, and that makes WiFi worse
const BETTER: Duration = Duration::from_secs(20);               // how often WiFi is tried while Bluetooth is used
const USES: [&str; 3] = ["auto", "wifi", "bluetooth"];

/// The computer with the mouse and the keyboard drives; the other one obeys, and is the only one that listens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role { Drives, Obeys }

pub type MakeBoard = Box<dyn FnOnce() -> std::result::Result<Box<dyn Board>, String> + Send>;
type MakeHands = Box<dyn Fn() -> io::Result<Box<dyn Hands>> + Send + Sync>;

pub struct Settings {
    pub name: String,
    pub kind: &'static str,
    pub role: Role,
    /// For the certificate and the lists.
    pub folder: PathBuf,
    pub port: u16,
    /// The only address to listen on, for the tests: then without looking around. None for all.
    pub host: Option<&'static str>,
    pub bluetooth: bool,
    /// What moves the mouse of this computer, and the size of its desktop. Only for the one that obeys.
    pub hands: MakeHands,
    pub size: Box<dyn Fn() -> (u16, u16) + Send + Sync>,
    pub board: MakeBoard,
    /// Tells the person about files that take long: "coming", "ready", "failed", or why they cannot go.
    pub tell: Tell,
}

/// The connection that is open.
#[derive(Clone)]
struct Session {
    peer: String,
    way: &'static str,
    /// How long an answer takes.
    took: Option<Duration>,
    /// Whether the cursor of the other computer is here.
    here: bool,
    sock: Arc<TcpStream>,
}

pub struct Service {
    pub me: Identity,
    pub peers: Peers,
    pub role: Role,
    pub desk: Arc<Desk>,
    pub bluetooth: Bluetooth,
    pub(crate) linking: Linking,
    pub port: u16,
    pub(crate) everybody: bool,
    host: &'static str,
    options_path: PathBuf,
    wifi_error: Mutex<Option<String>>,
    session: Mutex<Option<Session>>,
    /// Why there is no connection.
    trouble: Mutex<Option<String>>,
    turn: Mutex<()>,
    hands: MakeHands,
    size: Box<dyn Fn() -> (u16, u16) + Send + Sync>,
    /// What `size` said the last time. It asks the window system, and the connection must never wait for that.
    known: Mutex<(u16, u16)>,
    connections: AtomicUsize,
    pub(crate) board: Clipboard,
    pub(crate) moving: Moving,
}

/// Counts a connection until it ends.
struct Slot<'a>(&'a AtomicUsize);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// A new file each time Vado starts, next to the lists. The one before stays.
pub fn start_log(folder: &std::path::Path) {
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::rename(folder.join("vado.log"), folder.join("vado.old.log"));
    *LOG.lock().unwrap() = std::fs::File::create(folder.join("vado.log")).ok();
}

pub fn log(text: impl std::fmt::Display) {
    use std::io::Write;
    eprintln!("vado: {text}");
    if let Some(file) = &mut *LOG.lock().unwrap() {
        let _ = writeln!(file, "{} {text}", crate::system::clock());
    }
}

fn pace_of(way: &str) -> Pace {
    if way == "bluetooth" { session::BLUETOOTH } else { session::WIFI }
}

impl Service {
    pub fn new(settings: Settings) -> io::Result<Arc<Service>> {
        let me = Identity::load(&settings.folder, &settings.name, settings.kind)?;
        let options_path = settings.folder.join("options.json");
        let options: Value = std::fs::read_to_string(&options_path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let desk = Desk::default();
        if let Some(side) = options["side"].as_str().and_then(Side::from) {
            desk.set_side(side);
        }
        if let Some(edge) = options["edge"].as_str().and_then(Edge::from) {
            desk.set_edge(edge);
        }
        desk.share(options["clipboard"].as_bool().unwrap_or(true));
        if let Some(speed) = options["speed"].as_u64() {
            desk.set_speed(speed as u32);
        }
        Ok(Arc::new(Service {
            peers: Peers::load(settings.folder.join("peers.json")), me, role: settings.role, desk: Arc::new(desk), bluetooth: Bluetooth::new(settings.bluetooth), linking: Linking::default(),
            port: settings.port, everybody: settings.host.is_none(), host: settings.host.unwrap_or("0.0.0.0"), options_path, wifi_error: Mutex::default(), session: Mutex::default(), trouble: Mutex::default(),
            turn: Mutex::default(), hands: settings.hands, size: settings.size, known: Mutex::new((0, 0)), connections: AtomicUsize::default(), board: Clipboard::new(settings.board),
            moving: Moving::new(settings.folder.join("files"), settings.tell),
        }))
    }

    pub fn start(self: &Arc<Self>) {
        if self.bluetooth.enabled {
            crate::bluetooth::start(self);
        }
        let this = self.clone();
        if self.role == Role::Drives {
            thread::spawn(move || this.keep_driving());
            return;
        }
        let that = self.clone();
        thread::spawn(move || loop {
            let began = Instant::now();
            let size = (that.size)();
            if began.elapsed() > Duration::from_secs(1) {
                log(format_args!("the desktop took {:.1} s to answer", began.elapsed().as_secs_f64()));
            }
            *that.known.lock().unwrap() = size;
            thread::sleep(Duration::from_secs(2));
        });
        match TcpListener::bind((self.host, self.port)).and_then(|tcp| Ok((tcp, UdpSocket::bind((self.host, self.port))?))) {
            Ok((tcp, udp)) => {
                let that = self.clone();
                thread::spawn(move || this.accept(tcp));
                thread::spawn(move || that.answer(udp));
            }
            Err(error) => {
                log(format_args!("server: {error}"));
                *self.wifi_error.lock().unwrap() = Some(error.to_string());
            }
        }
    }

    // The one that obeys

    fn accept(self: Arc<Self>, tcp: TcpListener) {
        loop {
            let Ok((sock, from)) = tcp.accept() else {
                thread::sleep(Duration::from_millis(200));
                continue;
            };
            let _ = sock.set_nodelay(true);
            self.serve(sock, Some(from.ip()), None);
        }
    }

    /// Takes a connection, on its own thread.
    pub(crate) fn serve(self: &Arc<Self>, sock: TcpStream, address: Option<IpAddr>, bluetooth: Option<String>) {
        if self.connections.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            drop(Slot(&self.connections));
            return;
        }
        let this = self.clone();
        thread::spawn(move || {
            let _slot = Slot(&this.connections);
            // The other side sees the connection close.
            if let Err(error) = this.handle(sock, address.map(|ip| ip.to_string()), bluetooth.as_deref()) {
                if !matches!(&error, Error::Net(error) if error.kind() == io::ErrorKind::UnexpectedEof) {
                    log(format_args!("a connection ended: {error}"));
                }
            }
        });
    }

    fn handle(self: &Arc<Self>, sock: TcpStream, address: Option<String>, bluetooth: Option<&str>) -> Result<()> {
        let mut link = Link::answer(sock, &self.me, self.peers.ids(), network::IDLE)?;
        if let Some(der) = link.certificate() {
            let peer = fingerprint(&der);
            if self.peers.get(&peer).is_none() {
                return Ok(());
            }
            if let Some(address) = &address {
                self.peers.worked_at(&peer, address);
            }
            if let Some(address) = bluetooth {
                self.peers.bluetooth_at(&peer, address);
            }
            let request = read_message(&mut link, &["drive", "files", "want"])?;
            if request["type"] == "drive" {
                return self.obey(link, request, &peer, if bluetooth.is_some() { "bluetooth" } else { "wifi" });
            }
            // Files only go while it drives this one.
            return if self.session.lock().unwrap().as_ref().is_some_and(|session| session.peer == peer) { self.answer_files(link, request) } else { Ok(()) };
        }
        if self.linking.open() {
            return self.answer_link(link, address, bluetooth);
        }
        read_message(&mut link, &["pair"])?;
        send_message(&mut link, "reject", json!({ "reason": "pair_closed" }))?;
        link.finish();
        Ok(())
    }

    fn obey(self: &Arc<Self>, mut link: Link, request: Value, peer: &str, way: &'static str) -> Result<()> {
        let refuse = |mut link: Link, reason: &str| {
            send_message(&mut link, "reject", json!({ "reason": reason }))?;
            link.finish();
            Ok(())
        };
        if request["protocol"] != json!(PROTOCOL) {
            return refuse(link, "version");
        }
        // The same computer comes back before this one knows that its old connection was lost, or changes to another way.
        let old = self.session.lock().unwrap().clone();
        match old {
            Some(old) if old.peer != peer => return refuse(link, "busy"),
            Some(old) => crate::system::cut(&old.sock),
            None => {}
        }
        let asked = Instant::now();
        let _turn = self.turn.lock().unwrap();
        if asked.elapsed() > Duration::from_secs(1) {
            log(format_args!("the connection before took {:.1} s to end", asked.elapsed().as_secs_f64()));
        }
        while *self.known.lock().unwrap() == (0, 0) && asked.elapsed() < Duration::from_secs(4) {
            thread::sleep(Duration::from_millis(20));           // only just after starting
        }
        let mut hands = match (self.hands)() {
            Ok(hands) => hands,
            Err(error) => {
                log(format_args!("the virtual keyboard and mouse: {error}"));
                return refuse(link, "no_hands");
            }
        };
        self.opened(peer, way, link.socket());
        let porter = Porter { service: self.clone(), peer: peer.into() };
        let carrier = (way == "wifi" && request["files"] == json!(true)).then_some(&porter as &dyn Carrier);
        let result = session::obey(&mut link, &mut *hands, pace_of(way), (request["clipboard"] == json!(session::CLIPBOARD)).then_some(&self.board), carrier, || *self.known.lock().unwrap(), |here| self.change(|session| session.here = here));
        self.closed(&result);
        result
    }

    fn answer(self: Arc<Self>, udp: UdpSocket) {
        let mut data = [0; 512];
        loop {
            let Ok((size, from)) = udp.recv_from(&mut data) else { continue };
            if network::question(&data[..size]).is_some() {
                let about = json!({ "vado": 1, "name": self.me.name, "kind": self.me.kind, "port": self.port, "id": self.me.id });
                let _ = udp.send_to(about.to_string().as_bytes(), from);
            }
        }
    }

    // The one that drives

    /// Always tries to have a connection with the last computer that was linked.
    fn keep_driving(self: Arc<Self>) {
        let mut called = None;
        let mut said = String::new();
        loop {
            if let Some(peer) = self.peers.all().pop() {
                if let Err(error) = self.drive_once(&peer, &mut called) {
                    let code = match &error { Error::Said(code) => code.clone(), Error::Net(_) => "unreachable".to_string() };
                    *self.trouble.lock().unwrap() = Some(code);
                    let text = error.to_string();
                    if said != text {
                        log(format_args!("not connected: {text}"));
                        said = text;
                    }
                }
            }
            thread::sleep(AGAIN);
        }
    }

    fn reach(&self, peer: &Peer, called: &mut Option<Instant>) -> Result<(Link, &'static str)> {
        let mut result = fail("unreachable");
        if peer.way != "bluetooth" {
            result = network::connect(&self.me, &self.peers, &peer.id, self.port, self.everybody).map(|link| (link, "wifi"));
        }
        let may = peer.way == "bluetooth" || (peer.way == "auto" && called.is_none_or(|when: Instant| when.elapsed() > BLUETOOTH_AGAIN));
        if result.is_err() && may && self.bluetooth.usable() {
            let over = self.bluetooth.connect(self, &peer.id).map(|link| (link, "bluetooth"));
            *called = Some(Instant::now());
            // Without Bluetooth prepared, what matters is that the network does not answer.
            if over.is_ok() || peer.way == "bluetooth" {
                return over;
            }
        }
        result
    }

    fn drive_once(self: &Arc<Self>, peer: &Peer, called: &mut Option<Instant>) -> Result<()> {
        let (mut link, way) = self.reach(peer, called)?;
        let (clipboard, files) = session::begin(&mut link, &self.desk, way == "wifi")?;
        let porter = Porter { service: self.clone(), peer: peer.id.clone() };
        let better = Arc::new(AtomicBool::new(false));
        let tried = Mutex::new(Instant::now());
        let trying = Arc::new(AtomicBool::new(false));
        let over = || {
            let Some(now) = self.peers.get(&peer.id) else { return true };
            if now.way != peer.way || self.peers.all().last().is_some_and(|last| last.id != peer.id) {
                return true;
            }
            if way == "bluetooth" && peer.way == "auto" {
                if better.load(Ordering::SeqCst) {
                    return !self.desk.away();           // not in the middle of something
                }
                let mut tried = tried.lock().unwrap();
                if tried.elapsed() > BETTER && !trying.swap(true, Ordering::SeqCst) {
                    *tried = Instant::now();
                    let (this, better, trying, id) = (self.clone(), better.clone(), trying.clone(), peer.id.clone());
                    thread::spawn(move || {
                        better.store(network::connect(&this.me, &this.peers, &id, this.port, this.everybody).is_ok(), Ordering::SeqCst);
                        trying.store(false, Ordering::SeqCst);
                    });
                }
            }
            false
        };
        self.opened(&peer.id, way, link.socket());
        let result = session::drive(&mut link, &self.desk, pace_of(way), clipboard.then_some(&self.board), files.then_some(&porter as &dyn Carrier), over, |took| self.change(|session| session.took = Some(took)));
        self.closed(&result);
        result
    }

    // The connection

    fn opened(&self, peer: &str, way: &'static str, sock: Arc<TcpStream>) {
        *self.session.lock().unwrap() = Some(Session { peer: peer.into(), way, took: None, here: false, sock });
        *self.trouble.lock().unwrap() = None;
        log(format_args!("connected over {way}"));
    }

    fn change(&self, work: impl FnOnce(&mut Session)) {
        if let Some(session) = &mut *self.session.lock().unwrap() {
            work(session);
        }
    }

    fn closed(&self, result: &Result<()>) {
        *self.session.lock().unwrap() = None;
        log(match result { Ok(()) => "disconnected".into(), Err(error) => format!("disconnected: {error}") });
    }

    // What the window shows and changes

    pub fn state(&self) -> Value {
        let bonded = self.bluetooth.paired();
        let peers: Vec<_> = self.peers.all().iter().map(|peer| json!({
            "id": peer.id, "name": peer.name, "kind": peer.kind, "use": peer.way, "bonded": peer.bluetooth.as_ref().is_some_and(|address| bonded.contains(address)), "bluetooth": peer.bluetooth.is_some(),
        })).collect();
        let session = self.session.lock().unwrap().as_ref().map(|session| json!({
            "peer": session.peer, "way": session.way, "took": session.took.map(|took| (took.as_secs_f64() * 1000.0).round()), "here": if self.role == Role::Drives { self.desk.away() } else { session.here },
        }));
        json!({
            "role": if self.role == Role::Drives { "drives" } else { "obeys" }, "name": self.me.name, "address": if self.everybody { network::own_address() } else { Some(self.host.into()) },
            "wifi_error": *self.wifi_error.lock().unwrap(), "bluetooth": self.bluetooth.state(), "peers": peers, "session": session, "trouble": *self.trouble.lock().unwrap(),
            "side": self.desk.side().name(), "edge": self.desk.edge().name(), "clipboard": self.desk.sharing(), "speed": self.desk.speed(), "paused": self.desk.paused(), "linking": self.linking.state(), "files": self.moving.state(),
        })
    }

    fn save(&self) -> Result<()> {
        Ok(write_whole(&self.options_path, &json!({ "side": self.desk.side().name(), "edge": self.desk.edge().name(), "clipboard": self.desk.sharing(), "speed": self.desk.speed() }).to_string())?)
    }

    pub fn place(&self, side: &str) -> Result<()> {
        let Some(side) = Side::from(side) else { return fail("not_found") };
        if !self.desk.away() {
            self.desk.set_side(side);
        }
        self.save()
    }

    pub fn set_edge(&self, edge: &str) -> Result<()> {
        let Some(edge) = Edge::from(edge) else { return fail("not_found") };
        self.desk.set_edge(edge);
        self.save()
    }

    pub fn share(&self, on: bool) -> Result<()> {
        self.desk.share(on);
        if !on {
            self.moving.stop(false);
        }
        self.save()
    }

    pub fn set_speed(&self, speed: u32) -> Result<()> {
        self.desk.set_speed(speed);
        self.save()
    }

    pub fn choose(&self, id: &str, way: &str) -> Result<()> {
        if !USES.contains(&way) {
            return fail("not_found");
        }
        self.peers.choose(id, way);
        Ok(())
    }

    pub fn forget(&self, id: &str) {
        self.peers.remove(id);
        if let Some(session) = self.session.lock().unwrap().as_ref().filter(|session| session.peer == id) {
            crate::system::cut(&session.sock);
            self.moving.stop(false);
        }
    }
}
