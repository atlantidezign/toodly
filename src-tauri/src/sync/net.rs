//! Trasporto della sincronizzazione: TLS (rustls) con certificato autofirmato **fissato per impronta**,
//! frame «lunghezza (u32 big-endian) + JSON». Nessun runtime asincrono: un thread per connessione.
//!
//! Il certificato non passa da nessuna autorità: chi si abbina riceve l'impronta SHA-256 nel codice di
//! abbinamento (QR) e da quel momento accetta solo quel certificato. Un intruso sulla rete non può
//! fingersi il PC, e il traffico è cifrato.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{ring, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, ServerConfig, ServerConnection, SignatureScheme, StreamOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const DEFAULT_PORT: u16 = 47821;
const MAX_FRAME: usize = 256 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(60);

pub type NetResult<T> = Result<T, String>;

fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn fingerprint(cert_der: &[u8]) -> String {
    hex(&Sha256::digest(cert_der))
}

/// Certificato autofirmato + chiave privata (DER), da generare una volta e conservare.
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

pub fn generate_identity() -> NetResult<Identity> {
    let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
    let params = rcgen::CertificateParams::new(vec!["toodly.local".to_string()]).map_err(|e| e.to_string())?;
    let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
    Ok(Identity { cert_der: cert.der().to_vec(), key_der: key.serialize_der() })
}

// ---------- frame ----------

fn write_frame<W: Write>(w: &mut W, v: &Value) -> NetResult<()> {
    let body = serde_json::to_vec(v).map_err(|e| e.to_string())?;
    if body.len() > MAX_FRAME {
        return Err("messaggio troppo grande".into());
    }
    w.write_all(&(body.len() as u32).to_be_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&body).map_err(|e| e.to_string())?;
    w.flush().map_err(|e| e.to_string())
}

fn read_frame<R: Read>(r: &mut R) -> NetResult<Value> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).map_err(|e| e.to_string())?;
    let n = u32::from_be_bytes(len) as usize;
    if n > MAX_FRAME {
        return Err("messaggio troppo grande".into());
    }
    let mut body = vec![0u8; n];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

// ---------- server ----------

pub type Handler = Arc<dyn Fn(Value, SocketAddr) -> Value + Send + Sync>;

pub struct Server {
    pub port: u16,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Avvia il server TLS. Con `port` occupata ne sceglie una libera (si legge da `Server::port`).
    pub fn start(identity: &Identity, port: u16, handler: Handler) -> NetResult<Server> {
        let cfg = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(identity.cert_der.clone())],
                PrivateKeyDer::try_from(identity.key_der.clone()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let cfg = Arc::new(cfg);
        let listener = TcpListener::bind(("0.0.0.0", port)).or_else(|_| TcpListener::bind(("0.0.0.0", 0))).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((tcp, addr)) => {
                        let (cfg, handler) = (cfg.clone(), handler.clone());
                        std::thread::spawn(move || {
                            let _ = serve_one(tcp, addr, cfg, handler);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(80)),
                    Err(_) => std::thread::sleep(Duration::from_millis(250)),
                }
            }
        });
        Ok(Server { port, stop })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve_one(tcp: TcpStream, addr: SocketAddr, cfg: Arc<ServerConfig>, handler: Handler) -> NetResult<()> {
    tcp.set_nonblocking(false).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(IO_TIMEOUT)).ok();
    tcp.set_write_timeout(Some(IO_TIMEOUT)).ok();
    let conn = ServerConnection::new(cfg).map_err(|e| e.to_string())?;
    let mut tls = StreamOwned::new(conn, tcp);
    let req = read_frame(&mut tls)?;
    let resp = handler(req, addr);
    write_frame(&mut tls, &resp)?;
    tls.conn.send_close_notify();
    let _ = tls.flush();
    Ok(())
}

// ---------- client ----------

