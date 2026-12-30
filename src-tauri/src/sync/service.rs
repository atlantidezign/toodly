//! Servizio di sincronizzazione: configurazione persistente, abbinamento, protocollo e sincronizzazione
//! dei set di dati. Parla con i database tramite il trait [`Stores`], così si prova con file temporanei
//! (due «dispositivi» nello stesso processo, collegati in loopback).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::discovery;
use super::engine::{self, Change};
use super::memos as msync;
use super::net::{self, Identity, Server};
use super::news::Touched;
use super::vault as vsync;
use crate::memos::Store as MemoStore;
use crate::vault::store::Store as VaultStore;

pub const PROTOCOL: u32 = 1;
/// Si rilegge sempre un po' prima dell'ultimo punto raggiunto: la fusione è idempotente, quindi il
/// sovrapporsi è innocuo e copre scritture finite «in ritardo» o piccoli scarti dell'orologio.
const MARGIN_MS: i64 = 5_000;
const PAIRING_TTL_MS: i64 = 5 * 60_000;

// ---------- archivio dei set di dati ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StoreInfo {
    pub id: String,
    pub name: String,
}

/// Come il servizio raggiunge i database dell'app (nell'app vera: registro dei set + cartella dei file).
pub trait Stores: Send + Sync {
    fn list(&self) -> Vec<StoreInfo>;
    /// Apre il database di un set (già esistente).
    fn open(&self, id: &str) -> Result<Connection, String>;
    /// Registra un set nuovo e crea il file vuoto.
    fn create(&self, id: &str, name: &str) -> Result<(), String>;
    /// Avvisa l'interfaccia che i dati di un set sono cambiati.
    fn changed(&self, id: &str);
    /// Dove sta il file del vault (nessuno: il vault non si sincronizza).
    fn vault_path(&self) -> Option<PathBuf> {
        None
    }
    /// Il vault è cambiato per effetto di una sincronizzazione (`meta_changed`: password o chiavi diverse).
    fn vault_changed(&self, _meta_changed: bool) {}
    /// Sono arrivati elementi nuovi, cambiati o cancellati (`store` vuoto: il vault o le note). Non viene chiamata al primo
    /// scambio con un dispositivo: allora arriva tutto, e non è una novità.
    fn arrived(&self, _store: &str, _touched: &[Touched]) {}
    /// Dove sta il file delle note (nessuno: non si sincronizzano).
    fn memos_path(&self) -> Option<PathBuf> {
        None
    }
    /// Le note sono cambiate per effetto di una sincronizzazione.
    fn memos_changed(&self) {}
    /// Un dispositivo abbinato si è fatto vivo (`paired`: si è appena abbinato).
    fn peer_seen(&self, _id: &str, _name: &str, _paired: bool) {}
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Schema {
    pub statements: Vec<String>,
    pub user_version: i64,
}

/// Le istruzioni che ricreano tabelle e indici di un database (senza i trigger né le tabelle di sync).
pub fn export_schema(conn: &Connection) -> Result<Schema, String> {
    let mut st = conn
        .prepare(
            "SELECT sql FROM sqlite_master WHERE type IN ('table','index') AND sql IS NOT NULL
             AND name NOT LIKE 'sqlite_%' AND tbl_name NOT IN ('_sync_meta','_tombstones') AND name NOT LIKE 'idx_%_updated'
             ORDER BY (type='index'), rowid",
        )
        .map_err(|e| e.to_string())?;
    let statements = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let user_version = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    Ok(Schema { statements, user_version })
}

/// Se il database è vuoto (nessuna tabella dell'app) ci crea lo schema ricevuto dal peer.
fn bootstrap(conn: &Connection, schema: &Schema) -> Result<(), String> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='tasks'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if n > 0 || schema.statements.is_empty() {
        return Ok(());
    }
    for s in &schema.statements {
        // IF NOT EXISTS: la sorgente conserva il testo originale, che può non averlo
        let s = s.replacen("CREATE TABLE ", "CREATE TABLE IF NOT EXISTS ", 1).replacen("CREATE INDEX ", "CREATE INDEX IF NOT EXISTS ", 1).replacen("CREATE UNIQUE INDEX ", "CREATE UNIQUE INDEX IF NOT EXISTS ", 1);
        let s = s.replace("IF NOT EXISTS IF NOT EXISTS", "IF NOT EXISTS");
        conn.execute_batch(&s).map_err(|e| format!("schema: {e}"))?;
    }
    conn.execute_batch(&format!("PRAGMA user_version = {}", schema.user_version.max(0))).map_err(|e| e.to_string())?;
    Ok(())
}

/// Un set «mai usato»: nessun task, nota, filtro o gruppo, al più la lista predefinita e niente di cancellato.
/// Il client non lo offre all'altro dispositivo, altrimenti il set vuoto creato al primo avvio del telefono
/// comparirebbe anche sul PC.
fn is_pristine(conn: &Connection) -> bool {
    let count = |t: &str| -> i64 { conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap_or(0) };
    ["tasks", "notes", "filters", "task_groups", "_tombstones"].iter().all(|t| count(t) == 0) && count("lists") <= 1
}

