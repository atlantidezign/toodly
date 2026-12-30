//! Password manager ("vault") di toodly — nucleo senza dipendenze da Tauri.
//!
//! Progetto e decisioni: docs/DEVELOPER.md §9. In breve: un archivio SQLite separato (`vault.db`),
//! aperto solo da Rust; chiave del vault casuale cifrata dalla master password (Argon2id);
//! ogni voce è un blob XChaCha20-Poly1305 legato alla sua riga; chiavi e segreti restano
//! in memoria Rust solo a vault sbloccato. Il livello dei comandi Tauri (stato globale,
//! auto-lock, clipboard) sta sopra questo modulo.

// TODO: togliere quando i comandi Tauri usano tutto il modulo.
#![allow(dead_code)]

pub mod audit;
pub mod commands;
pub mod crypto;
pub mod csvio;
pub mod error;
pub mod generator;
pub mod model;
pub mod policy;
pub mod store;
pub mod totp;
pub mod util;

use crypto::{Key32, KdfParams};
use error::{Result, VaultError};
use model::{EntryData, HistoryItem, Item, ItemHeader, Payload, HISTORY_MAX, PAYLOAD_FORMAT};
use store::{Meta, RawItem, Store};

/// Versione del formato del vault (campo `format` di `vault_meta`).
pub const VAULT_FORMAT: u32 = 1;

struct Unlocked {
    vault_id: String,
    meta_version: u64,
    vk: Key32,
    enc_key: Key32,
}

/// Quanti giorni si conservano le versioni sostituite dalla sincronizzazione.
pub const OVERWRITTEN_DAYS: i64 = 30;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Overwritten {
    pub seq: i64,
    pub archived_at: String,
    pub header: ItemHeader,
}

pub struct Vault {
    store: Store,
    unlocked: Option<Unlocked>,
}

fn decrypt_raw(u: &Unlocked, raw: &RawItem) -> Result<Item> {
    let pt = crypto::decrypt_item(&u.enc_key, &u.vault_id, &raw.id, raw.fmt, &raw.nonce, &raw.ct)?;
    let payload: Payload = serde_json::from_slice(&pt).map_err(|e| VaultError::Corrupt(format!("item {}: {e}", raw.id)))?;
    Ok(Item { id: raw.id.clone(), created_at: raw.created_at.clone(), updated_at: raw.updated_at.clone(), payload })
}

fn write_item(store: &Store, u: &Unlocked, item: &Item) -> Result<()> {
    let json = zeroize::Zeroizing::new(serde_json::to_vec(&item.payload).map_err(|e| VaultError::Invalid(e.to_string()))?);
    let (nonce, ct) = crypto::encrypt_item(&u.enc_key, &u.vault_id, &item.id, PAYLOAD_FORMAT, &json)?;
    store.put_item(&RawItem { id: item.id.clone(), created_at: item.created_at.clone(), updated_at: item.updated_at.clone(), deleted: false, fmt: PAYLOAD_FORMAT, nonce, ct })
}

fn load_live(store: &Store, u: &Unlocked, id: &str) -> Result<Item> {
    match store.get_item(id)? {
        Some(raw) if !raw.deleted => decrypt_raw(u, &raw),
        _ => Err(VaultError::NotFound),
    }
}

fn load_all(store: &Store, u: &Unlocked) -> Result<Vec<Item>> {
    store.list_items()?.iter().map(|r| decrypt_raw(u, r)).collect()
}

/// `parent` deve essere un gruppo esistente; se `self_id` è un gruppo, non si ammettono cicli.
fn check_parent(store: &Store, u: &Unlocked, self_id: Option<&str>, parent: &Option<String>) -> Result<()> {
    let Some(p) = parent else { return Ok(()) };
    let mut cur = p.clone();
    for _ in 0..1000 {
        if Some(cur.as_str()) == self_id {
            return Err(VaultError::Invalid("group cycle".into()));
        }
        match load_live(store, u, &cur).map_err(|_| VaultError::Invalid("group not found".into()))?.payload {
            Payload::Group(g) => match g.parent_id {
                Some(next) => cur = next,
                None => return Ok(()),
            },
            Payload::Entry(_) => return Err(VaultError::Invalid("parent is not a group".into())),
        }
    }
    Err(VaultError::Invalid("group nesting too deep".into()))
}

