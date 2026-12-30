//! Ritrovare il PC sulla rete locale (mDNS, `_toodly._tcp`) quando il suo indirizzo è cambiato.
//!
//! Il PC si annuncia mentre il server è acceso; il telefono cerca solo se agli indirizzi noti non risponde
//! nessuno. L'annuncio dice dove bussare, niente di più: chi risponde deve comunque presentare il certificato
//! dell'abbinamento, quindi un annuncio falso al massimo fa fallire un tentativo.

use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

const SERVICE: &str = "_toodly._tcp.local.";
/// Quanto si aspetta una risposta.
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(3);

/// Indirizzi e porta a cui si è annunciato il dispositivo `device_id`.
pub type Found = (Vec<String>, u16);

fn short(device_id: &str) -> String {
    device_id.chars().filter(char::is_ascii_alphanumeric).take(8).collect()
}

/// L'annuncio in corso: smette quando viene lasciato cadere.
pub struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertiser {
    pub fn start(device_id: &str, port: u16) -> Result<Advertiser, String> {
        let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
        let instance = format!("toodly-{}", short(device_id));
        // nessun nome del computer o dell'utente nell'annuncio: solo l'identificativo casuale di toodly
        let info = ServiceInfo::new(SERVICE, &instance, &format!("{instance}.local."), "", port, &[("id", device_id)][..])
            .map_err(|e| e.to_string())?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon.register(info).map_err(|e| e.to_string())?;
        Ok(Advertiser { daemon, fullname })
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        // si aspetta un attimo che il «me ne vado» parta, poi si chiude comunque
        if let Ok(done) = self.daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(Duration::from_millis(500));
        }
        let _ = self.daemon.shutdown();
    }
}

/// Cerca il dispositivo abbinato; `None` se nessuno risponde in tempo (o la rete non lo permette).
pub fn find(device_id: &str, timeout: Duration) -> Option<Found> {
    let daemon = ServiceDaemon::new().ok()?;
    let events = daemon.browse(SERVICE).ok()?;
    let until = Instant::now() + timeout;
    let mut found = None;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let Ok(event) = events.recv_timeout(left) else { break };
        let ServiceEvent::ServiceResolved(service) = event else { continue };
        if service.get_property_val_str("id") != Some(device_id) {
            continue;
        }
        let mut hosts: Vec<String> = service.get_addresses_v4().into_iter().filter(|a| !a.is_unspecified()).map(|a| a.to_string()).collect();
        if hosts.is_empty() {
            continue;
        }
        hosts.sort();
        found = Some((hosts, service.get_port()));
        break;
    }
    let _ = daemon.shutdown();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serve una rete con il multicast: `cargo test -- --ignored discovery`.
    #[test]
    #[ignore]
    fn an_advertised_device_is_found() {
        let _a = Advertiser::start("prova-0123456789", 45678).unwrap();
        let (hosts, port) = find("prova-0123456789", Duration::from_secs(8)).expect("annuncio non trovato");
        assert!(!hosts.is_empty());
        assert_eq!(port, 45678);
        assert!(find("un-altro", Duration::from_secs(2)).is_none());
    }
}
