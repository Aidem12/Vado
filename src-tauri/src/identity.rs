//! This device's certificate and the paired devices.
use crate::wire::{hex, random, sha256};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const KINDS: [&str; 3] = ["windows", "deck", "linux"];

/// The id of a device: the hash of its certificate.
pub fn fingerprint(der: &[u8]) -> String {
    hex(&sha256(&[der]))
}

fn encode(kind: &str, der: &[u8]) -> String {
    pem::encode_config(&pem::Pem::new(kind, der), pem::EncodeConfig::new().set_line_ending(pem::LineEnding::LF))
}

pub fn to_pem(der: &[u8]) -> String {
    encode("CERTIFICATE", der)
}

pub fn from_pem(text: &str) -> Option<Vec<u8>> {
    pem::parse(text).ok().filter(|item| item.tag() == "CERTIFICATE").map(|item| item.into_contents())
}

/// Never leaves half a file.
pub fn write_whole(path: &Path, data: &str) -> io::Result<()> {
    let partial = path.with_extension("new");
    fs::write(&partial, data)?;
    fs::rename(partial, path)
}

pub struct Identity {
    pub name: String,
    pub kind: &'static str,
    pub der: Vec<u8>,
    pub pem: String,
    pub id: String,
    key: Vec<u8>,
    /// This device's Bluetooth address, when known.
    pub bluetooth: Mutex<Option<String>>,
}

impl Identity {
    pub fn load(folder: &Path, name: &str, kind: &'static str) -> io::Result<Identity> {
        fs::create_dir_all(folder)?;
        crate::system::keep_private(folder)?;
        let (cert_path, key_path) = (folder.join("device.crt"), folder.join("device.key"));
        let read = || -> Option<(Vec<u8>, Vec<u8>)> {
            let key = pem::parse(fs::read_to_string(&key_path).ok()?).ok()?;
            Some((from_pem(&fs::read_to_string(&cert_path).ok()?)?, key.into_contents()))
        };
        if !cert_path.exists() || !key_path.exists() {
            let (cert, key) = Self::create().map_err(io::Error::other)?;
            write_whole(&key_path, &key)?;
            write_whole(&cert_path, &cert)?;
        }
        // A file that cannot be read is not replaced: the other devices know this certificate.
        let (der, key) = read().ok_or_else(|| io::Error::other("the certificate cannot be read"))?;
        Ok(Identity { name: name.into(), kind, pem: to_pem(&der), id: fingerprint(&der), der, key, bluetooth: Mutex::new(None) })
    }

    fn create() -> Result<(String, String), rcgen::Error> {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
        let mut params = rcgen::CertificateParams::new(vec![])?;
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, format!("vado-{}", hex(&random::<8>())));
        params.not_before = rcgen::date_time_ymd(2026, 1, 1);
        params.not_after = rcgen::date_time_ymd(2056, 1, 1);
        Ok((to_pem(params.self_signed(&key)?.der()), encode("PRIVATE KEY", &key.serialize_der())))
    }

    pub fn key(&self) -> PrivateKeyDer<'static> {
        PrivatePkcs8KeyDer::from(self.key.clone()).into()
    }
}

fn automatic() -> String {
    "auto".into()
}

/// A paired device. `last` is how they talked the last time, "wifi" or "bluetooth"; `use` is the only way that may be
/// used with it, or "auto".
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub bluetooth: Option<String>,
    #[serde(default)]
    pub addresses: Vec<String>,
    pub last: Option<String>,
    #[serde(rename = "use", default = "automatic")]
    pub way: String,
}

/// The paired devices, kept in a file.
pub struct Peers {
    path: PathBuf,
    items: Mutex<Vec<Peer>>,
}

impl Peers {
    pub fn load(path: PathBuf) -> Peers {
        let items = fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        Peers { path, items: Mutex::new(items) }
    }

    /// Saves only when something changed.
    fn edit<T>(&self, change: impl FnOnce(&mut Vec<Peer>) -> T) -> T {
        let mut items = self.items.lock().unwrap();
        let before = serde_json::to_string_pretty(&*items).unwrap();
        let result = change(&mut items);
        let now = serde_json::to_string_pretty(&*items).unwrap();
        if now != before {
            let _ = write_whole(&self.path, &now);
        }
        result
    }

    fn edit_one<T>(&self, id: &str, change: impl FnOnce(&mut Peer) -> T) -> Option<T> {
        self.edit(|items| items.iter_mut().find(|peer| peer.id == id).map(change))
    }

    pub fn all(&self) -> Vec<Peer> {
        self.items.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<Peer> {
        self.items.lock().unwrap().iter().find(|peer| peer.id == id).cloned()
    }

    pub fn ids(&self) -> HashSet<String> {
        self.items.lock().unwrap().iter().map(|peer| peer.id.clone()).collect()
    }

    /// Linked again, it starts over.
    pub fn add(&self, peer: Peer) {
        self.edit(|items| {
            items.retain(|old| old.id != peer.id);
            items.push(peer);
        })
    }

    pub fn remove(&self, id: &str) {
        self.edit(|items| items.retain(|peer| peer.id != id))
    }

    /// Keeps the last addresses that worked, the newest first.
    pub fn worked_at(&self, id: &str, address: &str) {
        self.edit_one(id, |peer| {
            peer.last = Some("wifi".into());
            peer.addresses.retain(|old| old != address);
            peer.addresses.insert(0, address.into());
            peer.addresses.truncate(4);
        });
    }

    pub fn bluetooth_at(&self, id: &str, address: &str) {
        self.edit_one(id, |peer| {
            peer.last = Some("bluetooth".into());
            peer.bluetooth = Some(address.into());
        });
    }

    /// What the person chose here.
    pub fn choose(&self, id: &str, way: &str) {
        self.edit_one(id, |peer| peer.way = way.into());
    }
}