fn merge_entry(old: &EntryData, mut new: EntryData, now: &str) -> EntryData {
    // lo storico lo gestisce solo il vault: i client non possono scriverlo
    let mut hist = old.history.clone();
    if !old.password.is_empty() && old.password != new.password {
        hist.insert(0, HistoryItem { password: old.password.clone(), changed_at: now.to_string() });
        hist.truncate(HISTORY_MAX);
    }
    new.history = hist;
    new
}

impl Vault {
    pub fn exists(store: &Store) -> Result<bool> {
        Ok(store.meta()?.is_some())
    }

    /// Crea un vault nuovo (e lo lascia sbloccato). Con `with_recovery` restituisce la chiave di
    /// recupero, da mostrare una sola volta.
    /// `allow_weak`: l'utente ha confermato di voler usare una password sotto la lunghezza consigliata.
    pub fn create(store: Store, password: &str, kdf: KdfParams, with_recovery: bool, allow_weak: bool) -> Result<(Vault, Option<String>)> {
        policy::check_password(password, allow_weak)?;
        if store.meta()?.is_some() {
            return Err(VaultError::AlreadyExists);
        }
        let vault_id = util::new_id();
        let vk = crypto::new_key();
        let kek = crypto::derive_kek(password.as_bytes(), &kdf)?;
        let (wrap_nonce, wrapped_key) = crypto::wrap_vault_key(&kek, &vk, &vault_id, 1)?;
        let (mut rn, mut rw, mut recovery) = (None, None, None);
        if with_recovery {
            let rk = crypto::new_key();
            let (n, w) = crypto::wrap_with_recovery(&rk, &vk, &vault_id)?;
            rn = Some(n);
            rw = Some(w);
            recovery = Some(crypto::recovery_to_string(&rk));
        }
        store.put_meta(&Meta { vault_id: vault_id.clone(), format: VAULT_FORMAT, kdf, wrapped_key, wrap_nonce, recovery_wrapped_key: rw, recovery_nonce: rn, meta_version: 1, dev: false, updated_at: util::now_iso() })?;
        let enc_key = crypto::items_key(&vk);
        Ok((Vault { store, unlocked: Some(Unlocked { vault_id, meta_version: 1, vk, enc_key }) }, recovery))
    }

    /// Apre un vault esistente (resta bloccato).
    pub fn open(store: Store) -> Result<Vault> {
        match store.meta()? {
            None => return Err(VaultError::NotFound),
            Some(m) if m.format > VAULT_FORMAT => return Err(VaultError::Invalid("vault format is newer than this app".into())),
            Some(_) => {}
        }
        Ok(Vault { store, unlocked: None })
    }

    pub fn into_store(self) -> Store {
        self.store
    }

    /// Archivio sottostante (sola lettura/scrittura di righe cifrate: lo usa la sincronizzazione nei test).
    #[cfg(test)]
    pub(crate) fn store_ref(&self) -> &Store {
        &self.store
    }

    /// Vault senza meta (come un telefono che non ha ancora ricevuto nulla); solo per i test.
    #[cfg(test)]
    pub(crate) fn open_empty_for_test() -> Vault {
        Vault { store: Store::open_in_memory().unwrap(), unlocked: None }
    }

    pub fn is_unlocked(&self) -> bool {
        self.unlocked.is_some()
    }

    pub fn lock(&mut self) {
        self.unlocked = None; // le chiavi sono Zeroizing: azzerate al drop
    }

    fn meta(&self) -> Result<Meta> {
        self.store.meta()?.ok_or(VaultError::NotFound)
    }

    fn set_unlocked(&mut self, meta: &Meta, vk: Key32) {
        let enc_key = crypto::items_key(&vk);
        self.unlocked = Some(Unlocked { vault_id: meta.vault_id.clone(), meta_version: meta.meta_version, vk, enc_key });
    }

    pub fn unlock(&mut self, password: &str) -> Result<()> {
        let meta = self.meta()?;
        let kek = crypto::derive_kek(password.as_bytes(), &meta.kdf)?;
        let vk = crypto::unwrap_vault_key(&kek, &meta.wrap_nonce, &meta.wrapped_key, &meta.vault_id, meta.meta_version).ok_or(VaultError::WrongPassword)?;
        self.set_unlocked(&meta, vk);
        Ok(())
    }