fn valid_store_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// ---------- configurazione persistente ----------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub added: String,
    /// Ultima richiesta ricevuta da questo dispositivo.
    #[serde(default)]
    pub last_seen: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Cursor {
    pub pushed: String,
    pub pulled: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Remote {
    pub id: String,
    pub name: String,
    pub hosts: Vec<String>,
    pub port: u16,
    pub fingerprint: String,
    pub token: String,
    #[serde(default)]
    pub cursors: HashMap<String, Cursor>,
    #[serde(default)]
    pub last_sync: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    pub device_id: String,
    pub device_name: String,
    pub port: u16,
    pub server_enabled: bool,
    pub cert_b64: String,
    pub key_b64: String,
    #[serde(default)]
    pub peers: Vec<Peer>,
    #[serde(default)]
    pub remotes: Vec<Remote>,
    /// Il vault (cifrato) si sincronizza solo se è acceso su entrambi i dispositivi.
    #[serde(default)]
    pub vault_sync: bool,
}

type Finder = Arc<dyn Fn(&str) -> Option<discovery::Found> + Send + Sync>;
/// Quanti indirizzi si ricordano per un dispositivo.
const HOSTS_MAX: usize = 4;

struct Pairing {
    code: String,
    expires_ms: i64,
    fails: u32,
}

pub struct Service {
    cfg: Mutex<Config>,
    path: PathBuf,
    stores: Arc<dyn Stores>,
    pairing: Mutex<Option<Pairing>>,
    server: Mutex<Option<Server>>,
    /// Annuncio sulla rete (mDNS), finché il server è acceso.
    advertiser: Mutex<Option<discovery::Advertiser>>,
    /// Come si ritrova un dispositivo che ha cambiato indirizzo (nei test: finto).
    finder: Mutex<Finder>,
    /// Un solo giro di sincronizzazione alla volta (client).
    running: Mutex<()>,
    /// Solo per i test: sposta l'orologio di questo dispositivo.
    clock_offset: std::sync::atomic::AtomicI64,
}

#[derive(Debug, Serialize)]
pub struct PairingInfo {
    pub payload: String,
    pub qr_svg: String,
    pub hosts: Vec<String>,
    pub port: u16,
    pub fingerprint: String,
    pub expires_in: i64,
}

#[derive(Debug, Serialize, Default)]
pub struct StoreSummary {
    pub id: String,
    pub name: String,
    pub sent: usize,
    pub received: usize,
    pub applied: u32,
    pub deleted: u32,
    /// Task presenti nel set dopo la sincronizzazione.
    pub tasks: u32,
}

/// Esito della parte «vault». `state`: ok, off (spento qui), remote_off (spento sull'altro dispositivo),
/// empty (nessun vault da nessuna parte), conflict (vault diversi), unsupported.
#[derive(Debug, Serialize, Default, Clone)]
pub struct VaultSummary {
    pub state: String,
    pub sent: usize,
    pub received: usize,
    pub applied: u32,
}

/// Esito della parte «note». `state`: ok, unsupported (l'altro dispositivo non le conosce ancora).
#[derive(Debug, Serialize, Default, Clone)]
pub struct MemoSummary {
    pub state: String,
    pub sent: usize,
    pub received: usize,
    pub applied: u32,
    pub conflicts: u32,
}

#[derive(Debug, Serialize, Default)]
pub struct SyncSummary {
    pub memos: Option<MemoSummary>,
    pub vault: Option<VaultSummary>,
    pub stores: Vec<StoreSummary>,
    pub at: String,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub device_id: String,
    pub device_name: String,
    pub server_enabled: bool,
    pub server_port: Option<u16>,
    pub host: Option<String>,
    pub peers: Vec<Value>,
    pub remotes: Vec<Value>,
    pub vault_sync: bool,
}

fn sha_hex(s: &str) -> String {
    net::hex(&Sha256::digest(s.as_bytes()))
}

fn rand_hex(n: usize) -> String {
    use rand::RngCore;
    let mut b = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut b);
    net::hex(&b)
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn err(m: impl std::fmt::Display) -> Value {
    json!({ "error": m.to_string() })
}

impl Service {
    pub fn load(path: PathBuf, stores: Arc<dyn Stores>, default_name: &str) -> Result<Arc<Service>, String> {
        let mut cfg: Config = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut dirty = false;
        if cfg.device_id.is_empty() {
            cfg.device_id = rand_hex(12);
            dirty = true;
        }
        if cfg.device_name.is_empty() {
            cfg.device_name = default_name.to_string();
            dirty = true;
        }
        if cfg.port == 0 {
            cfg.port = net::DEFAULT_PORT;
            dirty = true;
        }
        if cfg.cert_b64.is_empty() {
            let id = net::generate_identity()?;
            cfg.cert_b64 = URL_SAFE_NO_PAD.encode(&id.cert_der);
            cfg.key_b64 = URL_SAFE_NO_PAD.encode(&id.key_der);
            dirty = true;
        }
        let svc = Arc::new(Service { cfg: Mutex::new(cfg), path, stores, pairing: Mutex::new(None), server: Mutex::new(None), advertiser: Mutex::new(None), finder: Mutex::new(Arc::new(|id| discovery::find(id, discovery::SEARCH_TIMEOUT))), running: Mutex::new(()), clock_offset: Default::default() });
        if dirty {
            svc.save()?;
        }
        Ok(svc)
    }

    fn now(&self) -> i64 {
        engine::now_ms() + self.clock_offset.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// L'ora di questo dispositivo per la sincronizzazione: mai prima dell'ultimo timbro emesso o visto in uno
    /// dei suoi database (se l'orologio è stato spostato all'indietro, i timbri proseguono dal punto in cui erano).
    fn effective_now(&self) -> i64 {
        let mut t = self.now();
        for s in self.stores.list() {
            if let Ok(c) = self.stores.open(&s.id) {
                t = t.max(engine::hlc_ms(&c));
            }
        }
        t
    }

    fn save(&self) -> Result<(), String> {
        let cfg = self.cfg.lock().unwrap().clone();
        let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }

    fn identity(&self) -> Result<Identity, String> {
        let c = self.cfg.lock().unwrap();
        Ok(Identity { cert_der: URL_SAFE_NO_PAD.decode(&c.cert_b64).map_err(|e| e.to_string())?, key_der: URL_SAFE_NO_PAD.decode(&c.key_b64).map_err(|e| e.to_string())? })
    }

    pub fn fingerprint(&self) -> Result<String, String> {
        Ok(net::fingerprint(&self.identity()?.cert_der))
    }

    // ----- server -----

    pub fn server_port(&self) -> Option<u16> {
        self.server.lock().unwrap().as_ref().map(|s| s.port)
    }

    /// Avvia il server (se non è già attivo). Ritorna la porta in ascolto.
    pub fn start_server(self: &Arc<Self>) -> Result<u16, String> {
        let mut g = self.server.lock().unwrap();
        if let Some(s) = g.as_ref() {
            return Ok(s.port);
        }
        let me = self.clone();
        let port = self.cfg.lock().unwrap().port;
        let srv = Server::start(&self.identity()?, port, Arc::new(move |req, addr| me.handle(req, addr)))?;
        let p = srv.port;
        *g = Some(srv);
        drop(g);
        // i test avviano molti server: non devono annunciarsi sulla rete vera
        #[cfg(not(test))]
        {
            let id = self.cfg.lock().unwrap().device_id.clone();
            match discovery::Advertiser::start(&id, p) {
                Ok(a) => *self.advertiser.lock().unwrap() = Some(a),
                // senza annuncio resta tutto come prima: indirizzo nel codice di abbinamento o scritto a mano
                Err(e) => eprintln!("sync: annuncio in rete non avviato: {e}"),
            }
        }
        // se la porta preferita era occupata si ricorda quella effettiva: gli abbinamenti la richiedono stabile
        let changed = {
            let mut c = self.cfg.lock().unwrap();
            let ch = c.port != p;
            c.port = p;
            ch
        };
        if changed {
            self.save()?;
        }
        Ok(p)
    }

    pub fn stop_server(&self) {
        self.advertiser.lock().unwrap().take();
        if let Some(s) = self.server.lock().unwrap().take() {
            s.stop();
        }
        *self.pairing.lock().unwrap() = None;
    }

    pub fn set_server_enabled(self: &Arc<Self>, on: bool) -> Result<(), String> {
        self.cfg.lock().unwrap().server_enabled = on;
        self.save()?;
        if on {
            self.start_server()?;
        } else {
            self.stop_server();
        }
        Ok(())
    }

    #[cfg_attr(mobile, allow(dead_code))] // solo il PC riavvia il server all'avvio
    pub fn server_enabled(&self) -> bool {
        self.cfg.lock().unwrap().server_enabled
    }

    /// Prepara un abbinamento: codice monouso valido 5 minuti, da mostrare come QR / testo sull'altro dispositivo.
    pub fn pairing_start(self: &Arc<Self>, host_override: Option<String>) -> Result<PairingInfo, String> {
        let port = self.start_server()?;
        let code = rand_hex(16);
        *self.pairing.lock().unwrap() = Some(Pairing { code: code.clone(), expires_ms: engine::now_ms() + PAIRING_TTL_MS, fails: 0 });
        let mut hosts: Vec<String> = Vec::new();
        if let Some(h) = host_override.filter(|h| !h.trim().is_empty()) {
            hosts.push(h.trim().to_string());
        }
        if let Some(ip) = net::local_ip() {
            if !hosts.contains(&ip) {
                hosts.push(ip);
            }
        }
        let name = self.cfg.lock().unwrap().device_name.clone();
        let fp = self.fingerprint()?;
        let payload = format!("toodly1:{}", URL_SAFE_NO_PAD.encode(json!({ "v": PROTOCOL, "h": hosts, "p": port, "f": fp, "c": code, "n": name }).to_string()));
        let qr_svg = qrcode::QrCode::new(payload.as_bytes()).map_err(|e| e.to_string())?.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).quiet_zone(true).build();
        Ok(PairingInfo { payload, qr_svg, hosts, port, fingerprint: fp, expires_in: PAIRING_TTL_MS / 1000 })
    }

    pub fn pairing_cancel(&self) {
        *self.pairing.lock().unwrap() = None;
    }

    /// Gestisce una richiesta arrivata da un altro dispositivo.
    pub fn handle(&self, req: Value, _addr: std::net::SocketAddr) -> Value {
        match req["op"].as_str().unwrap_or("") {
            "hello" => {
                let c = self.cfg.lock().unwrap();
                let (id, name) = (c.device_id.clone(), c.device_name.clone());
                drop(c);
                json!({ "v": PROTOCOL, "device_id": id, "name": name, "now": engine::ms_to_iso(self.effective_now()) })
            }
            "pair" => self.op_pair(&req),
            op @ ("ping" | "stores" | "schema" | "sync" | "vault" | "memos") => {
                if !self.authorized(&req) {
                    return err("non autorizzato: ripetere l'abbinamento");
                }
                self.seen(&req);
                match op {
                    "ping" => json!({ "ok": true, "name": self.cfg.lock().unwrap().device_name }),
                    "stores" => self.op_stores(&req),
                    "schema" => self.op_schema(&req),
                    "vault" => self.op_vault(&req),
                    "memos" => self.op_memos(&req),
                    _ => self.op_sync(&req),
                }
            }
            other => err(format!("operazione sconosciuta: {other}")),
        }
    }

    fn op_pair(&self, req: &Value) -> Value {
        let mut g = self.pairing.lock().unwrap();
        let Some(p) = g.as_mut() else { return err("nessun abbinamento in corso") };
        if engine::now_ms() > p.expires_ms {
            *g = None;
            return err("codice scaduto");
        }
        let given = req["code"].as_str().unwrap_or("");
        if !ct_eq(given, &p.code) {
            p.fails += 1;
            if p.fails >= 5 {
                *g = None;
            }
            return err("codice errato");
        }
        *g = None; // monouso
        drop(g);
        let (id, name) = (req["device_id"].as_str().unwrap_or("").to_string(), req["name"].as_str().unwrap_or("?").to_string());
        if id.is_empty() {
            return err("dispositivo senza identificativo");
        }
        let token = rand_hex(32);
        {
            let mut c = self.cfg.lock().unwrap();
            c.peers.retain(|p| p.id != id);
            let at = engine::ms_to_iso(engine::now_ms());
            c.peers.push(Peer { id: id.clone(), name: name.clone(), token_hash: sha_hex(&token), added: at.clone(), last_seen: Some(at) });
        }
        if let Err(e) = self.save() {
            return err(e);
        }
        self.stores.peer_seen(&id, &name, true);
        let c = self.cfg.lock().unwrap();
        json!({ "token": token, "device_id": c.device_id, "name": c.device_name })
    }

    fn authorized(&self, req: &Value) -> bool {
        let (id, token) = (req["device_id"].as_str().unwrap_or(""), req["token"].as_str().unwrap_or(""));
        let h = sha_hex(token);
        self.cfg.lock().unwrap().peers.iter().any(|p| p.id == id && ct_eq(&p.token_hash, &h))
    }

    /// Annota il contatto (e il nome, se è cambiato). Un giro di sincronizzazione fa molte richieste:
    /// si riscrive la configurazione solo ogni tanto.
    fn seen(&self, req: &Value) {
        let id = req["device_id"].as_str().unwrap_or("");
        let now = engine::now_ms();
        let changed = {
            let mut c = self.cfg.lock().unwrap();
            c.peers.iter_mut().find(|p| p.id == id).and_then(|p| {
                let renamed = req["name"].as_str().map(str::trim).filter(|n| !n.is_empty() && n.len() <= 60 && *n != p.name).map(String::from);
                let stale = p.last_seen.as_deref().and_then(engine::iso_to_ms).map_or(true, |t| now - t > 10_000);
                if renamed.is_none() && !stale {
                    return None;
                }
                if let Some(n) = renamed {
                    p.name = n;
                }
                p.last_seen = Some(engine::ms_to_iso(now));
                Some(p.name.clone())
            })
        };
        if let Some(name) = changed {
            let _ = self.save();
            self.stores.peer_seen(id, &name, false);
        }
    }

    fn op_stores(&self, req: &Value) -> Value {
        let mine: HashSet<String> = self.stores.list().into_iter().map(|s| s.id).collect();
        if let Some(offer) = req["offer"].as_array() {
            for o in offer {
                let (id, name) = (o["id"].as_str().unwrap_or(""), o["name"].as_str().unwrap_or("?"));
                if valid_store_id(id) && !mine.contains(id) {
                    if let Err(e) = self.stores.create(id, name) {
                        return err(e);
                    }
                    if let (Ok(conn), Ok(schema)) = (self.stores.open(id), serde_json::from_value::<Schema>(o["schema"].clone())) {
                        if let Err(e) = bootstrap(&conn, &schema) {
                            return err(e);
                        }
                    }
                }
            }
        }
        json!({ "stores": self.stores.list() })
    }

    fn op_schema(&self, req: &Value) -> Value {
        let id = req["store"].as_str().unwrap_or("");
        match self.stores.open(id).and_then(|c| export_schema(&c)) {
            Ok(s) => json!({ "schema": s }),
            Err(e) => err(e),
        }
    }

    fn op_sync(&self, req: &Value) -> Value {
        let id = req["store"].as_str().unwrap_or("");
        if !self.stores.list().iter().any(|s| s.id == id) {
            return err("set di dati sconosciuto");
        }
        let incoming: Vec<Change> = match serde_json::from_value(req["changes"].clone()) {
            Ok(v) => v,
            Err(e) => return err(format!("pacchetto non valido: {e}")),
        };
        let since = req["since"].as_str().unwrap_or("");
        let run = || -> Result<(Vec<Change>, engine::Report, String), String> {
            let mut conn = self.stores.open(id)?;
            engine::ensure(&conn).map_err(|e| e.0)?;
            let at = engine::clock_ms(&conn, self.now());
            let rep = engine::apply_at(&mut conn, &incoming, Some(at)).map_err(|e| e.0)?;
            let cursor_ms = engine::clock_ms(&conn, self.now());
            engine::raise_hlc(&conn, cursor_ms).map_err(|e| e.0)?;
            let cursor = engine::ms_to_iso(cursor_ms);
            let seen: HashSet<(String, String, String, String)> = incoming.iter().map(|c| (c.table.clone(), c.id.clone(), c.op.clone(), c.ts.clone())).collect();
            let out = engine::collect_for_pull(&conn, since).map_err(|e| e.0)?.into_iter().filter(|c| !seen.contains(&(c.table.clone(), c.id.clone(), c.op.clone(), c.ts.clone()))).collect();
            Ok((out, rep, cursor))
        };
        match run() {
            Ok((out, rep, cursor)) => {
                if rep.applied + rep.deleted > 0 {
                    self.stores.changed(id);
                }
                if !first_exchange(req) && !rep.touched.is_empty() {
                    self.stores.arrived(id, &rep.touched);
                }
                json!({ "changes": out, "cursor": cursor, "applied": rep.applied, "deleted": rep.deleted })
            }
            Err(e) => err(e),
        }
    }

    fn op_vault(&self, req: &Value) -> Value {
        if !self.cfg.lock().unwrap().vault_sync {
            return json!({ "state": "remote_off" });
        }
        let Some(path) = self.stores.vault_path() else {
            return json!({ "state": "unsupported" });
        };
        let cursor = engine::ms_to_iso(self.now());
        let since = req["since"].as_str().unwrap_or("").to_string();
        let run = || -> Result<Value, String> {
            let incoming: Option<vsync::WireMeta> = serde_json::from_value(req["meta"].clone()).map_err(|e| format!("pacchetto non valido: {e}"))?;
            let items: Vec<vsync::WireItem> = serde_json::from_value(req["items"].clone()).map_err(|e| format!("pacchetto non valido: {e}"))?;
            if !path.exists() && incoming.is_none() {
                return Ok(json!({ "state": "empty" }));
            }
            let store = VaultStore::open(&path).map_err(|e| e.to_string())?;
            let mine = store.meta().map_err(|e| e.to_string())?;
            match (&mine, &incoming) {
                (None, None) => return Ok(json!({ "state": "empty" })),
                (Some(m), Some(i)) if m.vault_id != i.vault_id => return Ok(json!({ "state": "conflict" })),
                _ => {}
            }
            let rep = vsync::apply_since(&store, incoming.as_ref(), &items, Some(&since))?;
            let seen: HashSet<(String, String)> = items.iter().map(|i| (i.id.clone(), i.updated_at.clone())).collect();
            let out: Vec<vsync::WireItem> = vsync::collect(&store, &since)?.into_iter().filter(|i| !seen.contains(&(i.id.clone(), i.updated_at.clone()))).collect();
            let meta = store.meta().map_err(|e| e.to_string())?.map(|m| vsync::wire_meta(&m));
            if rep.items > 0 || rep.meta_changed {
                self.stores.vault_changed(rep.meta_changed);
            }
            if mine.is_some() && !first_exchange(req) && !rep.touched.is_empty() {
                self.stores.arrived("", &rep.touched);
            }
            Ok(json!({ "state": "ok", "meta": meta, "items": out, "cursor": cursor, "applied": rep.items }))
        };
        run().unwrap_or_else(err)
    }

    /// Due passi: `have` (l'elenco del telefono) → note diverse ed elenco del PC; `push` → unione.
    fn op_memos(&self, req: &Value) -> Value {
        let Some(path) = self.stores.memos_path() else {
            return json!({ "state": "unsupported" });
        };
        let run = || -> Result<Value, String> {
            let store = MemoStore::open(&path)?;
            if req["push"].is_null() {
                store.gc(self.now())?;
                return msync::offer(&store, &req["have"]);
            }
            let rep = msync::accept(&store, &req["push"], req["name"].as_str().unwrap_or("?"))?;
            if rep.applied + rep.conflicts > 0 {
                self.stores.memos_changed();
            }
            if !first_exchange(req) && !rep.touched.is_empty() {
                self.stores.arrived("", &rep.touched);
            }
            Ok(json!({ "state": "ok", "applied": rep.applied }))
        };
        run().unwrap_or_else(err)
    }

    // ----- client -----

    /// Abbina questo dispositivo a un server partendo dal testo del codice (quello del QR).
    pub fn pair(&self, payload: &str) -> Result<String, String> {
        let raw = payload.trim().strip_prefix("toodly1:").ok_or("codice di abbinamento non riconosciuto")?;
        let v: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw.trim()).map_err(|_| "codice di abbinamento danneggiato")?).map_err(|_| "codice di abbinamento danneggiato")?;
        let hosts: Vec<String> = v["h"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let (port, fp, code) = (v["p"].as_u64().unwrap_or(0) as u16, v["f"].as_str().unwrap_or("").to_string(), v["c"].as_str().unwrap_or("").to_string());
        if hosts.is_empty() || port == 0 || fp.is_empty() || code.is_empty() {
            return Err("codice di abbinamento incompleto".into());
        }
        let (my_id, my_name) = {
            let c = self.cfg.lock().unwrap();
            (c.device_id.clone(), c.device_name.clone())
        };
        let resp = call_any(&hosts, port, &fp, &json!({ "op": "pair", "code": code, "device_id": my_id, "name": my_name }))?;
        if let Some(e) = resp["error"].as_str() {
            return Err(e.to_string());
        }
        let (sid, sname, token) = (resp["device_id"].as_str().unwrap_or("").to_string(), resp["name"].as_str().unwrap_or("PC").to_string(), resp["token"].as_str().unwrap_or("").to_string());
        if sid.is_empty() || token.is_empty() {
            return Err("risposta di abbinamento non valida".into());
        }
        {
            let mut c = self.cfg.lock().unwrap();
            c.remotes.retain(|r| r.id != sid);
            c.remotes.push(Remote { id: sid.clone(), name: sname, hosts, port, fingerprint: fp, token, cursors: HashMap::new(), last_sync: None });
        }
        self.save()?;
        Ok(sid)
    }

    fn remote(&self, id: &str) -> Result<Remote, String> {
        self.cfg.lock().unwrap().remotes.iter().find(|r| r.id == id).cloned().ok_or_else(|| "dispositivo non abbinato".to_string())
    }

    fn authed(&self, r: &Remote, mut req: Value) -> Result<Value, String> {
        let (my_id, my_name) = {
            let c = self.cfg.lock().unwrap();
            (c.device_id.clone(), c.device_name.clone())
        };
        req["device_id"] = json!(my_id);
        req["name"] = json!(my_name);
        req["token"] = json!(r.token);
        let resp = call_any(&r.hosts, r.port, &r.fingerprint, &req)?;
        match resp["error"].as_str() {
            Some(e) => Err(e.to_string()),
            None => Ok(resp),
        }
    }

    /// Agli indirizzi noti non risponde nessuno: si cerca il dispositivo in rete. Se si trova e risponde con il
    /// certificato dell'abbinamento, indirizzo e porta nuovi vengono ricordati.
    fn relocate(&self, r: &Remote) -> Option<Remote> {
        let finder = self.finder.lock().unwrap().clone();
        let (mut hosts, port) = finder(&r.id)?;
        if port == r.port && hosts.iter().all(|h| r.hosts.contains(h)) {
            return None; // già provati
        }
        call_any(&hosts, port, &r.fingerprint, &json!({ "op": "hello" })).ok()?;
        for h in &r.hosts {
            if !hosts.contains(h) {
                hosts.push(h.clone());
            }
        }
        hosts.truncate(HOSTS_MAX);
        let updated = {
            let mut c = self.cfg.lock().unwrap();
            let x = c.remotes.iter_mut().find(|x| x.id == r.id)?;
            x.hosts = hosts;
            x.port = port;
            x.clone()
        };
        if let Err(e) = self.save() {
            eprintln!("sync: nuovo indirizzo non salvato: {e}");
        }
        Some(updated)
    }

    /// Il PC risponde e ci riconosce ancora? (nessun dato viene scambiato)
    pub fn ping(&self, remote_id: &str) -> Result<(), String> {
        let mut r = self.remote(remote_id)?;
        let mut answer = self.authed(&r, json!({ "op": "ping" }));
        if answer.as_ref().is_err_and(|e| e.starts_with(UNREACHABLE)) {
            if let Some(found) = self.relocate(&r) {
                r = found;
                answer = self.authed(&r, json!({ "op": "ping" }));
            }
        }
        match answer {
            Ok(v) => {
                self.rename_remote(&r.id, v["name"].as_str())?;
                Ok(())
            }
            // un PC con una versione precedente non conosce «ping», ma ha risposto
            Err(e) if e.starts_with("operazione sconosciuta") => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn rename_remote(&self, id: &str, name: Option<&str>) -> Result<(), String> {
        let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else { return Ok(()) };
        {
            let mut c = self.cfg.lock().unwrap();
            let Some(x) = c.remotes.iter_mut().find(|x| x.id == id && x.name != name) else { return Ok(()) };
            x.name = name.to_string();
        }
        self.save()
    }

    /// Sincronizza tutti i set di dati con un server già abbinato.
    pub fn sync_now(&self, remote_id: &str) -> Result<SyncSummary, String> {
        let _one = self.running.try_lock().map_err(|_| "sincronizzazione già in corso".to_string())?;
        let mut r = self.remote(remote_id)?;
        // scarto tra gli orologi (a metà del giro di andata e ritorno)
        let ask = |r: &Remote| {
            let t0 = self.effective_now();
            let hello = call_any(&r.hosts, r.port, &r.fingerprint, &json!({ "op": "hello" }));
            hello.map(|h| (t0, h, self.effective_now()))
        };
        let (t0, hello, t1) = match ask(&r) {
            Ok(x) => x,
            Err(e) => {
                r = self.relocate(&r).ok_or(e)?;
                ask(&r)?
            }
        };
        if hello["v"].as_u64().unwrap_or(0) as u32 != PROTOCOL {
            return Err("versione del protocollo diversa: aggiornare l'app su uno dei due dispositivi".into());
        }
        let server_now = engine::iso_to_ms(hello["now"].as_str().unwrap_or("")).ok_or("ora del server non valida")?;
        let mut skew = server_now - (t0 + t1) / 2;
        if skew.abs() < 2_000 {
            skew = 0; // sotto i 2 s è rumore di rete, non uno scarto vero
        }

        self.rename_remote(&r.id, hello["name"].as_str())?;

        // elenco dei set: offro i miei (con lo schema), ricevo i suoi
        let mut offer = Vec::new();
        for s in self.stores.list() {
            let Ok(conn) = self.stores.open(&s.id) else { continue };
            if is_pristine(&conn) {
                continue;
            }
            let schema = export_schema(&conn).unwrap_or_default();
            offer.push(json!({ "id": s.id, "name": s.name, "schema": schema }));
        }
        let listed = self.authed(&r, json!({ "op": "stores", "offer": offer }))?;
        let remote_stores: Vec<StoreInfo> = serde_json::from_value(listed["stores"].clone()).map_err(|e| e.to_string())?;
        let local: HashSet<String> = self.stores.list().into_iter().map(|s| s.id).collect();
        for s in &remote_stores {
            if !valid_store_id(&s.id) {
                continue;
            }
            if !local.contains(&s.id) {
                self.stores.create(&s.id, &s.name)?;
                let sch = self.authed(&r, json!({ "op": "schema", "store": s.id }))?;
                let schema: Schema = serde_json::from_value(sch["schema"].clone()).map_err(|e| e.to_string())?;
                bootstrap(&self.stores.open(&s.id)?, &schema)?;
            }
        }

        let mut summary = SyncSummary { at: engine::ms_to_iso(engine::now_ms()), ..Default::default() };
        for s in &remote_stores {
            if !valid_store_id(&s.id) {
                continue;
            }
            summary.stores.push(self.sync_store(&r, &s.id, &s.name, skew)?);
        }
        {
            let mut c = self.cfg.lock().unwrap();
            if let Some(x) = c.remotes.iter_mut().find(|x| x.id == r.id) {
                x.last_sync = Some(summary.at.clone());
            }
        }
        if self.vault_sync_enabled() {
            summary.vault = Some(self.sync_vault(&r, skew)?);
        } else {
            summary.vault = Some(VaultSummary { state: "off".into(), ..Default::default() });
        }
        summary.memos = Some(self.sync_memos(&r)?);
        self.save()?;
        Ok(summary)
    }

    fn sync_memos(&self, r: &Remote) -> Result<MemoSummary, String> {
        let unsupported = || MemoSummary { state: "unsupported".into(), ..Default::default() };
        let Some(path) = self.stores.memos_path() else { return Ok(unsupported()) };
        let store = MemoStore::open(&path)?;
        store.gc(self.now())?;
        let first = !self.remote(&r.id)?.cursors.contains_key("__memos");
        let reply = match self.authed(r, json!({ "op": "memos", "have": store.index()? })) {
            Ok(v) => v,
            // un PC con una versione precedente: le note restano qui, partiranno quando sarà aggiornato
            Err(e) if e.starts_with("operazione sconosciuta") => return Ok(unsupported()),
            Err(e) => return Err(e),
        };
        if reply["state"].as_str() != Some("ok") {
            return Ok(unsupported());
        }
        let device = self.remote(&r.id)?.name;
        let (rep, send, received) = msync::answer(&store, &reply, &device)?;
        let sent = send.len();
        if sent > 0 {
            self.authed(r, json!({ "op": "memos", "push": send, "first": first }))?;
        }
        {
            let mut c = self.cfg.lock().unwrap();
            if let Some(x) = c.remotes.iter_mut().find(|x| x.id == r.id) {
                x.cursors.insert("__memos".into(), Cursor { pushed: engine::ms_to_iso(self.now()), pulled: String::new() });
            }
        }
        if rep.applied + rep.conflicts > 0 {
            self.stores.memos_changed();
        }
        if !first && !rep.touched.is_empty() {
            self.stores.arrived("", &rep.touched);
        }
        Ok(MemoSummary { state: "ok".into(), sent, received, applied: rep.applied, conflicts: rep.conflicts })
    }

    fn sync_vault(&self, r: &Remote, skew: i64) -> Result<VaultSummary, String> {
        let Some(path) = self.stores.vault_path() else {
            return Ok(VaultSummary { state: "unsupported".into(), ..Default::default() });
        };
        let store = VaultStore::open(&path).map_err(|e| e.to_string())?;
        let mine = store.meta().map_err(|e| e.to_string())?;
        // senza un vault qui si riparte da zero, qualunque cosa dicano i cursori
        let cur = if mine.is_some() { self.remote(&r.id)?.cursors.get("__vault").cloned().unwrap_or_default() } else { Cursor::default() };
        let start = self.now();
        let mut items = if mine.is_some() { vsync::collect(&store, &cur.pushed)? } else { vec![] };
        items.iter_mut().for_each(|i| vsync::shift_item(i, skew));
        let sent = items.len();
        let meta = mine.as_ref().map(|m| {
            let mut w = vsync::wire_meta(m);
            vsync::shift_meta(&mut w, skew);
            w
        });
        // il vault si può accendere anche molto dopo l'abbinamento: anche allora il primo scambio porta tutto
        let first = cur.pulled.is_empty();
        let resp = self.authed(r, json!({ "op": "vault", "meta": meta, "items": items, "since": cur.pulled, "first": first }))?;
        let state = resp["state"].as_str().unwrap_or("").to_string();
        if state != "ok" {
            return Ok(VaultSummary { state, sent: 0, received: 0, applied: 0 });
        }
        let mut theirs: Vec<vsync::WireItem> = serde_json::from_value(resp["items"].clone()).map_err(|e| e.to_string())?;
        theirs.iter_mut().for_each(|i| vsync::shift_item(i, -skew));
        let their_meta: Option<vsync::WireMeta> = serde_json::from_value(resp["meta"].clone()).map_err(|e| e.to_string())?;
        let their_meta = their_meta.map(|mut m| {
            vsync::shift_meta(&mut m, -skew);
            m
        });
        let received = theirs.len();
        let rep = vsync::apply_since(&store, their_meta.as_ref(), &theirs, Some(&cur.pushed))?;
        let pulled = resp["cursor"].as_str().and_then(engine::iso_to_ms).map(|v| engine::ms_to_iso(v - MARGIN_MS)).unwrap_or(cur.pulled);
        {
            let mut c = self.cfg.lock().unwrap();
            if let Some(x) = c.remotes.iter_mut().find(|x| x.id == r.id) {
                x.cursors.insert("__vault".into(), Cursor { pushed: engine::ms_to_iso(start - MARGIN_MS), pulled });
            }
        }
        if rep.items > 0 || rep.meta_changed {
            self.stores.vault_changed(rep.meta_changed);
        }
        if !first && !rep.touched.is_empty() {
            self.stores.arrived("", &rep.touched);
        }
        Ok(VaultSummary { state: "ok".into(), sent, received, applied: rep.items })
    }

    fn sync_store(&self, r: &Remote, id: &str, name: &str, skew: i64) -> Result<StoreSummary, String> {
        let cur = self.remote(&r.id)?.cursors.get(id).cloned().unwrap_or_default();
        let mut conn = self.stores.open(id)?;
        engine::ensure(&conn).map_err(|e| e.0)?;
        // il punto di partenza non è mai prima dell'ultimo timbro: se l'orologio è tornato indietro, le modifiche
        // fatte dopo il salto (timbrate in avanti) restano comunque oltre il cursore
        let start = engine::clock_ms(&conn, self.now());
        engine::raise_hlc(&conn, start).map_err(|e| e.0)?;
        let mut mine = engine::collect(&conn, &cur.pushed).map_err(|e| e.0)?;
        engine::shift(&mut mine, skew);
        let sent = mine.len();
        // un set creato dopo l'abbinamento è invece una novità, anche se il suo cursore è vuoto
        let first = r.last_sync.is_none();
        let resp = self.authed(r, json!({ "op": "sync", "store": id, "since": cur.pulled, "changes": mine, "first": first }))?;
        let mut theirs: Vec<Change> = serde_json::from_value(resp["changes"].clone()).map_err(|e| e.to_string())?;
        let received = theirs.len();
        engine::shift(&mut theirs, -skew);
        let rep = engine::apply(&mut conn, &theirs).map_err(|e| e.0)?;
        let pulled = resp["cursor"].as_str().and_then(engine::iso_to_ms).map(|v| engine::ms_to_iso(v - MARGIN_MS)).unwrap_or(cur.pulled);
        {
            let mut c = self.cfg.lock().unwrap();
            if let Some(x) = c.remotes.iter_mut().find(|x| x.id == r.id) {
                x.cursors.insert(id.to_string(), Cursor { pushed: engine::ms_to_iso(start - MARGIN_MS), pulled });
            }
        }
        self.save()?;
        // le lapidi molto vecchie si dimenticano (chi manca da più di 90 giorni va riabbinato da zero)
        let _ = engine::prune_tombstones(&conn, 90);
        if rep.applied + rep.deleted > 0 {
            self.stores.changed(id);
        }
        if !first && !rep.touched.is_empty() {
            self.stores.arrived(id, &rep.touched);
        }
        let tasks = conn.query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0)).unwrap_or(0);
        Ok(StoreSummary { id: id.into(), name: name.into(), sent, received, applied: rep.applied, deleted: rep.deleted, tasks })
    }

    // ----- stato e gestione -----

    pub fn status(&self) -> Status {
        let c = self.cfg.lock().unwrap();
        Status {
            device_id: c.device_id.clone(),
            device_name: c.device_name.clone(),
            server_enabled: c.server_enabled,
            server_port: self.server_port(),
            host: net::local_ip(),
            peers: c.peers.iter().map(|p| json!({ "id": p.id, "name": p.name, "added": p.added, "last_seen": p.last_seen })).collect(),
            remotes: c.remotes.iter().map(|r| json!({ "id": r.id, "name": r.name, "hosts": r.hosts, "port": r.port, "last_sync": r.last_sync })).collect(),
            vault_sync: c.vault_sync,
        }
    }

    pub fn vault_sync_enabled(&self) -> bool {
        self.cfg.lock().unwrap().vault_sync
    }

    pub fn set_vault_sync(&self, on: bool) -> Result<(), String> {
        self.cfg.lock().unwrap().vault_sync = on;
        self.save()
    }

    pub fn set_device_name(&self, name: &str) -> Result<(), String> {
        let n = name.trim();
        if n.is_empty() || n.len() > 60 {
            return Err("nome non valido".into());
        }
        self.cfg.lock().unwrap().device_name = n.to_string();
        self.save()
    }

    /// Sostituisce un nome assegnato in automatico da una versione precedente (poteva uscire uguale
    /// su dispositivi diversi). Un nome scelto dall'utente resta.
    pub fn upgrade_auto_name(&self, old: &[&str], new: &str) -> Result<(), String> {
        {
            let mut c = self.cfg.lock().unwrap();
            if c.device_name == new || !old.contains(&c.device_name.as_str()) {
                return Ok(());
            }
            c.device_name = new.to_string();
        }
        self.save()
    }

    /// Un dispositivo che si era abbinato al nostro server non potrà più sincronizzare.
    pub fn forget_peer(&self, id: &str) -> Result<(), String> {
        self.cfg.lock().unwrap().peers.retain(|p| p.id != id);
        self.save()
    }

    pub fn forget_remote(&self, id: &str) -> Result<(), String> {
        self.cfg.lock().unwrap().remotes.retain(|r| r.id != id);
        self.save()
    }

    /// Prepara (trigger, `updated_at`) il database di un set se la sincronizzazione è in uso.
    pub fn prepare(&self, id: &str) -> Result<(), String> {
        let used = {
            let c = self.cfg.lock().unwrap();
            c.server_enabled || !c.remotes.is_empty() || !c.peers.is_empty()
        };
        if !used {
            return Ok(());
        }
        let conn = self.stores.open(id)?;
        engine::ensure(&conn).map_err(|e| e.0)
    }
}

