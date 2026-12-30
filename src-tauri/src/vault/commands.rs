//! Livello Tauri del vault: stato globale, blocco automatico, appunti e comandi per il frontend.
//!
//! Regole: le chiavi e i segreti vivono solo in Rust; l'elenco restituisce solo "intestazioni"
//! senza segreti; la copia negli appunti la fa Rust (con cancellazione automatica); i comandi
//! girano su un thread del pool (`async`) perché Argon2 richiede qualche centinaio di ms.

use super::crypto::KdfParams;
use super::error::{Result as VResult, VaultError};
use super::generator::{self, GenOptions, PhraseOptions};
use super::model::{Item, ItemHeader, Payload, Totp};
use super::store::Store;
use super::csvio;
use super::{policy, totp, util, Vault};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use zeroize::Zeroizing;

/// Evento inviato a tutte le finestre quando il vault si blocca da solo (inattività, tray…).
pub const EVENT_LOCKED: &str = "vault-locked";
/// Evento inviato quando una sincronizzazione ha cambiato il vault.
pub const EVENT_SYNCED: &str = "vault-synced";

const DEFAULT_IDLE_SECS: u64 = 300;
const DEFAULT_CLIPBOARD_SECS: u64 = 30;
const WATCH_INTERVAL: Duration = Duration::from_secs(5);

struct Inner {
    vault: Option<Vault>,
    /// 0 = mai
    idle_secs: u64,
    /// 0 = non cancellare gli appunti
    clipboard_secs: u64,
    last_activity: u64,
    clip_token: u64,
}

pub struct VaultState(Mutex<Inner>);

impl Default for VaultState {
    fn default() -> Self {
        VaultState(Mutex::new(Inner { vault: None, idle_secs: DEFAULT_IDLE_SECS, clipboard_secs: DEFAULT_CLIPBOARD_SECS, last_activity: util::unix_now(), clip_token: 0 }))
    }
}

fn lock_inner(state: &VaultState) -> std::sync::MutexGuard<'_, Inner> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- logica pura (testata)

/// `true` se il vault sbloccato va bloccato per inattività.
pub(crate) fn should_lock(unlocked: bool, idle_secs: u64, last_activity: u64, now: u64) -> bool {
    unlocked && idle_secs > 0 && now.saturating_sub(last_activity) >= idle_secs
}

/// Il timeout è 0 (mai) oppure almeno 15 secondi, al massimo un giorno.
pub(crate) fn clamp_idle(secs: u64) -> u64 {
    if secs == 0 {
        0
    } else {
        secs.clamp(15, 86_400)
    }
}

pub(crate) fn clamp_clipboard(secs: u64) -> u64 {
    if secs == 0 {
        0
    } else {
        secs.clamp(5, 600)
    }
}

/// Valore di un campo di una voce, per la copia negli appunti.
pub(crate) fn field_value(item: &Item, field: &str, unix_time: u64) -> VResult<Zeroizing<String>> {
    let Payload::Entry(e) = &item.payload else {
        return Err(VaultError::Invalid("not an entry".into()));
    };
    let v = match field {
        "password" => e.password.clone(),
        "username" => e.username.clone(),
        "url" => e.url.clone(),
        "notes" => e.notes.clone(),
        "totp" => match &e.totp {
            Some(t) => totp::code_at(t, unix_time)?.0,
            None => return Err(VaultError::Invalid("entry has no TOTP".into())),
        },
        _ => return Err(VaultError::Invalid("unknown field".into())),
    };
    Ok(Zeroizing::new(v))
}

// ---------------------------------------------------------------- accesso al file

pub(crate) fn vault_path(app: &AppHandle) -> std::result::Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(policy::vault_file_name());
    // le vecchie build di sviluppo usavano un altro nome: se c'è solo quel file è il vault dell'utente, lo si adotta
    let legacy = dir.join(policy::LEGACY_DEV_FILE);
    if !path.exists() && legacy.exists() {
        let _ = std::fs::rename(&legacy, &path);
    }
    Ok(path)
}

