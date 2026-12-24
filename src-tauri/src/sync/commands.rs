//! Comandi Tauri della sincronizzazione e collegamento con i set di dati dell'app.

use std::sync::Arc;
use std::time::Duration;

use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager, State};

use super::news::{Item, Key, News, Touched};
use super::service::{PairingInfo, Service, Status, StoreInfo, Stores, SyncSummary};
use crate::windows;

pub struct SyncState(pub Arc<Service>);

/// Novità non ancora viste; esiste anche se la sincronizzazione non è disponibile.
pub struct NewsState(News);

/// Le finestre rileggono l'elenco; `added` sono gli elementi appena arrivati (vuoto: qualcosa è stato visto o tolto).
fn emit_news(app: &AppHandle, added: &[Item]) {
    let _ = app.emit("news-changed", added);
}

/// I set di dati dell'app: registro in `datasets.json`, file SQLite nella cartella di configurazione.
struct AppStores(AppHandle);

impl Stores for AppStores {
    fn list(&self) -> Vec<StoreInfo> {
        windows::dataset_list(&self.0).into_iter().map(|(id, name)| StoreInfo { id, name }).collect()
    }
    fn open(&self, id: &str) -> Result<Connection, String> {
        let path = windows::db_path(&self.0, id).ok_or("set di dati non valido")?;
        let c = Connection::open(path).map_err(|e| e.to_string())?;
        c.busy_timeout(Duration::from_secs(8)).map_err(|e| e.to_string())?;
        c.execute_batch("PRAGMA foreign_keys = ON").map_err(|e| e.to_string())?;
        Ok(c)
    }
    fn create(&self, id: &str, name: &str) -> Result<(), String> {
        windows::register_dataset(&self.0, id, name)
    }
    fn changed(&self, id: &str) {
        let _ = self.0.emit("sync-applied", id);
    }
    fn vault_path(&self) -> Option<std::path::PathBuf> {
        crate::vault::commands::vault_path(&self.0).ok()
    }
    fn vault_changed(&self, meta_changed: bool) {
        crate::vault::commands::after_sync(&self.0, meta_changed);
    }
    fn arrived(&self, store: &str, touched: &[Touched]) {
        let (added, changed) = self.0.state::<NewsState>().0.arrived(store, touched, &super::engine::ms_to_iso(super::engine::now_ms()));
        if changed {
            emit_news(&self.0, &added);
        }
    }
    fn memos_path(&self) -> Option<std::path::PathBuf> {
        crate::memos::commands::memos_path(&self.0).ok()
    }
    fn memos_changed(&self) {
        crate::memos::commands::changed(&self.0);
    }
    fn peer_seen(&self, id: &str, name: &str, paired: bool) {
        let _ = self.0.emit("sync-peer", serde_json::json!({ "id": id, "name": name, "paired": paired }));
    }
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default().trim().to_string()
}

#[cfg(target_os = "android")]
fn phone_model() -> String {
    std::process::Command::new("/system/bin/getprop")
        .arg("ro.product.model")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(not(target_os = "android"))]
fn phone_model() -> String {
    String::new()
}

/// Nome predefinito: dice che genere di dispositivo è, più il modello del telefono o il nome del computer.
fn default_device_name(english: bool) -> String {
    let (kind, detail) = if cfg!(mobile) { (if english { "Phone" } else { "Telefono" }, phone_model()) } else { ("PC", host_name()) };
    let detail = if detail.eq_ignore_ascii_case("localhost") { String::new() } else { detail };
    let mut name = format!("{kind} {detail}").trim().to_string();
    while name.len() > 60 {
        name.pop();
    }
    name
}

/// I nomi che le versioni precedenti assegnavano da sole.
fn old_auto_names() -> Vec<String> {
    let mut v = vec!["localhost".to_string(), if cfg!(mobile) { "Telefono".into() } else { "PC".into() }];
    let host = host_name();
    if !host.is_empty() {
        v.push(host);
    }
    v
}

/// Da chiamare in `setup`: carica la configurazione e, sul PC, riavvia il server se era attivo.
pub fn init(app: &AppHandle) {
    let Ok(dir) = app.path().app_data_dir() else {
        app.manage(NewsState(News::load(std::env::temp_dir().join("toodly-news.json"))));
        app.manage(None::<SyncState>);
        return;
    };
    // prima del server: una richiesta può arrivare subito
    app.manage(NewsState(News::load(dir.join("news.json"))));
    let english = std::fs::read_to_string(dir.join("lang.txt")).map(|s| s.trim() == "en").unwrap_or(false);
    let name = default_device_name(english);
    match Service::load(dir.join("sync.json"), Arc::new(AppStores(app.clone())), &name) {
        Ok(svc) => {
            let old = old_auto_names();
            if let Err(e) = svc.upgrade_auto_name(&old.iter().map(String::as_str).collect::<Vec<_>>(), &name) {
                eprintln!("sync: nome del dispositivo non aggiornato: {e}");
            }
            #[cfg(desktop)]
            if svc.server_enabled() {
                if let Err(e) = svc.start_server() {
                    eprintln!("sync: server non avviato: {e}");
                }
            }
            app.manage(Some(SyncState(svc)));
        }
        Err(e) => {
            eprintln!("sync: configurazione non caricata: {e}");
            app.manage(None::<SyncState>);
        }
    }
}