/// È il primo scambio con questo dispositivo? I telefoni con una versione precedente non lo dicono: allora vale
/// il cursore vuoto.
fn first_exchange(req: &Value) -> bool {
    req["first"].as_bool().unwrap_or_else(|| req["since"].as_str().unwrap_or("").is_empty())
}

const UNREACHABLE: &str = "PC non raggiungibile";

/// Prova gli indirizzi uno dopo l'altro: il primo che risponde vince.
fn call_any(hosts: &[String], port: u16, fp: &str, req: &Value) -> Result<Value, String> {
    let mut errors: Vec<String> = Vec::new();
    for h in hosts {
        match net::request(h, port, fp, req, Duration::from_secs(4)) {
            Ok(v) => return Ok(v),
            Err(e) => errors.push(format!("{h}:{port}: {e}")),
        }
    }
    Err(format!("{UNREACHABLE} ({})", if errors.is_empty() { "nessun indirizzo".to_string() } else { errors.join("; ") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir {
        dir: PathBuf,
        list: Mutex<Vec<StoreInfo>>,
        changed: Mutex<Vec<String>>,
        news: Mutex<Vec<String>>,
    }
    impl Dir {
        fn new(tag: &str) -> Arc<Dir> {
            let dir = std::env::temp_dir().join(format!("toodly-sync-{tag}-{}", rand_hex(6)));
            std::fs::create_dir_all(&dir).unwrap();
            Arc::new(Dir { dir, list: Mutex::new(vec![]), changed: Mutex::new(vec![]), news: Mutex::new(vec![]) })
        }
        fn with_schema(&self, id: &str) {
            self.create(id, id).unwrap();
            self.open(id).unwrap().execute_batch(SCHEMA).unwrap();
        }
    }
    impl Stores for Dir {
        fn list(&self) -> Vec<StoreInfo> {
            self.list.lock().unwrap().clone()
        }
        fn open(&self, id: &str) -> Result<Connection, String> {
            let c = Connection::open(self.dir.join(format!("{id}.db"))).map_err(|e| e.to_string())?;
            c.busy_timeout(Duration::from_secs(5)).ok();
            c.execute_batch("PRAGMA foreign_keys=ON").ok();
            Ok(c)
        }
        fn create(&self, id: &str, name: &str) -> Result<(), String> {
            self.list.lock().unwrap().push(StoreInfo { id: id.into(), name: name.into() });
            Ok(())
        }
        fn changed(&self, id: &str) {
            self.changed.lock().unwrap().push(id.into());
        }
        fn vault_path(&self) -> Option<PathBuf> {
            Some(self.dir.join("vault.db"))
        }
        fn memos_path(&self) -> Option<PathBuf> {
            Some(self.dir.join("memos.db"))
        }
        fn vault_changed(&self, meta_changed: bool) {
            self.changed.lock().unwrap().push(format!("vault:{meta_changed}"));
        }
        fn arrived(&self, store: &str, touched: &[Touched]) {
            self.news.lock().unwrap().extend(touched.iter().map(|t| format!("{store}/{}/{:?}", t.kind, t.what)));
        }
    }

    const SCHEMA: &str = "
        CREATE TABLE lists (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, created_at TEXT);
        CREATE TABLE task_groups (id TEXT PRIMARY KEY NOT NULL, parent_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL, name TEXT, created_at TEXT);
        CREATE TABLE tasks (id TEXT PRIMARY KEY NOT NULL, list_id TEXT REFERENCES lists(id) ON DELETE SET NULL,
            parent_id TEXT REFERENCES tasks(id) ON DELETE CASCADE, group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
            title TEXT NOT NULL, completed INTEGER NOT NULL DEFAULT 0, created_at TEXT, updated_at TEXT);
        CREATE INDEX idx_tasks_list ON tasks(list_id);
        CREATE TABLE notes (id TEXT PRIMARY KEY NOT NULL, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE, body TEXT, created_at TEXT);
        CREATE TABLE filters (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, created_at TEXT);
        CREATE TABLE task_deps (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
            depends_on_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE, created_at TEXT NOT NULL, PRIMARY KEY (task_id, depends_on_id));
        PRAGMA user_version = 3;";

    fn titles(d: &Dir, store: &str) -> Vec<String> {
        let c = d.open(store).unwrap();
        let mut st = c.prepare("SELECT title FROM tasks ORDER BY id").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect()
    }

    /// PC (server) e telefono (client), ognuno con la propria cartella e la propria configurazione.
    fn pair_up() -> (Arc<Dir>, Arc<Service>, Arc<Dir>, Arc<Service>, String) {
        let (pc, ph) = (Dir::new("pc"), Dir::new("phone"));
        let spc = Service::load(pc.dir.join("sync.json"), pc.clone(), "PC").unwrap();
        let sph = Service::load(ph.dir.join("sync.json"), ph.clone(), "Telefono").unwrap();
        let info = spc.pairing_start(Some("127.0.0.1".into())).unwrap();
        let id = sph.pair(&info.payload).unwrap();
        (pc, spc, ph, sph, id)
    }

    /// Il PC riparte su un'altra porta, come quando cambia indirizzo: quelli che il telefono ricorda non rispondono.
    fn move_pc(spc: &Arc<Service>) -> u16 {
        spc.stop_server();
        std::thread::sleep(Duration::from_millis(400));
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        spc.cfg.lock().unwrap().port = free;
        spc.start_server().unwrap()
    }

    #[test]
    fn a_pc_that_moved_is_found_again_and_remembered() {
        let (pc, spc, _ph, sph, id) = pair_up();
        pc.with_schema("main");
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('a','uno')", []).unwrap();
        sph.sync_now(&id).unwrap();
        let port = move_pc(&spc);
        // senza annuncio in rete: errore come prima
        *sph.finder.lock().unwrap() = Arc::new(|_| None);
        assert!(sph.sync_now(&id).unwrap_err().starts_with(UNREACHABLE));
        let wanted = id.clone();
        *sph.finder.lock().unwrap() = Arc::new(move |who| (who == wanted).then(|| (vec!["127.0.0.1".to_string()], port)));
        sph.sync_now(&id).unwrap();
        let r = sph.remote(&id).unwrap();
        assert_eq!(r.port, port);
        assert_eq!(r.hosts[0], "127.0.0.1");
        // anche il solo controllo del collegamento lo ritrova
        let port2 = move_pc(&spc);
        *sph.finder.lock().unwrap() = Arc::new(move |_| Some((vec!["127.0.0.1".to_string()], port2)));
        sph.ping(&id).unwrap();
        assert_eq!(sph.remote(&id).unwrap().port, port2);
    }

    #[test]
    fn an_impostor_on_the_network_is_not_remembered() {
        let (_pc, spc, _ph, sph, id) = pair_up();
        let before = sph.remote(&id).unwrap();
        // un altro PC, con un altro certificato, si annuncia con lo stesso identificativo
        let other = Dir::new("other");
        let fake = Service::load(other.dir.join("sync.json"), other.clone(), "Finto").unwrap();
        fake.cfg.lock().unwrap().port = 0;
        let port = fake.start_server().unwrap();
        spc.stop_server();
        std::thread::sleep(Duration::from_millis(400));
        *sph.finder.lock().unwrap() = Arc::new(move |_| Some((vec!["127.0.0.1".to_string()], port)));
        assert!(sph.ping(&id).is_err());
        let after = sph.remote(&id).unwrap();
        assert_eq!((after.port, after.hosts), (before.port, before.hosts));
    }

    #[test]
    fn pairing_then_first_sync_builds_schema_on_empty_phone() {
        let (pc, _spc, ph, sph, id) = pair_up();
        pc.with_schema("main");
        {
            let c = pc.open("main").unwrap();
            c.execute("INSERT INTO lists(id,name) VALUES('l','Casa')", []).unwrap();
            c.execute("INSERT INTO tasks(id,list_id,title) VALUES('t1','l','Latte')", []).unwrap();
            c.execute("INSERT INTO notes(id,task_id,body) VALUES('n','t1','nota')", []).unwrap();
        }
        let sum = sph.sync_now(&id).unwrap();
        assert_eq!(sum.stores.len(), 1);
        assert_eq!(titles(&ph, "main"), ["Latte"]);
        let v: i64 = ph.open("main").unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 3, "la versione dello schema viaggia col set");
        assert_eq!(ph.changed.lock().unwrap().as_slice(), ["main"], "l'interfaccia viene avvisata");
    }

    #[test]
    fn phone_first_run_set_stays_on_the_phone() {
        // il caso reale: al primo avvio il telefono ha già un suo set, vuoto, con la sola lista predefinita
        let (pc, _spc, ph, sph, id) = pair_up();
        pc.with_schema("main");
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('a','dal PC')", []).unwrap();
        ph.with_schema("d-first");
        ph.open("d-first").unwrap().execute("INSERT INTO lists(id,name) VALUES('g','Generale')", []).unwrap();
        let sum = sph.sync_now(&id).unwrap();
        assert_eq!(pc.list().len(), 1, "il set vuoto del telefono non nasce sul PC");
        assert_eq!(sum.stores.len(), 1);
        assert_eq!((sum.stores[0].id.as_str(), sum.stores[0].tasks), ("main", 1));
        assert_eq!(titles(&ph, "main"), ["dal PC"]);
        // appena ci si scrive qualcosa, viaggia come gli altri
        ph.open("d-first").unwrap().execute("INSERT INTO tasks(id,title) VALUES('b','nuovo')", []).unwrap();
        sph.sync_now(&id).unwrap();
        assert_eq!(titles(&pc, "d-first"), ["nuovo"]);
    }

    #[test]
    fn contacts_and_names_are_tracked() {
        let (_pc, spc, _ph, sph, id) = pair_up();
        let first = spc.status().peers[0]["last_seen"].as_str().unwrap().to_string();
        assert!(!first.is_empty(), "abbinarsi è già un contatto");
        sph.set_device_name("Telefono nuovo").unwrap();
        spc.set_device_name("PC studio").unwrap();
        sph.ping(&id).unwrap();
        assert_eq!(spc.status().peers[0]["name"], "Telefono nuovo");
        assert_eq!(sph.status().remotes[0]["name"], "PC studio");
        spc.stop_server();
        std::thread::sleep(Duration::from_millis(400));
        assert!(sph.ping(&id).unwrap_err().contains("non raggiungibile"));
    }

    #[test]
    fn only_automatic_names_are_upgraded() {
        let (_pc, spc, _ph, _sph, _id) = pair_up();
        spc.upgrade_auto_name(&["PC", "localhost"], "PC casa").unwrap();
        assert_eq!(spc.status().device_name, "PC casa");
        spc.set_device_name("Mio").unwrap();
        spc.upgrade_auto_name(&["PC", "localhost"], "PC casa").unwrap();
        assert_eq!(spc.status().device_name, "Mio");
    }

    #[test]
    fn two_way_sync_and_second_run_is_quiet() {
        let (pc, _spc, ph, sph, id) = pair_up();
        pc.with_schema("main");
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('a','dal PC')", []).unwrap();
        sph.sync_now(&id).unwrap();
        std::thread::sleep(Duration::from_millis(10));
        ph.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('b','dal telefono')", []).unwrap();
        ph.open("main").unwrap().execute("UPDATE tasks SET completed=1 WHERE id='a'", []).unwrap();
        let sum = sph.sync_now(&id).unwrap();
        assert!(sum.stores[0].sent >= 2);
        assert_eq!(titles(&pc, "main"), ["dal PC", "dal telefono"]);
        let done: i64 = pc.open("main").unwrap().query_row("SELECT completed FROM tasks WHERE id='a'", [], |r| r.get(0)).unwrap();
        assert_eq!(done, 1);
        // terza volta: nessun cambiamento nuovo → niente da applicare
        let sum = sph.sync_now(&id).unwrap();
        assert_eq!((sum.stores[0].applied, sum.stores[0].deleted), (0, 0));
    }

    #[test]
    fn only_what_arrives_after_the_first_sync_is_news() {
        let (pc, spc, ph, sph, id) = pair_up();
        let take = |d: &Dir| std::mem::take(&mut *d.news.lock().unwrap());
        pc.with_schema("main");
        ph.with_schema("tel");
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('a','vecchio')", []).unwrap();
        ph.open("tel").unwrap().execute("INSERT INTO tasks(id,title) VALUES('b','vecchio')", []).unwrap();
        spc.set_vault_sync(true).unwrap();
        sph.set_vault_sync(true).unwrap();
        let mut v = vault_of(&pc);
        add_entry(&mut v, "Banca", "2026-01-01T10:00:00.000Z");
        sph.sync_now(&id).unwrap();
        assert!(take(&pc).is_empty() && take(&ph).is_empty(), "il primo scambio porta tutto: non sono novità");
        // dal telefono al PC, dal PC al telefono, un set nuovo e una password
        ph.open("main").unwrap().execute("UPDATE tasks SET title='dal telefono' WHERE id='a'", []).unwrap();
        pc.open("tel").unwrap().execute("INSERT INTO tasks(id,title) VALUES('c','dal PC')", []).unwrap();
        pc.with_schema("nuovo");
        pc.open("nuovo").unwrap().execute("INSERT INTO tasks(id,title) VALUES('d','set nuovo')", []).unwrap();
        add_entry(&mut v, "Posta", &engine::ms_to_iso(engine::now_ms()));
        sph.sync_now(&id).unwrap();
        assert_eq!(take(&pc), ["main/task/Changed"]);
        let mut got = take(&ph);
        got.sort();
        assert_eq!(got, ["/vault/New", "nuovo/task/New", "tel/task/New"]);
        sph.sync_now(&id).unwrap();
        assert!(take(&pc).is_empty() && take(&ph).is_empty(), "un giro senza modifiche tace");
    }

    #[test]
    fn deletes_and_extra_datasets_travel_both_ways() {
        let (pc, _spc, ph, sph, id) = pair_up();
        pc.with_schema("main");
        ph.with_schema("d-phone"); // set che esiste solo sul telefono
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('a','x')", []).unwrap();
        ph.open("d-phone").unwrap().execute("INSERT INTO tasks(id,title) VALUES('p','solo telefono')", []).unwrap();
        sph.sync_now(&id).unwrap();
        assert_eq!(titles(&pc, "d-phone"), ["solo telefono"], "il set del telefono nasce anche sul PC");
        assert_eq!(titles(&ph, "main"), ["x"]);
        std::thread::sleep(Duration::from_millis(10));
        pc.open("main").unwrap().execute("DELETE FROM tasks WHERE id='a'", []).unwrap();
        sph.sync_now(&id).unwrap();
        assert!(titles(&ph, "main").is_empty());
    }

    #[test]
    fn clock_skew_is_compensated() {
        let (pc, _spc, ph, sph, id) = pair_up();
        sph.clock_offset.store(-3_600_000, std::sync::atomic::Ordering::Relaxed); // l'orologio del telefono è un'ora indietro
        pc.with_schema("main");
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title) VALUES('t','originale')", []).unwrap();
        sph.sync_now(&id).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        pc.open("main").unwrap().execute("UPDATE tasks SET title='PC' WHERE id='t'", []).unwrap(); // prima, in tempo reale
        std::thread::sleep(Duration::from_millis(50));
        // poi il telefono: nel tempo reale è più recente, ma il suo orologio lo data un'ora prima
        let skewed = engine::ms_to_iso(engine::now_ms() - 3_600_000);
        ph.open("main").unwrap().execute("UPDATE tasks SET title='telefono', updated_at=?1 WHERE id='t'", [&skewed]).unwrap();
        sph.sync_now(&id).unwrap();
        assert_eq!(titles(&pc, "main"), ["telefono"], "con lo scarto compensato vince la scrittura davvero più recente");
        assert_eq!(titles(&ph, "main"), ["telefono"]);
    }

    #[test]
    fn wrong_or_reused_pairing_code_is_refused() {
        let (pc, ph) = (Dir::new("pc"), Dir::new("phone"));
        let spc = Service::load(pc.dir.join("sync.json"), pc.clone(), "PC").unwrap();
        let sph = Service::load(ph.dir.join("sync.json"), ph.clone(), "Tel").unwrap();
        let sph2 = Service::load(ph.dir.join("sync2.json"), ph.clone(), "Tel2").unwrap();
        let info = spc.pairing_start(Some("127.0.0.1".into())).unwrap();
        // codice manomesso
        let raw = info.payload.strip_prefix("toodly1:").unwrap();
        let mut v: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
        v["c"] = json!("00".repeat(16));
        let bad = format!("toodly1:{}", URL_SAFE_NO_PAD.encode(v.to_string()));
        assert!(sph.pair(&bad).unwrap_err().contains("errato"));
        // codice giusto: funziona una volta sola
        sph.pair(&info.payload).unwrap();
        assert!(sph2.pair(&info.payload).is_err(), "il codice è monouso");
        // impronta sbagliata nel codice: il TLS stesso rifiuta
        let mut w: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
        w["f"] = json!("ab".repeat(32));
        let fake = format!("toodly1:{}", URL_SAFE_NO_PAD.encode(w.to_string()));
        assert!(sph2.pair(&fake).is_err());
        assert!(sph2.pair("roba a caso").is_err());
    }

    #[test]
    fn forgotten_peer_cannot_sync_and_unauthenticated_calls_fail() {
        let (pc, spc, _ph, sph, id) = pair_up();
        pc.with_schema("main");
        sph.sync_now(&id).unwrap();
        let peer = spc.status().peers[0]["id"].as_str().unwrap().to_string();
        spc.forget_peer(&peer).unwrap();
        let e = sph.sync_now(&id).unwrap_err();
        assert!(e.contains("non autorizzato"), "{e}");
        // chiamata senza credenziali
        let fp = spc.fingerprint().unwrap();
        let r = net::request("127.0.0.1", spc.server_port().unwrap(), &fp, &json!({"op":"sync","store":"main","changes":[]}), Duration::from_secs(3)).unwrap();
        assert!(r["error"].is_string());
    }

    #[test]
    fn server_stops_and_restarts() {
        let (pc, spc, _ph, sph, id) = pair_up();
        pc.with_schema("main");
        spc.stop_server();
        std::thread::sleep(Duration::from_millis(400));
        assert!(sph.sync_now(&id).unwrap_err().contains("non raggiungibile"));
        spc.start_server().unwrap();
        sph.sync_now(&id).unwrap();
    }

    #[test]
    fn schema_export_skips_sync_objects() {
        let d = Dir::new("x");
        d.with_schema("m");
        let c = d.open("m").unwrap();
        engine::ensure(&c).unwrap();
        let s = export_schema(&c).unwrap();
        assert!(s.statements.iter().all(|x| !x.contains("_tombstones") && !x.contains("_sync_meta") && !x.contains("TRIGGER")));
        assert!(s.statements.iter().any(|x| x.contains("CREATE TABLE tasks")));
        assert_eq!(s.user_version, 3);
    }

    #[test]
    fn config_survives_reload() {
        let (_pc, spc, _ph, _sph, _id) = pair_up();
        assert!(!spc.status().vault_sync, "predefinito: vault non sincronizzato");
        spc.set_vault_sync(true).unwrap();
        spc.set_device_name("Nome scelto").unwrap();
        let again = Service::load(spc.path.clone(), spc.stores.clone(), "altro").unwrap();
        assert!(again.status().vault_sync, "«sincronizza il vault» si ricorda dopo il riavvio");
        assert_eq!(again.status().device_name, "Nome scelto");
        spc.set_vault_sync(false).unwrap();
        assert!(!Service::load(spc.path.clone(), spc.stores.clone(), "altro").unwrap().status().vault_sync);
        assert_eq!(again.status().device_id, spc.status().device_id);
        assert_eq!(again.status().peers.len(), 1);
        assert_eq!(again.fingerprint().unwrap(), spc.fingerprint().unwrap(), "stesso certificato: gli abbinamenti restano validi");
    }

    #[test]
    fn edits_after_the_clock_went_back_still_sync() {
        let (pc, _spc, ph, sph, id) = pair_up();
        pc.with_schema("main");
        // riga vecchia di un'ora: l'ultimo timbro del telefono dopo il primo giro è ben sotto l'ora attuale
        let old = engine::ms_to_iso(engine::now_ms() - 3_600_000);
        pc.open("main").unwrap().execute("INSERT INTO tasks(id,title,updated_at) VALUES('t','originale',?1)", [&old]).unwrap();
        sph.sync_now(&id).unwrap();
        // il telefono torna indietro di un'ora (orologio riportato a mano) e poi modifica
        sph.clock_offset.store(-3_600_000, std::sync::atomic::Ordering::Relaxed);
        let phone = ph.open("main").unwrap();
        phone.execute("INSERT OR REPLACE INTO _sync_meta(k,v) VALUES('clock_shift_ms','-3600000')", []).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        phone.execute("UPDATE tasks SET title='dal telefono dopo il salto' WHERE id='t'", []).unwrap();
        sph.sync_now(&id).unwrap();
        assert_eq!(titles(&pc, "main"), ["dal telefono dopo il salto"], "la modifica non resta indietro");
        // e l'ordine resta giusto: una modifica successiva del PC vince
        std::thread::sleep(Duration::from_millis(30));
        pc.open("main").unwrap().execute("UPDATE tasks SET title='PC dopo' WHERE id='t'", []).unwrap();
        sph.sync_now(&id).unwrap();
        assert_eq!(titles(&ph, "main"), ["PC dopo"]);
        assert_eq!(titles(&pc, "main"), ["PC dopo"]);
    }

    // ----- vault -----

    fn vault_of(d: &Dir) -> crate::vault::Vault {
        use crate::vault::{crypto::KdfParams, store::Store, Vault};
        let p = d.dir.join("vault.db");
        if p.exists() && Store::open(&p).unwrap().meta().unwrap().is_some() {
            return Vault::open(Store::open(&p).unwrap()).unwrap();
        }
        Vault::create(Store::open(&p).unwrap(), "password-lunga-123", KdfParams::new(8, 1, 1), false, true).unwrap().0
    }

    fn add_entry(v: &mut crate::vault::Vault, title: &str, at: &str) -> String {
        use crate::vault::model::{EntryData, Payload};
        v.save_item(None, Payload::Entry(EntryData { title: title.into(), ..Default::default() }), at).unwrap().id
    }

    fn vault_titles(d: &Dir) -> Vec<String> {
        let mut v = vault_of(d);
        if !v.is_unlocked() {
            v.unlock("password-lunga-123").unwrap();
        }
        let mut t: Vec<String> = v.list_headers().unwrap().into_iter().map(|h| h.title).collect();
        t.sort();
        t
    }

    #[test]
    fn vault_is_not_synced_unless_both_sides_opt_in() {
        let (pc, spc, ph, sph, id) = pair_up();
        let mut v = vault_of(&pc);
        add_entry(&mut v, "Banca", &crate::vault::util::now_iso());
        // spento su entrambi
        assert_eq!(sph.sync_now(&id).unwrap().vault.unwrap().state, "off");
        // acceso solo sul telefono
        sph.set_vault_sync(true).unwrap();
        assert_eq!(sph.sync_now(&id).unwrap().vault.unwrap().state, "remote_off");
        assert!(!ph.dir.join("vault.db").exists() || crate::vault::store::Store::open(&ph.dir.join("vault.db")).unwrap().meta().unwrap().is_none());
        // acceso su entrambi
        spc.set_vault_sync(true).unwrap();
        let s = sph.sync_now(&id).unwrap().vault.unwrap();
        assert_eq!((s.state.as_str(), s.applied > 0), ("ok", true));
        assert_eq!(vault_titles(&ph), ["Banca"]);
        assert!(ph.changed.lock().unwrap().iter().any(|c| c == "vault:true"), "il telefono ha adottato le chiavi");
    }

    #[test]
    fn vault_changes_flow_both_ways_and_deletes_propagate() {
        let (pc, spc, ph, sph, id) = pair_up();
        spc.set_vault_sync(true).unwrap();
        sph.set_vault_sync(true).unwrap();
        let mut v = vault_of(&pc);
        let a = add_entry(&mut v, "Uno", &crate::vault::util::now_iso());
        sph.sync_now(&id).unwrap();
        // il telefono aggiunge, il PC cancella
        let mut pv = vault_of(&ph);
        pv.unlock("password-lunga-123").unwrap();
        add_entry(&mut pv, "Due", &crate::vault::util::now_iso());
        v.delete_item(&a, &crate::vault::util::now_iso()).unwrap();
        sph.sync_now(&id).unwrap();
        assert_eq!(vault_titles(&ph), ["Due"]);
        assert_eq!(vault_titles(&pc), ["Due"]);
        // secondo giro senza modifiche: silenzioso
        let s = sph.sync_now(&id).unwrap().vault.unwrap();
        assert_eq!(s.applied, 0);
    }

    #[test]
    fn two_different_vaults_report_a_conflict_and_discarding_one_fixes_it() {
        let (pc, spc, ph, sph, id) = pair_up();
        spc.set_vault_sync(true).unwrap();
        sph.set_vault_sync(true).unwrap();
        add_entry(&mut vault_of(&pc), "Sul PC", &crate::vault::util::now_iso());
        add_entry(&mut vault_of(&ph), "Sul telefono", &crate::vault::util::now_iso());
        assert_eq!(sph.sync_now(&id).unwrap().vault.unwrap().state, "conflict");
        assert_eq!(vault_titles(&ph), ["Sul telefono"], "nulla è stato toccato");
        crate::vault::store::Store::open(&ph.dir.join("vault.db")).unwrap().wipe().unwrap();
        assert_eq!(sph.sync_now(&id).unwrap().vault.unwrap().state, "ok");
        assert_eq!(vault_titles(&ph), ["Sul PC"]);
    }

    #[test]
    fn notes_travel_both_ways_and_conflicts_reach_both_devices() {
        use crate::memos::{Draft, Store as M};
        let (pc, _spc, ph, sph, id) = pair_up();
        let draft = |id: &str, text: &str| Draft { id: id.into(), body: text.into(), ..Default::default() };
        let mpc = M::open(&pc.dir.join("memos.db")).unwrap();
        let mph = M::open(&ph.dir.join("memos.db")).unwrap();
        mpc.save(draft("a", "dal pc")).unwrap();
        mph.save(draft("b", "dal telefono")).unwrap();
        let sum = sph.sync_now(&id).unwrap().memos.unwrap();
        assert_eq!((sum.state.as_str(), sum.sent, sum.received), ("ok", 1, 1));
        assert_eq!((mpc.list(false).unwrap().len(), mph.list(false).unwrap().len()), (2, 2));
        assert!(ph.news.lock().unwrap().is_empty(), "al primo scambio non è una novità");
        mpc.save(draft("a", "pc di nuovo")).unwrap();
        mph.save(draft("a", "telefono di nuovo")).unwrap();
        let sum = sph.sync_now(&id).unwrap().memos.unwrap();
        assert_eq!(sum.conflicts, 1);
        assert!(mpc.get("a").unwrap().unwrap().conflict.is_some());
        assert_eq!(mph.get("a").unwrap().unwrap().conflict.unwrap().device, "PC");
        assert!(ph.news.lock().unwrap().iter().any(|n| n.starts_with("/memo/")));
        mph.resolve("a", true).unwrap();
        sph.sync_now(&id).unwrap();
        assert!(mpc.get("a").unwrap().unwrap().conflict.is_none());
        assert_eq!(mph.get("a").unwrap().unwrap().memo.body, "pc di nuovo");
    }
}