/// Esegue `f` sul vault (aprendolo se serve) e conta l'operazione come attività.
fn with_vault<R>(app: &AppHandle, state: &VaultState, f: impl FnOnce(&mut Vault) -> VResult<R>) -> std::result::Result<R, String> {
    let mut g = lock_inner(state);
    g.last_activity = util::unix_now();
    if g.vault.is_none() {
        let path = vault_path(app)?;
        if !path.exists() {
            return Err(VaultError::NotFound.into());
        }
        // Vault::open dà NotFound se il file non contiene ancora un vault (es. creato vuoto da una sincronizzazione)
        let vault = Vault::open(Store::open(&path)?)?;
        g.vault = Some(vault);
    }
    let v = g.vault.as_mut().expect("just opened");
    f(v).map_err(String::from)
}

/// Dopo una sincronizzazione che ha toccato il vault: se sono cambiate password/chiavi lo si blocca e lo si
/// riapre dal file; in ogni caso le finestre ricaricano l'elenco.
pub fn after_sync(app: &AppHandle, meta_changed: bool) {
    let state = app.state::<VaultState>();
    if meta_changed {
        let was_unlocked = {
            let mut g = lock_inner(&state);
            let u = g.vault.as_ref().map(|v| v.is_unlocked()).unwrap_or(false);
            g.vault = None;
            u
        };
        if was_unlocked {
            let _ = app.emit(EVENT_LOCKED, ());
        }
    }
    let _ = app.emit(EVENT_SYNCED, ());
}

/// Scarta il vault di questo dispositivo (si sceglie quello dell'altro): vuota il file e lo richiude.
#[tauri::command(async)]
pub fn vault_discard(app: AppHandle, state: State<'_, VaultState>) -> std::result::Result<(), String> {
    let mut g = lock_inner(&state);
    g.vault = None;
    let path = vault_path(&app)?;
    if path.exists() {
        Store::open(&path)?.wipe()?;
    }
    drop(g);
    let _ = app.emit(EVENT_LOCKED, ());
    Ok(())
}

/// Blocca il vault (se aperto) e avvisa le finestre.
pub fn lock_all(app: &AppHandle) {
    let state = app.state::<VaultState>();
    let was_unlocked = {
        let mut g = lock_inner(&state);
        match g.vault.as_mut() {
            Some(v) if v.is_unlocked() => {
                v.lock();
                true
            }
            _ => false,
        }
    };
    if was_unlocked {
        let _ = app.emit(EVENT_LOCKED, ());
    }
}

/// Avvia il controllo periodico dell'inattività (da chiamare una volta in `setup`).
pub fn start_idle_watcher(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(WATCH_INTERVAL);
        let state = app.state::<VaultState>();
        let lock_now = {
            let mut g = lock_inner(&state);
            let Inner { vault, idle_secs, last_activity, .. } = &mut *g;
            match vault.as_mut() {
                Some(v) if should_lock(v.is_unlocked(), *idle_secs, *last_activity, util::unix_now()) => {
                    v.lock();
                    true
                }
                _ => false,
            }
        };
        if lock_now {
            let _ = app.emit(EVENT_LOCKED, ());
        }
    });
}

// ---------------------------------------------------------------- comandi

#[derive(Serialize)]
pub struct Status {
    pub exists: bool,
    pub unlocked: bool,
    /// Build di sviluppo: sono ammesse password deboli (mai in release).
    pub min_password_len: usize,
    pub idle_secs: u64,
    pub clipboard_secs: u64,
}

#[tauri::command(async)]
pub fn vault_status(app: AppHandle, state: State<'_, VaultState>) -> std::result::Result<Status, String> {
    let g = lock_inner(&state);
    let exists = g.vault.is_some() || {
        let p = vault_path(&app)?;
        p.exists() && Store::open(&p)?.meta()?.is_some()
    };
    Ok(Status {
        exists,
        unlocked: g.vault.as_ref().map(|v| v.is_unlocked()).unwrap_or(false),
        min_password_len: policy::MIN_LEN,
        idle_secs: g.idle_secs,
        clipboard_secs: g.clipboard_secs,
    })
}

