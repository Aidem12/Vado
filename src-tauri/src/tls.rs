//! TLS 1.3 with exact certificates: see "Identity and encryption" in docs/protocol.md.
use crate::identity::{fingerprint, Identity};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{CertificateError, ClientConfig, ClientConnection, Connection, DigitallySignedStruct, DistinguishedName, ServerConfig, ServerConnection, SignatureScheme};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x509_parser::prelude::FromDer;

/// Accepts only these certificates, or any one when there is no list: then the six digits prove it afterwards.
/// Names, dates and issuers mean nothing.
#[derive(Debug)]
struct Exact(Option<HashSet<String>>);

impl Exact {
    fn check(&self, der: &[u8]) -> Result<(), rustls::Error> {
        match &self.0 {
            Some(known) if !known.contains(&fingerprint(der)) => Err(CertificateError::UnknownIssuer.into()),
            _ => Ok(()),
        }
    }

    /// The other side has the key of the certificate it shows.
    fn signed(message: &[u8], der: &[u8], signature: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        let (_, cert) = x509_parser::certificate::X509Certificate::from_der(der).map_err(|_| CertificateError::BadEncoding)?;
        if signature.scheme != SignatureScheme::ECDSA_NISTP256_SHA256 {
            return Err(CertificateError::BadSignature.into());
        }
        ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_ASN1, &cert.public_key().subject_public_key.data)
            .verify(message, signature.signature()).map_err(|_| CertificateError::BadSignature)?;
        Ok(HandshakeSignatureValid::assertion())
    }
}

fn old() -> rustls::Error {
    rustls::Error::General("only TLS 1.3".into())
}

