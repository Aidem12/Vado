//! WiFi: finding devices and connecting to them. See "Finding a device" in docs/protocol.md.
use crate::identity::{Identity, Peers, KINDS};
use crate::system::adapters;
use crate::tls::Link;
use crate::wire::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47331;
pub const IDLE: Duration = Duration::from_secs(5);           // for the other side to answer, while connecting
const CONNECT: Duration = Duration::from_secs(2);

/// One of this computer's networks.
#[derive(Clone, Debug)]
pub struct Adapter {
    pub address: Ipv4Addr,
    pub everybody: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
}

/// This device's address in the network, to type it on the other one. The network with a router is the one of the house;
/// virtual machines have others.
pub fn own_address() -> Option<String> {
    let all = adapters();
    let used = UdpSocket::bind("0.0.0.0:0").and_then(|udp| {
        udp.connect("192.0.2.1:9")?;       // sends nothing
        udp.local_addr()
    }).ok().map(|address| address.ip());
    all.iter().find(|adapter| Some(IpAddr::V4(adapter.address)) == used).or_else(|| all.iter().find(|adapter| adapter.gateway.is_some()))
        .or_else(|| all.iter().find(|adapter| !adapter.address.is_link_local())).map(|adapter| adapter.address.to_string())
}

/// A device that answers now. Only a hint; TLS proves who it is.
#[derive(Clone, Debug)]
pub struct Found {
    pub name: String,
    pub kind: String,
    pub address: String,
    pub port: u16,
    }

pub struct Search<'a> {
    pub time: Duration,
    /// Addresses that are asked one by one.
    pub addresses: Vec<String>,
    /// Everybody in the networks of this computer too.
    pub everybody: bool,
    pub port: u16,
    /// It ends early when all of these have answered.
    pub wanted: &'a HashSet<String>,
    /// One packet is easily lost.
    pub times: u32,
}

pub fn question(data: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(data).ok().filter(|question| question["vado"] == json!(1) && question["ask"] == json!(true))
}

pub fn discover(search: Search) -> HashMap<String, Found> {
    let mut found = HashMap::new();
    let Ok(udp) = UdpSocket::bind(if search.everybody { "0.0.0.0:0" } else { "127.0.0.1:0" }) else { return found };
    let _ = udp.set_broadcast(true);
    let asking = json!({ "vado": 1, "ask": true }).to_string();
    let (began, mut asked) = (Instant::now(), 0);
    let pause = search.time / (search.times + 1);
    while search.wanted.is_empty() || !search.wanted.iter().all(|id| found.contains_key(id)) {
        let past = began.elapsed();
        if past >= search.time {
            break;
        }
        if asked < search.times && past >= pause * asked {
            asked += 1;
            for address in &search.addresses {
                let _ = udp.send_to(asking.as_bytes(), (address.as_str(), search.port));
            }
            if search.everybody {
                // 255.255.255.255 only goes out through one of the networks.
                for address in adapters().iter().map(|adapter| adapter.everybody).chain([Ipv4Addr::BROADCAST]).collect::<HashSet<_>>() {
                    let _ = udp.send_to(asking.as_bytes(), (address, search.port));
                }
            }
        }
        let next = if asked < search.times { pause * asked } else { search.time };
        let _ = udp.set_read_timeout(Some(next.saturating_sub(began.elapsed()).max(Duration::from_millis(10))));
        let mut data = [0; 2048];
        // Windows also reports here that nobody listens at some address: that is no reason to stop.
        let Ok((size, from)) = udp.recv_from(&mut data) else { continue };
        let Ok(info) = serde_json::from_slice::<Value>(&data[..size]) else { continue };
        let (Some(id), Some(kind), Some(port)) = (info["id"].as_str(), info["kind"].as_str(), info["port"].as_u64()) else { continue };
        if info["vado"] == json!(1) && KINDS.contains(&kind) && id.len() == 64 && (1..65536).contains(&port) {
            let name = text(&info, "name").unwrap_or_default();
            found.insert(id.to_string(), Found { name, kind: kind.into(), address: from.ip().to_string(), port: port as u16 });
        }
    }
    found
}

pub fn open(address: &str, port: u16) -> io::Result<TcpStream> {
    let ip: IpAddr = address.parse().map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let sock = TcpStream::connect_timeout(&SocketAddr::new(ip, port), CONNECT)?;
    sock.set_nodelay(true)?;
    Ok(sock)
}

/// To a paired device over WiFi: where it was the last time first, then wherever it answers.
pub fn connect(me: &Identity, peers: &Peers, id: &str, port: u16, everybody: bool) -> Result<Link> {
    let Some(peer) = peers.get(id) else { return fail("not_paired") };
    let mut tried = HashSet::new();
    let mut last = io::Error::from(io::ErrorKind::HostUnreachable);
    let mut attempt = |address: String, port: u16| -> Option<Link> {
        if !tried.insert((address.clone(), port)) {
            return None;
        }
        match open(&address, port).and_then(|sock| Link::to(sock, me, id, IDLE)) {
            Ok(link) => {
                peers.worked_at(id, &address);
                Some(link)
            }
            Err(error) => {
                last = error;
                None
            }
        }
    };
    for address in peer.addresses {
        if let Some(link) = attempt(address, port) {
            return Ok(link);
        }
    }
    if everybody {
        let wanted = HashSet::from([id.to_string()]);
        let found = discover(Search { time: Duration::from_secs(1), addresses: vec![], everybody, port, wanted: &wanted, times: 2 });
        if let Some(link) = found.get(id).and_then(|info| attempt(info.address.clone(), info.port)) {
            return Ok(link);
        }
    }
    Err(last.into())
}