#[derive(Debug)]
struct Pin {
    want: Vec<u8>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _i: &[CertificateDer<'_>], _n: &ServerName<'_>, _o: &[u8], _now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if Sha256::digest(end_entity.as_ref()).as_slice() == self.want.as_slice() {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("impronta del certificato diversa da quella dell'abbinamento".into()))
        }
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// Una richiesta a un server noto: connessione TCP, TLS fissato su `fingerprint_hex`, un frame, una risposta.
pub fn request(host: &str, port: u16, fingerprint_hex: &str, req: &Value, connect_timeout: Duration) -> NetResult<Value> {
    let want = unhex(fingerprint_hex).ok_or("impronta non valida")?;
    let prov = provider();
    let cfg = ClientConfig::builder_with_provider(prov.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin { want, provider: prov }))
        .with_no_client_auth();
    let addr = (host, port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("indirizzo non risolvibile")?;
    let tcp = TcpStream::connect_timeout(&addr, connect_timeout).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(IO_TIMEOUT)).ok();
    tcp.set_write_timeout(Some(IO_TIMEOUT)).ok();
    tcp.set_nodelay(true).ok();
    let name = ServerName::try_from("toodly.local").map_err(|e| e.to_string())?;
    let conn = ClientConnection::new(Arc::new(cfg), name).map_err(|e| e.to_string())?;
    let mut tls = StreamOwned::new(conn, tcp);
    write_frame(&mut tls, req)?;
    read_frame(&mut tls)
}

/// L'indirizzo di rete locale «principale» di questo dispositivo (nessun pacchetto viene inviato).
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn echo() -> Handler {
        Arc::new(|v, _| json!({ "echo": v }))
    }

    #[test]
    fn roundtrip_with_pinned_certificate() {
        let id = generate_identity().unwrap();
        let srv = Server::start(&id, 0, echo()).unwrap();
        let r = request("127.0.0.1", srv.port, &fingerprint(&id.cert_der), &json!({"a": 1}), Duration::from_secs(3)).unwrap();
        assert_eq!(r["echo"]["a"], 1);
    }

    #[test]
    fn wrong_fingerprint_is_refused() {
        let id = generate_identity().unwrap();
        let other = generate_identity().unwrap();
        let srv = Server::start(&id, 0, echo()).unwrap();
        let e = request("127.0.0.1", srv.port, &fingerprint(&other.cert_der), &json!({}), Duration::from_secs(3));
        assert!(e.is_err(), "un certificato diverso da quello abbinato non va accettato");
    }

    #[test]
    fn large_payload_and_parallel_clients() {
        let id = generate_identity().unwrap();
        let srv = Server::start(&id, 0, echo()).unwrap();
        let fp = fingerprint(&id.cert_der);
        let big = "x".repeat(3_000_000);
        let hs: Vec<_> = (0..4)
            .map(|i| {
                let (fp, big, port) = (fp.clone(), big.clone(), srv.port);
                std::thread::spawn(move || request("127.0.0.1", port, &fp, &json!({"i": i, "big": big}), Duration::from_secs(3)).unwrap())
            })
            .collect();
        for (i, h) in hs.into_iter().enumerate() {
            let r = h.join().unwrap();
            assert_eq!(r["echo"]["i"], i);
            assert_eq!(r["echo"]["big"].as_str().unwrap().len(), 3_000_000);
        }
    }

    #[test]
    fn plain_tcp_garbage_does_not_kill_server() {
        let id = generate_identity().unwrap();
        let srv = Server::start(&id, 0, echo()).unwrap();
        {
            let mut s = TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
            s.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        }
        std::thread::sleep(Duration::from_millis(150));
        assert!(request("127.0.0.1", srv.port, &fingerprint(&id.cert_der), &json!({"ok": true}), Duration::from_secs(3)).is_ok());
    }

    #[test]
    fn stopped_server_refuses() {
        let id = generate_identity().unwrap();
        let srv = Server::start(&id, 0, echo()).unwrap();
        let port = srv.port;
        srv.stop();
        std::thread::sleep(Duration::from_millis(400));
        drop(srv);
        assert!(request("127.0.0.1", port, &fingerprint(&id.cert_der), &json!({}), Duration::from_millis(800)).is_err());
    }

    #[test]
    fn hex_helpers() {
        assert_eq!(unhex("00ff10"), Some(vec![0, 255, 16]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(hex(&[1, 171]), "01ab");
    }
}
