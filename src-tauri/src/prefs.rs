//! Piccole preferenze dell'interfaccia salvate anche su file (cartella dati dell'app): la scrittura è
//! immediata, mentre il localStorage della webview può non arrivare su disco se l'app viene chiusa.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

/// Le sole chiavi ammesse (diventano nomi di file).
const KEYS: [&str; 2] = ["vault-view", "sync-every"];
const MAX_LEN: usize = 256 * 1024;

fn file(dir: &Path, key: &str) -> Result<PathBuf, String> {
    if !KEYS.contains(&key) {
        return Err("preferenza sconosciuta".into());
    }
    Ok(dir.join(format!("pref-{key}.json")))
}

fn read(dir: &Path, key: &str) -> Option<String> {
    std::fs::read_to_string(file(dir, key).ok()?).ok()
}

fn write(dir: &Path, key: &str, value: &str) -> Result<(), String> {
    if value.len() > MAX_LEN {
        return Err("preferenza troppo grande".into());
    }
    let path = file(dir, key)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // prima un file temporaneo: un'interruzione a metà non lascia una preferenza troncata
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, value).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn clear(dir: &Path) {
    for k in KEYS {
        if let Ok(p) = file(dir, k) {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// `None`: mai salvata.
#[tauri::command]
pub fn get_local_pref(app: AppHandle, key: String) -> Option<String> {
    read(&dir(&app).ok()?, &key)
}

#[tauri::command]
pub fn set_local_pref(app: AppHandle, key: String, value: String) -> Result<(), String> {
    write(&dir(&app)?, &key, &value)
}

/// «Cancella tutti i dati».
#[tauri::command]
pub fn clear_local_prefs(app: AppHandle) -> Result<(), String> {
    clear(&dir(&app)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("toodly-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn saves_overwrites_and_clears_only_known_keys() {
        let d = tmp();
        assert_eq!(read(&d, "vault-view"), None);
        write(&d, "vault-view", "{\"closed\":[\"a\"]}").unwrap();
        write(&d, "vault-view", "{\"closed\":[]}").unwrap();
        assert_eq!(read(&d, "vault-view").as_deref(), Some("{\"closed\":[]}"));
        assert!(write(&d, "../fuori", "x").is_err());
        assert!(write(&d, "vault-view", &"x".repeat(MAX_LEN + 1)).is_err());
        clear(&d);
        assert_eq!(read(&d, "vault-view"), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