/// Impostazioni (per dispositivo, tenute dal frontend): blocco per inattività e pulizia appunti.
#[tauri::command(async)]
pub fn vault_configure(state: State<'_, VaultState>, idle_secs: u64, clipboard_secs: u64) {
    let mut g = lock_inner(&state);
    g.idle_secs = clamp_idle(idle_secs);
    g.clipboard_secs = clamp_clipboard(clipboard_secs);
}

/// Segnale di attività dell'utente (mouse, tastiera): rimanda il blocco automatico.
#[tauri::command(async)]
pub fn vault_touch(state: State<'_, VaultState>) {
    lock_inner(&state).last_activity = util::unix_now();
}

#[derive(Serialize)]
pub struct Created {
    /// Chiave di recupero: mostrarla una sola volta.
    pub recovery: Option<String>,
}

#[tauri::command(async)]
pub fn vault_create(app: AppHandle, state: State<'_, VaultState>, password: String, with_recovery: bool, allow_weak: Option<bool>) -> std::result::Result<Created, String> {
    let password = Zeroizing::new(password);
    let allow_weak = allow_weak.unwrap_or(false);
    policy::check_password(&password, allow_weak)?; // prima di creare il file
    let path = vault_path(&app)?;
    let mut g = lock_inner(&state);
    g.last_activity = util::unix_now();
    let store = Store::open(&path)?;
    if Vault::exists(&store)? {
        return Err(VaultError::AlreadyExists.into());
    }
    let (vault, recovery) = Vault::create(store, &password, KdfParams::production(), with_recovery, allow_weak)?;
    g.vault = Some(vault);
    Ok(Created { recovery })
}

#[tauri::command(async)]
pub fn vault_unlock(app: AppHandle, state: State<'_, VaultState>, password: String) -> std::result::Result<(), String> {
    let password = Zeroizing::new(password);
    with_vault(&app, &state, |v| v.unlock(&password))
}

#[tauri::command(async)]
pub fn vault_unlock_recovery(app: AppHandle, state: State<'_, VaultState>, key: String) -> std::result::Result<(), String> {
    let key = Zeroizing::new(key);
    with_vault(&app, &state, |v| v.unlock_with_recovery(&key))
}

#[tauri::command(async)]
pub fn vault_lock(app: AppHandle) {
    lock_all(&app);
}

#[tauri::command(async)]
pub fn vault_change_password(app: AppHandle, state: State<'_, VaultState>, old: String, new: String, allow_weak: Option<bool>) -> std::result::Result<(), String> {
    let (old, new) = (Zeroizing::new(old), Zeroizing::new(new));
    with_vault(&app, &state, |v| v.change_password(&old, &new, allow_weak.unwrap_or(false)))
}

/// Genera una nuova chiave di recupero (sostituisce la precedente): mostrarla una sola volta.
#[tauri::command(async)]
pub fn vault_set_recovery(app: AppHandle, state: State<'_, VaultState>) -> std::result::Result<String, String> {
    with_vault(&app, &state, |v| v.set_recovery())
}

#[tauri::command(async)]
pub fn vault_list(app: AppHandle, state: State<'_, VaultState>) -> std::result::Result<Vec<ItemHeader>, String> {
    with_vault(&app, &state, |v| v.list_headers())
}

#[tauri::command(async)]
pub fn vault_audit(app: AppHandle, state: State<'_, VaultState>, old_before: Option<String>) -> std::result::Result<Vec<super::audit::Finding>, String> {
    with_vault(&app, &state, |v| v.audit(old_before.as_deref()))
}

#[tauri::command(async)]
pub fn vault_get(app: AppHandle, state: State<'_, VaultState>, id: String) -> std::result::Result<Item, String> {
    with_vault(&app, &state, |v| v.get_item(&id))
}

