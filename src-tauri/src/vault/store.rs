//! Archivio SQLite del vault (`vault.db`). Aperto solo da Rust: non passa da tauri-plugin-sql.
//! Nel file restano in chiaro soltanto id, date, flag di cancellazione, formato, nonce e
//! parametri KDF; tutto il resto è testo cifrato.

use super::crypto::KdfParams;
use super::error::{Result, VaultError};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub vault_id: String,
    pub format: u32,
    pub kdf: KdfParams,
    pub wrapped_key: Vec<u8>,
    pub wrap_nonce: Vec<u8>,
    pub recovery_wrapped_key: Option<Vec<u8>>,
    pub recovery_nonce: Option<Vec<u8>>,
    pub meta_version: u64,
    /// Creato da una build di sviluppo (password debole possibile): le build release lo rifiutano.
    pub dev: bool,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawItem {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted: bool,
    pub fmt: u32,
    pub nonce: Vec<u8>,
    pub ct: Vec<u8>,
}

pub struct Store {
    conn: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS vault_meta (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  vault_id TEXT NOT NULL,
  format INTEGER NOT NULL,
  kdf TEXT NOT NULL,
  wrapped_key BLOB NOT NULL,
  wrap_nonce BLOB NOT NULL,
  recovery_wrapped_key BLOB,
  recovery_nonce BLOB,
  meta_version INTEGER NOT NULL,
  dev INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS vault_items (
  id TEXT PRIMARY KEY NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  fmt INTEGER NOT NULL,
  nonce BLOB NOT NULL,
  ct BLOB NOT NULL);
-- versions replaced by a different one arriving through sync (kept for a while, restorable after unlocking)
CREATE TABLE IF NOT EXISTS vault_overwritten (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id TEXT NOT NULL,
  archived_at TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  fmt INTEGER NOT NULL,
  nonce BLOB NOT NULL,
  ct BLOB NOT NULL);
";

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store { conn })
    }

    pub fn meta(&self) -> Result<Option<Meta>> {
        let row = self
            .conn
            .query_row(
                "SELECT vault_id, format, kdf, wrapped_key, wrap_nonce, recovery_wrapped_key, recovery_nonce, meta_version, dev, updated_at FROM vault_meta WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, u32>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Vec<u8>>(3)?,
                        r.get::<_, Vec<u8>>(4)?,
                        r.get::<_, Option<Vec<u8>>>(5)?,
                        r.get::<_, Option<Vec<u8>>>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()?;
        match row {
            None => Ok(None),
            Some((vault_id, format, kdf, wrapped_key, wrap_nonce, rwk, rn, mv, dev, updated_at)) => Ok(Some(Meta {
                vault_id,
                format,
                kdf: KdfParams::from_json(&kdf)?,
                wrapped_key,
                wrap_nonce,
                recovery_wrapped_key: rwk,
                recovery_nonce: rn,
                meta_version: u64::try_from(mv).map_err(|_| VaultError::Corrupt("meta_version".into()))?,
                dev: dev != 0,
                updated_at,
            })),
        }
    }

    pub fn put_meta(&self, m: &Meta) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO vault_meta (id, vault_id, format, kdf, wrapped_key, wrap_nonce, recovery_wrapped_key, recovery_nonce, meta_version, dev, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![m.vault_id, m.format, m.kdf.to_json(), m.wrapped_key, m.wrap_nonce, m.recovery_wrapped_key, m.recovery_nonce, m.meta_version as i64, m.dev as i64, m.updated_at],
        )?;
        Ok(())
    }

    fn map_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawItem> {
        Ok(RawItem { id: r.get(0)?, created_at: r.get(1)?, updated_at: r.get(2)?, deleted: r.get::<_, i64>(3)? != 0, fmt: r.get(4)?, nonce: r.get(5)?, ct: r.get(6)? })
    }

    pub fn get_item(&self, id: &str) -> Result<Option<RawItem>> {
        Ok(self
            .conn
            .query_row("SELECT id, created_at, updated_at, deleted, fmt, nonce, ct FROM vault_items WHERE id = ?1", [id], Self::map_item)
            .optional()?)
    }

    /// Voci non cancellate.
    pub fn list_items(&self) -> Result<Vec<RawItem>> {
        let mut st = self.conn.prepare("SELECT id, created_at, updated_at, deleted, fmt, nonce, ct FROM vault_items WHERE deleted = 0 ORDER BY created_at, id")?;
        let rows = st.query_map([], Self::map_item)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Righe (anche cancellate) modificate da `since` in poi: per la sincronizzazione.
    pub fn changed_since(&self, since: &str) -> Result<Vec<RawItem>> {
        let mut st = self.conn.prepare("SELECT id, created_at, updated_at, deleted, fmt, nonce, ct FROM vault_items WHERE updated_at >= ?1 ORDER BY updated_at, id")?;
        let rows = st.query_map([since], Self::map_item)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn begin(&self) -> Result<()> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        Ok(())
    }

    pub fn commit(&self) -> Result<()> {
        self.conn.execute_batch("COMMIT")?;
        Ok(())
    }

    pub fn rollback(&self) {
        let _ = self.conn.execute_batch("ROLLBACK");
    }

    /// Svuota il vault (meta e voci): serve a scartare quello di questo dispositivo quando se ne sceglie un altro.
    pub fn wipe(&self) -> Result<()> {
        self.conn.execute_batch("DELETE FROM vault_items; DELETE FROM vault_meta; DELETE FROM vault_overwritten;")?;
        Ok(())
    }

    /// Conserva la versione di una voce che la sincronizzazione sta per sostituire con un'altra.
    pub fn archive_overwritten(&self, it: &RawItem, at: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO vault_overwritten (item_id, archived_at, created_at, updated_at, fmt, nonce, ct) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![it.id, at, it.created_at, it.updated_at, it.fmt, it.nonce, it.ct],
        )?;
        Ok(())
    }

    /// Versioni sostituite, le più recenti prima: `(seq, archived_at, riga)`.
    pub fn list_overwritten(&self) -> Result<Vec<(i64, String, RawItem)>> {
        let mut st = self.conn.prepare("SELECT seq, archived_at, item_id, created_at, updated_at, fmt, nonce, ct FROM vault_overwritten ORDER BY seq DESC")?;
        let rows = st.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, RawItem { id: r.get(2)?, created_at: r.get(3)?, updated_at: r.get(4)?, deleted: false, fmt: r.get(5)?, nonce: r.get(6)?, ct: r.get(7)? }))
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn get_overwritten(&self, seq: i64) -> Result<Option<RawItem>> {
        Ok(self
            .conn
            .query_row("SELECT item_id, created_at, updated_at, fmt, nonce, ct FROM vault_overwritten WHERE seq = ?1", [seq], |r| {
                Ok(RawItem { id: r.get(0)?, created_at: r.get(1)?, updated_at: r.get(2)?, deleted: false, fmt: r.get(3)?, nonce: r.get(4)?, ct: r.get(5)? })
            })
            .optional()?)
    }

    pub fn delete_overwritten(&self, seq: i64) -> Result<()> {
        self.conn.execute("DELETE FROM vault_overwritten WHERE seq = ?1", [seq])?;
        Ok(())
    }

    /// Dimentica le versioni archiviate prima di `before` (data ISO). Restituisce quante.
    pub fn prune_overwritten(&self, before: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM vault_overwritten WHERE archived_at < ?1", [before])?)
    }

    pub fn put_item(&self, it: &RawItem) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO vault_items (id, created_at, updated_at, deleted, fmt, nonce, ct) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![it.id, it.created_at, it.updated_at, it.deleted as i64, it.fmt, it.nonce, it.ct],
        )?;
        Ok(())
    }

    /// Copia coerente del database in un nuovo file (`VACUUM INTO`): il file di destinazione, se c'è, viene sostituito.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        if path.exists() {
            std::fs::remove_file(path).map_err(|e| VaultError::Storage(e.to_string()))?;
        }
        let p = path.to_str().ok_or_else(|| VaultError::Invalid("path is not valid UTF-8".into()))?;
        self.conn.execute("VACUUM INTO ?1", [p])?;
        Ok(())
    }
}