    pub fn unlock_with_recovery(&mut self, recovery: &str) -> Result<()> {
        let meta = self.meta()?;
        let (Some(n), Some(w)) = (&meta.recovery_nonce, &meta.recovery_wrapped_key) else {
            return Err(VaultError::Invalid("no recovery key set".into()));
        };
        let rk = crypto::recovery_from_string(recovery).ok_or(VaultError::WrongPassword)?;
        let vk = crypto::unwrap_with_recovery(&rk, n, w, &meta.vault_id).ok_or(VaultError::WrongPassword)?;
        self.set_unlocked(&meta, vk);
        Ok(())
    }

    /// Cambia la master password (serve quella attuale). Le voci non si ricifrano: si ri-cifra solo la chiave del vault.
    pub fn change_password(&mut self, old: &str, new: &str, allow_weak: bool) -> Result<()> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let mut meta = self.meta()?;
        let old_kek = crypto::derive_kek(old.as_bytes(), &meta.kdf)?;
        crypto::unwrap_vault_key(&old_kek, &meta.wrap_nonce, &meta.wrapped_key, &meta.vault_id, meta.meta_version).ok_or(VaultError::WrongPassword)?;
        policy::check_password(new, allow_weak)?;
        meta.kdf = meta.kdf.with_new_salt();
        meta.meta_version += 1;
        let kek = crypto::derive_kek(new.as_bytes(), &meta.kdf)?;
        let (n, w) = crypto::wrap_vault_key(&kek, &u.vk, &meta.vault_id, meta.meta_version)?;
        meta.wrap_nonce = n;
        meta.wrapped_key = w;
        meta.updated_at = util::now_iso();
        self.store.put_meta(&meta)?;
        if let Some(u) = self.unlocked.as_mut() {
            u.meta_version = meta.meta_version;
        }
        Ok(())
    }

    /// Genera (o sostituisce) la chiave di recupero e la restituisce: va mostrata una sola volta.
    pub fn set_recovery(&mut self) -> Result<String> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let mut meta = self.meta()?;
        let rk = crypto::new_key();
        let (n, w) = crypto::wrap_with_recovery(&rk, &u.vk, &meta.vault_id)?;
        meta.recovery_nonce = Some(n);
        meta.recovery_wrapped_key = Some(w);
        // il wrap principale è legato a meta_version e alla password: qui resta invariato
        meta.updated_at = util::now_iso();
        self.store.put_meta(&meta)?;
        Ok(crypto::recovery_to_string(&rk))
    }

    // ------------------------------------------------------------------ voci

    pub fn list_headers(&self) -> Result<Vec<ItemHeader>> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let mut v: Vec<ItemHeader> = load_all(&self.store, u)?.iter().map(Item::header).collect();
        v.sort_by(|a, b| (a.kind != "group", a.title.to_lowercase(), &a.id).cmp(&(b.kind != "group", b.title.to_lowercase(), &b.id)));
        Ok(v)
    }

    /// Segnalazioni sulle password (deboli, riusate, prevedibili): nessun segreto esce da qui.
    pub fn audit(&self, old_before: Option<&str>) -> Result<Vec<audit::Finding>> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let items = load_all(&self.store, u)?;
        let subjects: Vec<audit::Subject> = items
            .iter()
            .filter_map(|i| match &i.payload {
                Payload::Entry(e) => Some(audit::Subject {
                    id: &i.id,
                    title: &e.title,
                    url: &e.url,
                    password: &e.password,
                    since: e.history.first().map_or(i.created_at.as_str(), |h| h.changed_at.as_str()),
                }),
                Payload::Group(_) => None,
            })
            .collect();
        Ok(audit::audit(&subjects, old_before))
    }

    /// Voce completa (con segreti), a richiesta.
    pub fn get_item(&self, id: &str) -> Result<Item> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        load_live(&self.store, u, id)
    }

    /// Crea (`id = None`) o aggiorna una voce o un gruppo. `now` = data ISO dell'operazione.
    pub fn save_item(&mut self, id: Option<&str>, payload: Payload, now: &str) -> Result<Item> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let store = &self.store;
        match &payload {
            Payload::Entry(e) => {
                if e.title.trim().is_empty() {
                    return Err(VaultError::Invalid("title is required".into()));
                }
                if let Some(t) = &e.totp {
                    totp::code_at(t, 0)?;
                }
                check_parent(store, u, None, &e.group_id)?;
            }
            Payload::Group(g) => {
                if g.name.trim().is_empty() {
                    return Err(VaultError::Invalid("group name is required".into()));
                }
                check_parent(store, u, id, &g.parent_id)?;
            }
        }
        let item = match id {
            None => {
                let payload = match payload {
                    Payload::Entry(mut e) => {
                        e.history.clear();
                        Payload::Entry(e)
                    }
                    g => g,
                };
                Item { id: util::new_id(), created_at: now.to_string(), updated_at: now.to_string(), payload }
            }
            Some(id) => {
                let old = load_live(store, u, id)?;
                let payload = match (&old.payload, payload) {
                    (Payload::Entry(o), Payload::Entry(n)) => Payload::Entry(merge_entry(o, n, now)),
                    (Payload::Group(_), Payload::Group(n)) => Payload::Group(n),
                    _ => return Err(VaultError::Invalid("cannot change the kind of an item".into())),
                };
                Item { id: old.id, created_at: old.created_at, updated_at: now.to_string(), payload }
            }
        };
        write_item(store, u, &item)?;
        Ok(item)
    }

    /// Cancella una voce (soft delete: la riga resta come lapide, senza contenuto, per la sincronizzazione).
    /// Cancellando un gruppo, il suo contenuto passa al gruppo genitore.
    pub fn delete_item(&mut self, id: &str, now: &str) -> Result<()> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let store = &self.store;
        let target = load_live(store, u, id)?;
        if let Payload::Group(g) = &target.payload {
            for mut child in load_all(store, u)? {
                let moved = match &mut child.payload {
                    Payload::Entry(e) if e.group_id.as_deref() == Some(id) => {
                        e.group_id = g.parent_id.clone();
                        true
                    }
                    Payload::Group(c) if c.parent_id.as_deref() == Some(id) => {
                        c.parent_id = g.parent_id.clone();
                        true
                    }
                    _ => false,
                };
                if moved {
                    child.updated_at = now.to_string();
                    write_item(store, u, &child)?;
                }
            }
        }
        store.put_item(&RawItem { id: id.to_string(), created_at: target.created_at, updated_at: now.to_string(), deleted: true, fmt: PAYLOAD_FORMAT, nonce: Vec::new(), ct: Vec::new() })
    }

    // ----------------------------------------------- versioni sostituite dalla sincronizzazione

    /// Versioni di voci sostituite da un'altra arrivata con la sincronizzazione (ultimi 30 giorni).
    pub fn list_overwritten(&self) -> Result<Vec<Overwritten>> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let _ = self.store.prune_overwritten(&util::iso_days_ago(OVERWRITTEN_DAYS));
        let mut out = Vec::new();
        for (seq, at, raw) in self.store.list_overwritten()? {
            // una riga che non si decifra non si mostra (resta nel file finché non scade)
            if let Ok(item) = decrypt_raw(u, &raw) {
                out.push(Overwritten { seq, archived_at: at, header: item.header() });
            }
        }
        Ok(out)
    }

    /// Ripristina una versione sostituita come **nuova** voce (non tocca quella attuale); poi la toglie dall'archivio.
    pub fn restore_overwritten(&mut self, seq: i64, now: &str) -> Result<Item> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let raw = self.store.get_overwritten(seq)?.ok_or(VaultError::NotFound)?;
        let old = decrypt_raw(u, &raw)?;
        let payload = match old.payload {
            Payload::Entry(mut e) => {
                e.group_id = e.group_id.filter(|g| load_live(&self.store, u, g).is_ok());
                Payload::Entry(e)
            }
            Payload::Group(mut g) => {
                g.parent_id = g.parent_id.filter(|p| load_live(&self.store, u, p).is_ok());
                Payload::Group(g)
            }
        };
        let item = self.save_item(None, payload, now)?;
        self.store.delete_overwritten(seq)?;
        Ok(item)
    }

    pub fn discard_overwritten(&mut self, seq: i64) -> Result<()> {
        self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        self.store.delete_overwritten(seq)
    }

    /// Codice TOTP corrente di una voce e secondi mancanti al prossimo cambio.
    pub fn totp_code(&self, id: &str, unix_time: u64) -> Result<(String, u32)> {
        match self.get_item(id)?.payload {
            Payload::Entry(EntryData { totp: Some(t), .. }) => totp::code_at(&t, unix_time),
            _ => Err(VaultError::Invalid("entry has no TOTP".into())),
        }
    }
}

#[cfg(test)]
mod tests;