fn svc(state: &State<'_, Option<SyncState>>) -> Result<Arc<Service>, String> {
    state.as_ref().map(|s| s.0.clone()).ok_or_else(|| "sincronizzazione non disponibile".to_string())
}

#[tauri::command]
pub fn sync_status(state: State<'_, Option<SyncState>>) -> Result<Status, String> {
    Ok(svc(&state)?.status())
}

#[tauri::command]
pub fn sync_set_server(state: State<'_, Option<SyncState>>, enabled: bool) -> Result<(), String> {
    if cfg!(mobile) {
        return Err("Il telefono si collega al PC: il server si attiva solo sul PC.".into());
    }
    svc(&state)?.set_server_enabled(enabled)
}

#[tauri::command]
pub fn sync_pairing_start(state: State<'_, Option<SyncState>>, host: Option<String>) -> Result<PairingInfo, String> {
    if cfg!(mobile) {
        return Err("L'abbinamento si avvia dal PC.".into());
    }
    let s = svc(&state)?;
    let info = s.pairing_start(host)?;
    Ok(info)
}

#[tauri::command]
pub fn sync_pairing_cancel(state: State<'_, Option<SyncState>>) -> Result<(), String> {
    svc(&state)?.pairing_cancel();
    Ok(())
}

#[tauri::command]
pub async fn sync_pair(state: State<'_, Option<SyncState>>, payload: String) -> Result<String, String> {
    let s = svc(&state)?;
    tauri::async_runtime::spawn_blocking(move || s.pair(&payload)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sync_now(state: State<'_, Option<SyncState>>, remote: String) -> Result<SyncSummary, String> {
    let s = svc(&state)?;
    tauri::async_runtime::spawn_blocking(move || s.sync_now(&remote)).await.map_err(|e| e.to_string())?
}

/// Verifica che il PC abbinato risponda (senza sincronizzare).
#[tauri::command]
pub async fn sync_ping(state: State<'_, Option<SyncState>>, remote: String) -> Result<(), String> {
    let s = svc(&state)?;
    tauri::async_runtime::spawn_blocking(move || s.ping(&remote)).await.map_err(|e| e.to_string())?
}

/// Acceso/spento il vault nella sincronizzazione (va acceso su entrambi i dispositivi).
#[tauri::command]
pub fn sync_set_vault(state: State<'_, Option<SyncState>>, enabled: bool) -> Result<(), String> {
    svc(&state)?.set_vault_sync(enabled)
}

#[tauri::command]
pub fn sync_forget_peer(state: State<'_, Option<SyncState>>, id: String) -> Result<(), String> {
    svc(&state)?.forget_peer(&id)
}

#[tauri::command]
pub fn sync_forget_remote(state: State<'_, Option<SyncState>>, id: String) -> Result<(), String> {
    svc(&state)?.forget_remote(&id)
}

#[tauri::command]
pub fn sync_set_device_name(state: State<'_, Option<SyncState>>, name: String) -> Result<(), String> {
    svc(&state)?.set_device_name(&name)
}

/// Le novità da guardare; quelle dei set che non esistono più si dimenticano.
#[tauri::command]
pub fn news_list(app: AppHandle, state: State<'_, NewsState>) -> Vec<Item> {
    let sets = windows::dataset_list(&app);
    state.0.retain(|i| i.store.is_empty() || sets.iter().any(|(id, _)| *id == i.store));
    state.0.list()
}

#[tauri::command]
pub fn news_seen(app: AppHandle, state: State<'_, NewsState>, keys: Vec<Key>) {
    if state.0.seen(&keys) {
        emit_news(&app, &[]);
    }
}

/// Dimentica tutte le novità, o solo quelle di un tipo.
#[tauri::command]
pub fn news_clear(app: AppHandle, state: State<'_, NewsState>, kind: Option<String>) {
    if state.0.retain(|i| kind.as_ref().is_some_and(|k| *k != i.kind)) {
        emit_news(&app, &[]);
    }
}

/// Il frontend la chiama dopo aver creato/aggiornato lo schema di un set: installa i trigger se la sincronizzazione è in uso.
#[tauri::command]
pub fn sync_prepare(state: State<'_, Option<SyncState>>, store: String) -> Result<(), String> {
    match state.as_ref() {
        Some(s) => s.0.prepare(&store),
        None => Ok(()),
    }
}