#[tauri::command(async)]
pub fn vault_save(app: AppHandle, state: State<'_, VaultState>, id: Option<String>, payload: Payload) -> std::result::Result<Item, String> {
    with_vault(&app, &state, |v| v.save_item(id.as_deref(), payload, &util::now_iso()))
}

#[tauri::command(async)]
pub fn vault_overwritten_list(app: AppHandle, state: State<'_, VaultState>) -> std::result::Result<Vec<super::Overwritten>, String> {
    with_vault(&app, &state, |v| v.list_overwritten())
}

#[tauri::command(async)]
pub fn vault_overwritten_restore(app: AppHandle, state: State<'_, VaultState>, seq: i64) -> std::result::Result<Item, String> {
    with_vault(&app, &state, |v| v.restore_overwritten(seq, &util::now_iso()))
}

#[tauri::command(async)]
pub fn vault_overwritten_discard(app: AppHandle, state: State<'_, VaultState>, seq: i64) -> std::result::Result<(), String> {
    with_vault(&app, &state, |v| v.discard_overwritten(seq))
}

#[tauri::command(async)]
pub fn vault_delete(app: AppHandle, state: State<'_, VaultState>, id: String) -> std::result::Result<(), String> {
    with_vault(&app, &state, |v| v.delete_item(&id, &util::now_iso()))
}

#[derive(Serialize)]
pub struct TotpCode {
    pub code: String,
    pub seconds_left: u32,
}

#[tauri::command(async)]
pub fn vault_totp(app: AppHandle, state: State<'_, VaultState>, id: String) -> std::result::Result<TotpCode, String> {
    let (code, seconds_left) = with_vault(&app, &state, |v| v.totp_code(&id, util::unix_now()))?;
    Ok(TotpCode { code, seconds_left })
}

/// Copia un campo (`password`, `username`, `url`, `notes`, `totp`) negli appunti, senza passare dal JS.
/// Dopo `clipboard_secs` gli appunti vengono svuotati se contengono ancora quel valore.
#[tauri::command(async)]
pub fn vault_copy(app: AppHandle, state: State<'_, VaultState>, id: String, field: String) -> std::result::Result<(), String> {
    let value = with_vault(&app, &state, |v| field_value(&v.get_item(&id)?, &field, util::unix_now()))?;
    app.clipboard().write_text(value.as_str()).map_err(|e| e.to_string())?;
    let (token, secs) = {
        let mut g = lock_inner(&state);
        g.clip_token += 1;
        (g.clip_token, g.clipboard_secs)
    };
    if secs > 0 {
        let app2 = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(secs));
            let still_ours = lock_inner(&app2.state::<VaultState>()).clip_token == token;
            if still_ours && app2.clipboard().read_text().map(|t| t == value.as_str()).unwrap_or(false) {
                let _ = app2.clipboard().clear();
            }
        });
    }
    Ok(())
}

#[tauri::command(async)]
pub fn vault_generate(options: Option<GenOptions>) -> std::result::Result<String, String> {
    generator::generate(&options.unwrap_or_default()).map_err(String::from)
}

#[tauri::command(async)]
pub fn vault_passphrase(options: Option<PhraseOptions>) -> std::result::Result<String, String> {
    generator::passphrase(&options.unwrap_or_default()).map_err(String::from)
}

#[tauri::command(async)]
pub fn vault_parse_otpauth(uri: String) -> std::result::Result<Totp, String> {
    totp::parse_otpauth(&uri).map_err(String::from)
}

/// Apre l'indirizzo della voce nel browser predefinito (solo http/https).
#[tauri::command(async)]
pub fn vault_open_url(app: AppHandle, state: State<'_, VaultState>, id: String) -> std::result::Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = with_vault(&app, &state, |v| field_value(&v.get_item(&id)?, "url", 0))?;
    let url = url.trim().to_string();
    let full = if url.contains("://") { url } else { format!("https://{url}") };
    let lower = full.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(VaultError::Invalid("only http and https addresses can be opened".into()).into());
    }
    app.opener().open_url(full, None::<&str>).map_err(|e| e.to_string())
}

