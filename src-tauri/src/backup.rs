//! Esportazione / importazione dei dati in un unico file ZIP. Ogni parte (todo, password, note, app) è facoltativa.
//!
//! Struttura dello ZIP:
//!   manifest.json                       metadati, layout delle finestre, preferenze locali
//!   memos.json                          le note (se ci sono)
//!   vault.db                            copia cifrata del vault password (se scelta)
//!   workspaces/<id>.json                dump di tutte le tabelle di uno spazio dati (finestra)
//!   attachments/<id>/<allegato>/<nome>  file allegati

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

use crate::vault::commands::{copy_vault, restore_vault, VaultState};

/// Nome della copia cifrata del vault dentro lo ZIP.
const VAULT_ENTRY: &str = "vault.db";

#[derive(Deserialize)]
pub struct WorkspaceDump {
    pub id: String,
    pub data: String,
}

#[derive(Deserialize)]
pub struct AttachmentRef {
    pub ws: String,
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct BackupContent {
    pub manifest: String,
    /// le note (`memos.json`), se il backup le contiene
    pub memos: Option<String>,
    /// il backup contiene la copia cifrata del vault
    pub vault: bool,
    pub workspaces: Vec<WorkspaceOut>,
}

#[derive(Serialize)]
pub struct WorkspaceOut {
    pub id: String,
    pub data: String,
}

#[derive(Deserialize)]
pub struct ExtractRef {
    pub ws: String,
    pub id: String,
    pub task_id: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct Extracted {
    pub id: String,
    pub path: String,
    pub size: u64,
}

fn safe_part(s: &str) -> String {
    let c: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
        .collect();
    let c = c.trim_matches('.').to_string();
    if c.is_empty() { "_".into() } else { c }
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() { "allegato".into() } else { cleaned }
}

fn attachments_root(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("attachments");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn zip_opts() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)
}

/// File temporaneo nella cartella dell'app (mai accanto al backup), eliminato all'uscita con gli eventuali file di SQLite.
struct TempVault(PathBuf);

impl TempVault {
    fn new(app: &AppHandle) -> Result<Self, String> {
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        Ok(TempVault(dir.join(format!("vault-zip-{stamp}.tmp"))))
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        for ext in ["", "-wal", "-shm", "-journal"] {
            let mut name = self.0.as_os_str().to_os_string();
            name.push(ext);
            let _ = std::fs::remove_file(PathBuf::from(name));
        }
    }
}

/// `vault`: aggiunge la copia del vault, cifrata com'è (si può fare anche a vault bloccato).
#[tauri::command]
pub async fn export_zip(
    app: AppHandle,
    vault_state: State<'_, VaultState>,
    dest: String,
    manifest: String,
    workspaces: Vec<WorkspaceDump>,
    attachments: Vec<AttachmentRef>,
    memos: Option<String>,
    vault: bool,
) -> Result<u32, String> {
    // prima la copia del vault: se non riesce non resta uno zip a metà
    let vault = if vault {
        let tmp = TempVault::new(&app)?;
        copy_vault(&app, &vault_state, &tmp.0)?;
        Some(std::fs::read(&tmp.0).map_err(|e| e.to_string())?)
    } else {
        None
    };
    write_zip(dest, manifest, workspaces, attachments, memos, vault)
}

/// La cartella esiste su questo computer? (ripristino delle impostazioni del backup automatico)
#[tauri::command]
pub async fn folder_exists(path: String) -> bool {
    Path::new(&path).is_dir()
}

/// Ripristina il vault contenuto in un backup, con le stesse regole di `vault_restore`.
#[tauri::command]
pub async fn restore_backup_vault(app: AppHandle, vault_state: State<'_, VaultState>, path: String, replace: bool) -> Result<(), String> {
    let bytes = read_vault_entry(&path)?;
    let tmp = TempVault::new(&app)?;
    std::fs::write(&tmp.0, bytes).map_err(|e| e.to_string())?;
    restore_vault(&app, &vault_state, &tmp.0, replace)
}

fn read_vault_entry(path: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "BAD_ZIP".to_string())?;
    let mut f = zip.by_name(VAULT_ENTRY).map_err(|_| format!("MISSING_FILE:{VAULT_ENTRY}"))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn write_zip(
    dest: String,
    manifest: String,
    workspaces: Vec<WorkspaceDump>,
    attachments: Vec<AttachmentRef>,
    memos: Option<String>,
    vault: Option<Vec<u8>>,
) -> Result<u32, String> {
    let file = std::fs::File::create(&dest).map_err(|e| format!("impossibile creare il file: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let o = zip_opts();
    zip.start_file("manifest.json", o).map_err(|e| e.to_string())?;
    zip.write_all(manifest.as_bytes()).map_err(|e| e.to_string())?;
    for w in &workspaces {
        zip.start_file(format!("workspaces/{}.json", safe_part(&w.id)), o).map_err(|e| e.to_string())?;
        zip.write_all(w.data.as_bytes()).map_err(|e| e.to_string())?;
    }
    if let Some(m) = &memos {
        zip.start_file("memos.json", o).map_err(|e| e.to_string())?;
        zip.write_all(m.as_bytes()).map_err(|e| e.to_string())?;
    }
    if let Some(v) = &vault {
        zip.start_file(VAULT_ENTRY, o).map_err(|e| e.to_string())?;
        zip.write_all(v).map_err(|e| e.to_string())?;
    }
    let mut n = 0u32;
    for a in &attachments {
        let Ok(bytes) = std::fs::read(&a.path) else { continue }; // file mancante: si salta
        let entry = format!("attachments/{}/{}/{}", safe_part(&a.ws), safe_part(&a.id), safe_name(&a.name));
        zip.start_file(entry, o).map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
        n += 1;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(n)
}

/// Elimina i backup automatici (`toodly-auto-*.zip`) più vecchi, tenendo gli ultimi `keep`.
#[tauri::command]
pub async fn prune_backups(dir: String, keep: u32) -> Result<u32, String> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let is_auto = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with("toodly-auto-") && n.ends_with(".zip"))
            .unwrap_or(false);
        if !is_auto {
            continue;
        }
        if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
            files.push((modified, path));
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut removed = 0u32;
    for (_, path) in files.into_iter().skip(keep as usize) {
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

fn read_entry(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<String, String> {
    let mut f = zip.by_name(name).map_err(|_| format!("MISSING_FILE:{name}"))?;
    let mut s = String::new();
    f.read_to_string(&mut s).map_err(|e| e.to_string())?;
    Ok(s)
}

/// Legge e valida lo ZIP: restituisce manifest e dump di ogni spazio dati.
#[tauri::command]
pub async fn read_backup(path: String) -> Result<BackupContent, String> {
    let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "BAD_ZIP".to_string())?;
    let manifest = read_entry(&mut zip, "manifest.json").map_err(|_| "NOT_BACKUP".to_string())?;
    let v: serde_json::Value = serde_json::from_str(&manifest).map_err(|_| "BAD_MANIFEST".to_string())?;
    if v.get("app").and_then(|x| x.as_str()) != Some("toodly") {
        return Err("NOT_BACKUP".into());
    }
    // Prima cosa: la versione del formato di esportazione. La 2 è la 1 più le note: si usa solo se ce ne sono,
    // così una versione precedente di toodly rifiuta il file invece di perderle in silenzio. La 3 può non avere
    // i set di dati o avere il vault: chi non la conosce deve rifiutarla, o «Sovrascrivi» cancellerebbe tutto.
    let version = v.get("formatVersion").and_then(|x| x.as_u64());
    match version {
        Some(1) => read_v1(&mut zip, manifest, &v),
        Some(2) => {
            let memos = read_entry(&mut zip, "memos.json")?;
            Ok(BackupContent { memos: Some(memos), ..read_v1(&mut zip, manifest, &v)? })
        }
        Some(3) => {
            let has = |zip: &zip::ZipArchive<std::fs::File>, name: &str| zip.file_names().any(|n| n == name);
            let memos = if has(&zip, "memos.json") { Some(read_entry(&mut zip, "memos.json")?) } else { None };
            let vault = has(&zip, VAULT_ENTRY);
            Ok(BackupContent { memos, vault, ..read_v1(&mut zip, manifest, &v)? })
        }
        Some(n) => Err(format!("UNSUPPORTED_VERSION:{n}")),
        None => Err("NO_VERSION".into()),
    }
}

/// Lettore di manifest e set di dati (uguali in tutte le versioni).
fn read_v1(zip: &mut zip::ZipArchive<std::fs::File>, manifest: String, v: &serde_json::Value) -> Result<BackupContent, String> {
    let ids: Vec<String> = v
        .get("workspaces")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|i| i.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let mut workspaces = Vec::new();
    for id in ids {
        let data = read_entry(zip, &format!("workspaces/{}.json", safe_part(&id)))?;
        workspaces.push(WorkspaceOut { id, data });
    }
    Ok(BackupContent { manifest, memos: None, vault: false, workspaces })
}

/// Estrae gli allegati dallo ZIP nella cartella allegati dell'app (<task>/<nome>).
#[tauri::command]
pub async fn extract_attachments(app: AppHandle, path: String, items: Vec<ExtractRef>) -> Result<Vec<Extracted>, String> {
    let root = attachments_root(&app)?;
    let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for it in items {
        let entry = format!("attachments/{}/{}/{}", safe_part(&it.ws), safe_part(&it.id), safe_name(&it.name));
        let Ok(mut f) = zip.by_name(&entry) else { continue };
        let mut bytes = Vec::new();
        if f.read_to_end(&mut bytes).is_err() {
            continue;
        }
        let dir = root.join(safe_part(&it.task_id));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = safe_name(&it.name);
        let mut dest = dir.join(&name);
        if dest.exists() {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            dest = dir.join(format!("{stamp}-{name}"));
        }
        if std::fs::write(&dest, &bytes).is_ok() {
            out.push(Extracted { id: it.id, path: path_string(&dest), size: bytes.len() as u64 });
        }
    }
    Ok(out)
}

fn path_string(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_zip() {
        let dir = std::env::temp_dir().join(format!("toodly-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let att = dir.join("nota.txt");
        std::fs::write(&att, b"ciao").unwrap();
        let zip_path = dir.join("b.zip").to_string_lossy().to_string();
        let manifest = r#"{"app":"toodly","formatVersion":1,"workspaces":["d-1"]}"#.to_string();
        let n = write_zip(
            zip_path.clone(),
            manifest,
            vec![WorkspaceDump { id: "d-1".into(), data: r#"{"tasks":[]}"#.into() }],
            vec![AttachmentRef { ws: "d-1".into(), id: "a1".into(), name: "nota.txt".into(), path: att.to_string_lossy().to_string() }],
            None,
            None,
        )
        .unwrap();
        assert_eq!(n, 1);
        let back = tauri::async_runtime::block_on(read_backup(zip_path.clone())).unwrap();
        assert_eq!(back.workspaces.len(), 1);
        assert_eq!(back.workspaces[0].id, "d-1");
        assert!(back.workspaces[0].data.contains("tasks"));
        // con le note il formato è il 2 e tornano indietro
        let with_notes = dir.join("n.zip").to_string_lossy().to_string();
        let manifest2 = r#"{"app":"toodly","formatVersion":2,"workspaces":[]}"#.to_string();
        write_zip(with_notes.clone(), manifest2, vec![], vec![], Some("[{}]".into()), None).unwrap();
        assert_eq!(tauri::async_runtime::block_on(read_backup(with_notes)).unwrap().memos.as_deref(), Some("[{}]"));
        // formato 3: solo il vault, che torna identico; senza vault lo si dice
        let read = |p: &str| tauri::async_runtime::block_on(read_backup(p.to_string())).unwrap();
        let only_vault = dir.join("v.zip").to_string_lossy().to_string();
        let manifest3 = r#"{"app":"toodly","formatVersion":3,"workspaces":[]}"#.to_string();
        write_zip(only_vault.clone(), manifest3.clone(), vec![], vec![], None, Some(vec![1, 2, 3])).unwrap();
        let back = read(&only_vault);
        assert!(back.vault && back.memos.is_none() && back.workspaces.is_empty());
        assert_eq!(read_vault_entry(&only_vault).unwrap(), vec![1, 2, 3]);
        let only_notes = dir.join("o.zip").to_string_lossy().to_string();
        write_zip(only_notes.clone(), manifest3, vec![], vec![], Some("[{}]".into()), None).unwrap();
        let back = read(&only_notes);
        assert!(!back.vault && back.memos.as_deref() == Some("[{}]"));
        assert_eq!(read_vault_entry(&only_notes).unwrap_err(), "MISSING_FILE:vault.db");
        // un formato futuro si rifiuta
        let future = dir.join("f.zip").to_string_lossy().to_string();
        write_zip(future.clone(), r#"{"app":"toodly","formatVersion":4,"workspaces":[]}"#.into(), vec![], vec![], None, None).unwrap();
        assert!(matches!(tauri::async_runtime::block_on(read_backup(future)), Err(e) if e == "UNSUPPORTED_VERSION:4"));
        // zip non toodly
        let bad = dir.join("bad.zip").to_string_lossy().to_string();
        std::fs::write(&bad, b"non e uno zip").unwrap();
        assert!(tauri::async_runtime::block_on(read_backup(bad)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
