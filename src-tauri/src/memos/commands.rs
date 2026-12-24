//! Comandi Tauri delle note. Ogni scrittura avvisa le finestre con `memos-changed`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, WebviewWindow};

use super::{Draft, Full, Head, Memo, Saved, Store, FILE};

/// Finestre con una nota aperta: prima di chiuderle si lascia il tempo di salvare.
static EDITING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
const FLUSH_WAIT: Duration = Duration::from_millis(600);

fn editing() -> std::sync::MutexGuard<'static, BTreeSet<String>> {
    EDITING.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
pub fn memo_editing(window: WebviewWindow, open: bool) {
    if open {
        editing().insert(window.label().to_string());
    } else {
        editing().remove(window.label());
    }
}

pub fn is_editing(label: &str) -> bool {
    editing().contains(label)
}

pub fn forget_editing(label: &str) {
    editing().remove(label);
}

/// Chiede alle finestre di salvare la nota aperta, poi (dopo un attimo, su un altro thread) esegue `then`.
/// Senza note aperte `then` parte subito.
pub fn save_then(app: &AppHandle, then: impl FnOnce() + Send + 'static) {
    if editing().is_empty() {
        return then();
    }
    let _ = app.emit("memo-flush", ());
    std::thread::spawn(move || {
        std::thread::sleep(FLUSH_WAIT);
        then();
    });
}

pub fn memos_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::windows::data_file(app, FILE).ok_or("NO_DATA_DIR")?)
}

fn open(app: &AppHandle) -> Result<Store, String> {
    Store::open(&memos_path(app)?)
}

pub fn changed(app: &AppHandle) {
    let _ = app.emit("memos-changed", ());
}

fn write(app: &AppHandle, f: impl FnOnce(&Store) -> Result<bool, String>) -> Result<bool, String> {
    let done = f(&open(app)?)?;
    if done {
        changed(app);
    }
    Ok(done)
}

#[tauri::command]
pub async fn memos_list(app: AppHandle, trash: bool) -> Result<Vec<Head>, String> {
    let s = open(&app)?;
    s.gc(crate::sync::engine::now_ms())?;
    s.list(trash)
}

#[tauri::command]
pub async fn memo_get(app: AppHandle, id: String) -> Result<Option<Full>, String> {
    open(&app)?.get(&id)
}

#[tauri::command]
pub async fn memo_save(app: AppHandle, draft: Draft) -> Result<Saved, String> {
    if draft.id.is_empty() {
        return Err("MEMO_NO_ID".into());
    }
    let saved = open(&app)?.save(draft)?;
    if saved.changed {
        changed(&app);
    }
    Ok(saved)
}

#[tauri::command]
pub async fn memo_trash(app: AppHandle, id: String) -> Result<bool, String> {
    write(&app, |s| s.trash(&id))
}

#[tauri::command]
pub async fn memo_restore(app: AppHandle, id: String) -> Result<bool, String> {
    write(&app, |s| s.restore(&id))
}

#[tauri::command]
pub async fn memo_purge(app: AppHandle, id: String) -> Result<bool, String> {
    write(&app, |s| s.purge(&id))
}

#[tauri::command]
pub async fn memo_resolve(app: AppHandle, id: String, keep_theirs: bool) -> Result<bool, String> {
    write(&app, |s| s.resolve(&id, keep_theirs))
}

#[tauri::command]
pub async fn memos_wipe(app: AppHandle) -> Result<(), String> {
    open(&app)?.wipe()?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn memos_dump(app: AppHandle) -> Result<Vec<Memo>, String> {
    open(&app)?.dump()
}

#[tauri::command]
pub async fn memos_load(app: AppHandle, memos: Vec<Memo>, replace: bool) -> Result<u32, String> {
    let n = open(&app)?.load(&memos, replace)?;
    changed(&app);
    Ok(n)
}