impl ServerCertVerifier for Exact {
    fn verify_server_cert(&self, cert: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        self.check(cert).map(|_| ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(old())
    }
    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer, signature: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Self::signed(message, cert, signature)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

impl ClientCertVerifier for Exact {
    fn client_auth_mandatory(&self) -> bool {
        false           // a connection without a certificate can only pair
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, cert: &CertificateDer, _: &[CertificateDer], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        self.check(cert).map(|_| ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(old())
    }
    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer, signature: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Self::signed(message, cert, signature)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

/// The other apps use the TLS of their systems, so nothing newer would be chosen anyway.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn wrong(error: rustls::Error) -> io::Error {
    io::Error::other(error)
}

/// An open connection with another device, over WiFi or Bluetooth.
pub struct Link {
    tls: Connection,
    sock: Arc<TcpStream>,
    /// The most that is given to the system at once. Over Bluetooth, Linux waits forever for room for something bigger.
    piece: usize,
}

struct Pieces<'a>(&'a TcpStream, usize);

impl Write for Pieces<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let data = &data[..data.len().min(self.1)];
        let began = Instant::now();
        let count = self.0.write(data)?;
        // When there was room for only a part, Linux says so once the time is over, and not that it is over.
        if count < data.len() && self.0.write_timeout()?.is_some_and(|time| began.elapsed() >= time) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Link {
    fn open(tls: Connection, sock: TcpStream, patience: Duration) -> io::Result<Link> {
        // A Bluetooth socket has no address of a network.
        let piece = if sock.peer_addr().is_ok() { 1 << 16 } else { 1 << 12 };
        let mut link = Link { tls, sock: Arc::new(sock), piece };
        link.patience(patience)?;
        while link.tls.is_handshaking() || link.tls.wants_write() {
            link.tls.complete_io(&mut &*link.sock)?;
        }
        Ok(link)
    }

    /// Paired devices show their certificate; a connection without one can only pair.
    pub fn answer(sock: TcpStream, me: &Identity, known: HashSet<String>, patience: Duration) -> io::Result<Link> {
        let mut config = ServerConfig::builder_with_provider(provider()).with_protocol_versions(&[&rustls::version::TLS13]).map_err(wrong)?
            .with_client_cert_verifier(Arc::new(Exact(Some(known))))
            .with_single_cert(vec![me.der.clone().into()], me.key()).map_err(wrong)?;
        config.send_tls13_tickets = 0;
        Self::open(ServerConnection::new(Arc::new(config)).map_err(wrong)?.into(), sock, patience)
    }

    fn client(sock: TcpStream, mut config: ClientConfig, patience: Duration) -> io::Result<Link> {
        config.enable_sni = false;
        config.resumption = rustls::client::Resumption::disabled();
        let name = ServerName::try_from("vado").unwrap();
        Self::open(ClientConnection::new(Arc::new(config), name).map_err(wrong)?.into(), sock, patience)
    }

    /// To a paired device; anybody else at that address is turned down.
    pub fn to(sock: TcpStream, me: &Identity, peer: &str, patience: Duration) -> io::Result<Link> {
        let config = ClientConfig::builder_with_provider(provider()).with_protocol_versions(&[&rustls::version::TLS13]).map_err(wrong)?
            .dangerous().with_custom_certificate_verifier(Arc::new(Exact(Some(HashSet::from([peer.to_string()])))))
            .with_client_auth_cert(vec![me.der.clone().into()], me.key()).map_err(wrong)?;
        Self::client(sock, config, patience)
    }

    /// To a device that is not paired yet.
    pub fn to_pair(sock: TcpStream, patience: Duration) -> io::Result<Link> {
        let config = ClientConfig::builder_with_provider(provider()).with_protocol_versions(&[&rustls::version::TLS13]).map_err(wrong)?
            .dangerous().with_custom_certificate_verifier(Arc::new(Exact(None))).with_no_client_auth();
        Self::client(sock, config, patience)
    }

    /// The certificate of the other side.
    pub fn certificate(&self) -> Option<Vec<u8>> {
        self.tls.peer_certificates().and_then(|all| all.first()).map(|cert| cert.to_vec())
    }

    /// How long it waits for the other side.
    pub fn patience(&self, time: Duration) -> io::Result<()> {
        self.sock.set_read_timeout(Some(time))?;
        self.sock.set_write_timeout(Some(time))
    }

    /// To cut it from another thread, which wakes the one that reads.
    pub fn socket(&self) -> Arc<TcpStream> {
        self.sock.clone()
    }

    /// Whether there is something to read, or the other side closed.
    pub fn waiting(&mut self) -> bool {
        if self.tls.process_new_packets().map_or(true, |state| state.plaintext_bytes_to_read() > 0) {
            return true;
        }
        crate::system::readable(&self.sock, Duration::ZERO)
    }

    /// Waits for the other side to close: closing first can lose the last message, above all over Bluetooth.
    pub fn finish(mut self) {
        let _ = self.patience(Duration::from_secs(3));
        let mut rest = [0; 4096];
        while matches!(self.read(&mut rest), Ok(count) if count > 0) {}
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.sock.set_write_timeout(Some(Duration::from_secs(1)));
        self.tls.send_close_notify();
        let _ = self.tls.write_tls(&mut &*self.sock);
        let _ = self.sock.shutdown(Shutdown::Write);
    }
}

/// The same for the two sides of TLS.
macro_rules! over {
    ($link:ident, $call:ident ( $($data:expr)? )) => {
        match &mut $link.tls {
            Connection::Client(tls) => rustls::Stream::new(tls, &mut &*$link.sock).$call($($data)?),
            Connection::Server(tls) => rustls::Stream::new(tls, &mut &*$link.sock).$call($($data)?),
        }
    };
}

impl Read for Link {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        over!(self, read(data))
    }
}

/// Not as rustls::Stream does it: when the other side is gone, that one waits several times before it says so.
impl Write for Link {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.flush()?;
        let count = self.tls.writer().write(data)?;
        self.flush()?;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        while self.tls.wants_write() {
            match self.tls.write_tls(&mut Pieces(&self.sock, self.piece)) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                result => drop(result?),
            }
        }
        Ok(())
    }
}
