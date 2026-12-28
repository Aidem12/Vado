//! Pairing: both screens show the same six digits, and both people say yes.
use crate::identity::{fingerprint, from_pem, Identity, Peer, KINDS};
use crate::tls::Link;
use crate::wire::*;
use serde_json::{json, Value};

/// Shows the digits and returns the answer; an error when there is another code on the screen. The last one says whether
/// the other side said no or left: then there is nothing to answer.
pub type Confirm<'a> = &'a dyn Fn(&str, &Peer, &mut dyn FnMut() -> bool) -> Result<bool>;

pub fn code_of(der_a: &[u8], der_b: &[u8], nonce_a: &[u8], nonce_b: &[u8]) -> String {
    let digest = sha256(&[b"vado-pair-1", der_a, der_b, nonce_a, nonce_b]);
    let number = digest.iter().fold(0u64, |rest, &byte| (rest * 256 + byte as u64) % 1_000_000);
    format!("{number:06}")
}

fn nonce(message: &Value) -> Result<Vec<u8>> {
    match message["nonce"].as_str().and_then(unhex) {
        Some(nonce) if nonce.len() == 32 => Ok(nonce),
        _ => fail("protocol"),
    }
}

fn who(message: &Value, der: &[u8]) -> Result<Peer> {
    let Some(kind) = message["kind"].as_str().filter(|kind| KINDS.contains(kind)) else { return fail("protocol") };
    let name = text(message, "name")?;
    Ok(Peer {
        id: fingerprint(der), name: if name.is_empty() { kind.into() } else { name }, kind: kind.into(), bluetooth: bluetooth_address(&message["bluetooth"]),
        addresses: vec![], last: None, way: "auto".into(),
    })
}

fn agree(link: &mut Link, code: &str, peer: &Peer, confirm: Confirm) -> Result<()> {
    let mut theirs = None;
    let ok = confirm(code, peer, &mut || {
        if theirs.is_none() && link.waiting() {
            theirs = Some(read_message(link, &["confirm"]).is_ok_and(|answer| answer["ok"] == json!(true)));
        }
        theirs == Some(false)
    })?;
    if theirs == Some(false) {
        return fail("pair_refused");
    }
    send_message(link, "confirm", json!({ "ok": ok }))?;
    if !ok || (theirs.is_none() && read_message(link, &["confirm"])?["ok"] != json!(true)) {
        return fail("pair_refused");
    }
    Ok(())
}

/// The device that starts.
pub fn ask(link: &mut Link, me: &Identity, confirm: Confirm) -> Result<Peer> {
    let Some(der_b) = link.certificate() else { return fail("protocol") };
    let mine = random::<32>();
    send_message(link, "pair", json!({
        "protocol": PROTOCOL, "name": me.name, "kind": me.kind, "cert": me.pem, "bluetooth": *me.bluetooth.lock().unwrap(),
        "commit": hex(&sha256(&[&mine, &me.der])),
    }))?;
    let answer = read_message(link, &["pair", "reject"])?;
    if answer["type"] == "reject" {
        return fail("pair_closed");
    }
    let (peer, theirs) = (who(&answer, &der_b)?, nonce(&answer)?);
    send_message(link, "reveal", json!({ "nonce": hex(&mine) }))?;
    agree(link, &code_of(&me.der, &der_b, &mine, &theirs), &peer, confirm)?;
    Ok(peer)
}

/// The device that shows its pairing screen.
pub fn answer(link: &mut Link, me: &Identity, confirm: Confirm) -> Result<Peer> {
    let request = read_message(link, &["pair"])?;
    if request["protocol"] != json!(PROTOCOL) {
        return fail("version");
    }
    let Some(der_a) = request["cert"].as_str().and_then(from_pem) else { return fail("protocol") };
    let peer = who(&request, &der_a)?;
    let mine = random::<32>();
    send_message(link, "pair", json!({ "name": me.name, "kind": me.kind, "nonce": hex(&mine), "bluetooth": *me.bluetooth.lock().unwrap() }))?;
    let theirs = nonce(&read_message(link, &["reveal"])?)?;
    if request["commit"].as_str() != Some(&hex(&sha256(&[&theirs, &der_a]))) {
        return fail("protocol");
    }
    agree(link, &code_of(&der_a, &me.der, &theirs, &mine), &peer, confirm)?;
    Ok(peer)
}