/// Scrive tutte le voci in un CSV **in chiaro** (formato Bitwarden). Richiede di nuovo la master password.
#[tauri::command(async)]
pub fn vault_export_csv(app: AppHandle, state: State<'_, VaultState>, path: String, password: String) -> std::result::Result<usize, String> {
    let (text, n) = with_vault(&app, &state, |v| v.export_csv(&password))?;
    std::fs::write(&path, text.as_bytes()).map_err(|e| VaultError::Storage(e.to_string()))?;
    Ok(n)
}

/// Importa un CSV (Bitwarden, Chrome, Firefox, KeePass…). Le voci identiche a quelle presenti vengono saltate.
#[tauri::command(async)]
pub fn vault_import_csv(app: AppHandle, state: State<'_, VaultState>, path: String) -> std::result::Result<csvio::ImportReport, String> {
    let meta = std::fs::metadata(&path).map_err(|e| VaultError::Storage(e.to_string()))?;
    if meta.len() > 64 * 1024 * 1024 {
        return Err(VaultError::Invalid("file too large".into()).into());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| VaultError::Invalid(format!("cannot read file: {e}")))?;
    with_vault(&app, &state, |v| v.import_csv(&text, &util::now_iso()))
}

/// Copia di sicurezza del vault (file cifrato): si può fare anche a vault bloccato.
#[tauri::command(async)]
pub fn vault_backup(app: AppHandle, state: State<'_, VaultState>, path: String) -> std::result::Result<(), String> {
    copy_vault(&app, &state, &PathBuf::from(&path))
}

/// Copia il vault (cifrato com'è) in `target`; la usa anche il backup generale (`backup.rs`).
pub(crate) fn copy_vault(app: &AppHandle, state: &VaultState, target: &Path) -> std::result::Result<(), String> {
    let g = lock_inner(state);
    match g.vault.as_ref() {
        Some(v) => v.backup_to(target).map_err(String::from),
        None => {
            let src = vault_path(app)?;
            if !src.exists() {
                return Err(VaultError::NotFound.into());
            }
            Store::open(&src).and_then(|s| s.backup_to(target)).map_err(String::from)
        }
    }
}

/// Ripristina una copia di sicurezza. Senza `replace` funziona solo se non esiste un vault; con `replace`
/// serve il vault sbloccato e quello attuale viene sostituito (poi va sbloccato con la password della copia).
#[tauri::command(async)]
pub fn vault_restore(app: AppHandle, state: State<'_, VaultState>, path: String, replace: bool) -> std::result::Result<(), String> {
    restore_vault(&app, &state, &PathBuf::from(&path), replace)
}

/// `true` se il file contiene un vault. Dopo «Cancella il vault» il file resta ma è vuoto: non conta.
/// Un file illeggibile conta, così non viene sovrascritto senza chiederlo.
fn holds_vault(path: &Path) -> bool {
    path.exists() && !matches!(Store::open(path).and_then(|s| s.meta()), Ok(None))
}

/// Come `vault_restore`; la usa anche il ripristino dal backup generale.
pub(crate) fn restore_vault(app: &AppHandle, state: &VaultState, src: &Path, replace: bool) -> std::result::Result<(), String> {
    csvio::validate_backup(src).map_err(String::from)?;
    let dst = vault_path(app)?;
    {
        let mut g = lock_inner(state);
        if g.vault.is_some() || holds_vault(&dst) {
            if !replace {
                return Err(VaultError::AlreadyExists.into());
            }
            if !g.vault.as_ref().map(|v| v.is_unlocked()).unwrap_or(false) {
                return Err(VaultError::Locked.into());
            }
        }
        // chiude il database attuale prima di sovrascrivere il file
        g.vault = None;
        for ext in ["-wal", "-shm"] {
            let mut name = dst.as_os_str().to_os_string();
            name.push(ext);
            let _ = std::fs::remove_file(PathBuf::from(name));
        }
        let tmp = dst.with_extension("restore.tmp");
        std::fs::copy(src, &tmp).map_err(|e| VaultError::Storage(e.to_string()))?;
        std::fs::rename(&tmp, &dst).map_err(|e| VaultError::Storage(e.to_string()))?;
    }
    let _ = app.emit(EVENT_LOCKED, ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::model::EntryData;

    fn entry_item() -> Item {
        Item {
            id: "1".into(),
            created_at: "c".into(),
            updated_at: "u".into(),
            payload: Payload::Entry(EntryData {
                title: "T".into(),
                username: "alice".into(),
                password: "p@ss".into(),
                url: "https://x.example".into(),
                notes: "a note".into(),
                totp: Some(Totp { secret_b32: util::base32_encode(b"12345678901234567890"), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() }),
                ..Default::default()
            }),
        }
    }

    #[test]
    fn a_wiped_vault_file_does_not_block_a_restore() {
        let dir = std::env::temp_dir().join(format!("toodly-holds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("v.db");
        assert!(!holds_vault(&path), "missing file");
        let (v, _) = Vault::create(Store::open(&path).unwrap(), "prova-password-lunga", KdfParams::new(256, 1, 1), false, true).unwrap();
        drop(v);
        assert!(holds_vault(&path));
        Store::open(&path).unwrap().wipe().unwrap();
        assert!(!holds_vault(&path), "wiped");
        let junk = dir.join("junk.db");
        std::fs::write(&junk, b"not a database at all, just text").unwrap();
        assert!(holds_vault(&junk), "unreadable files are never overwritten silently");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn idle_lock_rules() {
        assert!(!should_lock(false, 300, 0, 10_000), "already locked");
        assert!(!should_lock(true, 0, 0, 10_000), "0 = never");
        assert!(!should_lock(true, 300, 1_000, 1_299));
        assert!(should_lock(true, 300, 1_000, 1_300));
        assert!(should_lock(true, 300, 1_000, 99_999));
        assert!(!should_lock(true, 300, 5_000, 1_000), "clock going backwards must not lock");
    }

    #[test]
    fn settings_are_clamped() {
        assert_eq!(clamp_idle(0), 0);
        assert_eq!(clamp_idle(1), 15);
        assert_eq!(clamp_idle(600), 600);
        assert_eq!(clamp_idle(10_000_000), 86_400);
        assert_eq!(clamp_clipboard(0), 0);
        assert_eq!(clamp_clipboard(1), 5);
        assert_eq!(clamp_clipboard(30), 30);
        assert_eq!(clamp_clipboard(100_000), 600);
    }

    #[test]
    fn copy_fields() {
        let it = entry_item();
        assert_eq!(field_value(&it, "password", 0).unwrap().as_str(), "p@ss");
        assert_eq!(field_value(&it, "username", 0).unwrap().as_str(), "alice");
        assert_eq!(field_value(&it, "url", 0).unwrap().as_str(), "https://x.example");
        assert_eq!(field_value(&it, "notes", 0).unwrap().as_str(), "a note");
        assert_eq!(field_value(&it, "totp", 59).unwrap().as_str(), "287082");
        assert!(matches!(field_value(&it, "nope", 0), Err(VaultError::Invalid(_))));
        let group = Item { id: "g".into(), created_at: "c".into(), updated_at: "u".into(), payload: Payload::Group(Default::default()) };
        assert!(field_value(&group, "password", 0).is_err());
        let mut no_totp = entry_item();
        if let Payload::Entry(e) = &mut no_totp.payload {
            e.totp = None;
        }
        assert!(field_value(&no_totp, "totp", 0).is_err());
    }

    #[test]
    fn generator_options_deserialize_with_defaults() {
        let o: GenOptions = serde_json::from_str(r#"{"length":16,"symbols":false}"#).unwrap();
        assert_eq!((o.length, o.symbols, o.lower), (16, false, true));
    }
}
