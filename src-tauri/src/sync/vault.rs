//! Sincronizzazione del vault: si spostano solo dati cifrati (le voci e la riga `vault_meta`),
//! quindi non serve la master password e il PC può sincronizzare anche a vault bloccato.
//! Regole: per ogni voce vince l'`updated_at` più recente (la cancellazione è una voce con
//! `deleted = 1`); per `vault_meta` vince la `meta_version` più alta (poi `updated_at`).
//! Due vault con `vault_id` diverso non si fondono: si segnala il conflitto.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{Deserialize, Serialize};

use super::engine::{iso_to_ms, ms_to_iso};
use super::news::{self, Touched, What};
use crate::vault::crypto::KdfParams;
use crate::vault::store::{Meta, RawItem, Store};
use crate::vault::VAULT_FORMAT;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WireMeta {
    pub vault_id: String,
    pub format: u32,
    pub kdf: String,
    pub wrapped_key: String,
    pub wrap_nonce: String,
    pub recovery_wrapped_key: Option<String>,
    pub recovery_nonce: Option<String>,
    pub meta_version: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WireItem {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted: bool,
    pub fmt: u32,
    pub nonce: String,
    pub ct: String,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Applied {
    pub items: u32,
    pub meta_changed: bool,
    /// Voci (o gruppi: da cifrati non si distinguono) da segnalare all'utente.
    pub touched: Vec<Touched>,
}

fn dec(s: &str) -> Result<Vec<u8>, String> {
    B64.decode(s).map_err(|_| "dati del vault non validi".to_string())
}

pub fn wire_meta(m: &Meta) -> WireMeta {
    WireMeta {
        vault_id: m.vault_id.clone(),
        format: m.format,
        kdf: m.kdf.to_json(),
        wrapped_key: B64.encode(&m.wrapped_key),
        wrap_nonce: B64.encode(&m.wrap_nonce),
        recovery_wrapped_key: m.recovery_wrapped_key.as_ref().map(|b| B64.encode(b)),
        recovery_nonce: m.recovery_nonce.as_ref().map(|b| B64.encode(b)),
        meta_version: m.meta_version,
        updated_at: m.updated_at.clone(),
    }
}

pub fn unwire_meta(w: &WireMeta) -> Result<Meta, String> {
    Ok(Meta {
        vault_id: w.vault_id.clone(),
        format: w.format,
        kdf: KdfParams::from_json(&w.kdf).map_err(|e| e.to_string())?,
        wrapped_key: dec(&w.wrapped_key)?,
        wrap_nonce: dec(&w.wrap_nonce)?,
        recovery_wrapped_key: w.recovery_wrapped_key.as_deref().map(dec).transpose()?,
        recovery_nonce: w.recovery_nonce.as_deref().map(dec).transpose()?,
        meta_version: w.meta_version,
        dev: false,
        updated_at: w.updated_at.clone(),
    })
}

fn wire_item(i: &RawItem) -> WireItem {
    WireItem { id: i.id.clone(), created_at: i.created_at.clone(), updated_at: i.updated_at.clone(), deleted: i.deleted, fmt: i.fmt, nonce: B64.encode(&i.nonce), ct: B64.encode(&i.ct) }
}

fn unwire_item(w: &WireItem) -> Result<RawItem, String> {
    if w.id.is_empty() || w.id.len() > 80 {
        return Err("dati del vault non validi".into());
    }
    Ok(RawItem { id: w.id.clone(), created_at: w.created_at.clone(), updated_at: w.updated_at.clone(), deleted: w.deleted, fmt: w.fmt, nonce: dec(&w.nonce)?, ct: dec(&w.ct)? })
}

/// Sposta l'orologio dei timestamp (scarto tra i due dispositivi).
pub fn shift_item(w: &mut WireItem, skew_ms: i64) {
    if skew_ms != 0 {
        if let Some(ms) = iso_to_ms(&w.updated_at) {
            w.updated_at = ms_to_iso(ms + skew_ms);
        }
    }
}

pub fn shift_meta(w: &mut WireMeta, skew_ms: i64) {
    if skew_ms != 0 {
        if let Some(ms) = iso_to_ms(&w.updated_at) {
            w.updated_at = ms_to_iso(ms + skew_ms);
        }
    }
}

/// Le voci modificate da `since` in poi.
pub fn collect(store: &Store, since: &str) -> Result<Vec<WireItem>, String> {
    Ok(store.changed_since(since).map_err(|e| e.to_string())?.iter().map(wire_item).collect())
}

/// `true` se `a` è più «forte» di `b` (deve vincere).
fn meta_wins(a: &Meta, b: &Meta) -> bool {
    let key = |m: &Meta| (m.meta_version, iso_to_ms(&m.updated_at).unwrap_or(0), m.wrapped_key.clone());
    key(a) > key(b)
}

fn item_wins(a: &RawItem, b: &RawItem) -> bool {
    let key = |i: &RawItem| (iso_to_ms(&i.updated_at).unwrap_or(0), i.deleted, i.nonce.clone(), i.ct.clone());
    key(a) > key(b)
}

/// Incorpora quanto ricevuto. I due vault devono avere lo stesso `vault_id` (o questo non averne).
#[cfg(test)]
pub fn apply(store: &Store, meta: Option<&WireMeta>, items: &[WireItem]) -> Result<Applied, String> {
    apply_since(store, meta, items, None)
}

/// Come `apply`. Con `baseline = Some(t)` (l'ultimo scambio con questo dispositivo) una voce modificata qui **dopo** `t`
/// e poi sostituita da una versione diversa arrivata dall'altro lato (cioè una modifica concorrente) non si perde:
/// la versione sostituita finisce in `vault_overwritten`, ancora cifrata, e si può ripristinare dopo lo sblocco.
pub fn apply_since(store: &Store, meta: Option<&WireMeta>, items: &[WireItem], baseline: Option<&str>) -> Result<Applied, String> {
    let mut out = Applied::default();
    let local = store.meta().map_err(|e| e.to_string())?;
    let incoming = meta.map(unwire_meta).transpose()?;
    if let Some(m) = &incoming {
        if m.format > VAULT_FORMAT {
            return Err("il vault è in un formato più nuovo: aggiornare l'app".into());
        }
        if let Some(l) = &local {
            if l.vault_id != m.vault_id {
                return Err("vault diversi".into());
            }
        }
    }
    let raws = items.iter().map(unwire_item).collect::<Result<Vec<_>, _>>()?;
    if local.is_none() && incoming.is_none() && !raws.is_empty() {
        return Err("voci senza vault".into());
    }
    store.begin().map_err(|e| e.to_string())?;
    let mut run = || -> Result<(), String> {
        if let Some(m) = &incoming {
            if local.as_ref().map(|l| meta_wins(m, l)).unwrap_or(true) {
                store.put_meta(m).map_err(|e| e.to_string())?;
                out.meta_changed = true;
            }
        }
        for r in &raws {
            let old = store.get_item(&r.id).map_err(|e| e.to_string())?;
            if old.as_ref().map(|l| item_wins(r, l)).unwrap_or(true) {
                match &old {
                    _ if r.deleted => news::touch(&mut out.touched, news::VAULT, &r.id, What::Deleted),
                    Some(l) if !l.deleted && l.ct == r.ct => {}
                    Some(l) if !l.deleted => news::touch(&mut out.touched, news::VAULT, &r.id, What::Changed),
                    _ => news::touch(&mut out.touched, news::VAULT, &r.id, What::New),
                }
                if let (Some(base), Some(l)) = (baseline, &old) {
                    if !l.deleted && l.ct != r.ct && l.updated_at.as_str() > base {
                        store.archive_overwritten(l, &ms_to_iso(super::engine::now_ms())).map_err(|e| e.to_string())?;
                    }
                }
                store.put_item(r).map_err(|e| e.to_string())?;
                out.items += 1;
            }
        }
        Ok(())
    };
    match run() {
        Ok(()) => store.commit().map_err(|e| e.to_string())?,
        Err(e) => {
            store.rollback();
            return Err(e);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::crypto::KdfParams;
    use crate::vault::model::{EntryData, Payload};
    use crate::vault::Vault;

    fn cheap() -> KdfParams {
        KdfParams::new(8, 1, 1)
    }

    fn new_vault(pw: &str) -> Vault {
        Vault::create(Store::open_in_memory().unwrap(), pw, cheap(), false, true).unwrap().0
    }

    fn entry(title: &str) -> Payload {
        Payload::Entry(EntryData { title: title.into(), ..Default::default() })
    }

    fn peek(v: &Vault) -> Vec<String> {
        let mut t: Vec<String> = v.list_headers().unwrap().into_iter().map(|h| h.title).collect();
        t.sort();
        t
    }

    /// Un giro completo tra due vault, come fanno client e server.
    fn round(a: &mut Vault, b: &mut Vault, since_a: &str, since_b: &str) {
        let (sa, sb) = (a.store_ref(), b.store_ref());
        let to_b = collect(sa, since_a).unwrap();
        let ma = sa.meta().unwrap().map(|m| wire_meta(&m));
        apply(sb, ma.as_ref(), &to_b).unwrap();
        let to_a = collect(sb, since_b).unwrap();
        let mb = sb.meta().unwrap().map(|m| wire_meta(&m));
        apply(sa, mb.as_ref(), &to_a).unwrap();
    }

    #[test]
    fn empty_side_adopts_the_other_and_unlocks_with_the_same_password() {
        let mut pc = new_vault("pc-password-123");
        pc.save_item(None, entry("Banca"), &crate::vault::util::now_iso()).unwrap();
        let mut ph = Vault::open_empty_for_test();
        round(&mut pc, &mut ph, "", "");
        ph.unlock("pc-password-123").unwrap();
        assert_eq!(peek(&ph), ["Banca"]);
    }

    #[test]
    fn edits_and_deletes_travel_and_the_later_write_wins() {
        let mut pc = new_vault("pw-pw-pw-pw-1");
        let t0 = "2026-01-01T10:00:00.000Z";
        let id = pc.save_item(None, entry("Uno"), t0).unwrap().id;
        let mut ph = Vault::open_empty_for_test();
        round(&mut pc, &mut ph, "", "");
        ph.unlock("pw-pw-pw-pw-1").unwrap();
        // il telefono rinomina più tardi, il PC cancella prima: vince il telefono
        ph.save_item(Some(&id), entry("Uno bis"), "2026-01-01T12:00:00.000Z").unwrap();
        pc.delete_item(&id, "2026-01-01T11:00:00.000Z").unwrap();
        round(&mut pc, &mut ph, "", "");
        assert_eq!(peek(&ph), ["Uno bis"]);
        assert_eq!(peek(&pc), ["Uno bis"]);
        // ora il PC cancella dopo: la cancellazione si propaga
        pc.delete_item(&id, "2026-01-01T13:00:00.000Z").unwrap();
        round(&mut pc, &mut ph, "", "");
        assert!(peek(&ph).is_empty());
    }

    #[test]
    fn concurrent_edit_keeps_the_overwritten_version_and_it_can_be_restored() {
        let mut pc = new_vault("pw-pw-pw-pw-9");
        let id = pc.save_item(None, entry("Banca"), "2026-01-01T10:00:00.000Z").unwrap().id;
        let mut ph = Vault::open_empty_for_test();
        round(&mut pc, &mut ph, "", "");
        ph.unlock("pw-pw-pw-pw-9").unwrap();
        let base = "2026-01-01T10:30:00.000Z"; // ultimo scambio
        // un aggiornamento normale (nessuna modifica locale dopo lo scambio) non archivia nulla
        ph.save_item(Some(&id), entry("Banca 2"), "2026-01-01T10:40:00.000Z").unwrap();
        let from_ph = collect(ph.store_ref(), base).unwrap();
        apply_since(pc.store_ref(), None, &from_ph, Some(base)).unwrap();
        assert!(pc.store_ref().list_overwritten().unwrap().is_empty());
        // modifica concorrente: il PC cambia dopo lo scambio, il telefono dopo ancora e vince
        let base2 = "2026-01-01T10:50:00.000Z";
        pc.save_item(Some(&id), entry("Banca PC"), "2026-01-01T11:00:00.000Z").unwrap();
        ph.save_item(Some(&id), entry("Banca telefono"), "2026-01-01T12:00:00.000Z").unwrap();
        let from_ph = collect(ph.store_ref(), base2).unwrap();
        apply_since(pc.store_ref(), None, &from_ph, Some(base2)).unwrap();
        assert_eq!(peek(&pc), ["Banca telefono"]);
        let kept = pc.list_overwritten().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].header.title, "Banca PC");
        // ripristino come voce nuova: la attuale resta
        pc.restore_overwritten(kept[0].seq, "2026-01-01T13:00:00.000Z").unwrap();
        assert_eq!(peek(&pc), ["Banca PC", "Banca telefono"]);
        assert!(pc.list_overwritten().unwrap().is_empty());
    }

    #[test]
    fn overwritten_versions_can_be_discarded_and_expire() {
        let mut pc = new_vault("pw-pw-pw-pw-8");
        let id = pc.save_item(None, entry("A"), "2026-01-01T10:00:00.000Z").unwrap().id;
        let raw = pc.store_ref().get_item(&id).unwrap().unwrap();
        pc.store_ref().archive_overwritten(&raw, "2020-01-01T00:00:00.000Z").unwrap();
        pc.store_ref().archive_overwritten(&raw, &crate::vault::util::now_iso()).unwrap();
        let list = pc.list_overwritten().unwrap(); // quella del 2020 è scaduta
        assert_eq!(list.len(), 1);
        pc.discard_overwritten(list[0].seq).unwrap();
        assert!(pc.list_overwritten().unwrap().is_empty());
    }

    #[test]
    fn news_tell_new_changed_and_deleted_entries() {
        let mut pc = new_vault("pw-pw-pw-pw-7");
        let ph = Vault::open_empty_for_test();
        let send = |pc: &Vault, ph: &Vault| {
            let m = pc.store_ref().meta().unwrap().map(|m| wire_meta(&m));
            let r = apply(ph.store_ref(), m.as_ref(), &collect(pc.store_ref(), "").unwrap()).unwrap();
            r.touched.into_iter().map(|t| t.what).collect::<Vec<_>>()
        };
        let id = pc.save_item(None, entry("Banca"), "2026-01-01T10:00:00.000Z").unwrap().id;
        assert_eq!(send(&pc, &ph), [What::New]);
        assert!(send(&pc, &ph).is_empty());
        pc.save_item(Some(&id), entry("Banca 2"), "2026-01-01T11:00:00.000Z").unwrap();
        assert_eq!(send(&pc, &ph), [What::Changed]);
        pc.delete_item(&id, "2026-01-01T12:00:00.000Z").unwrap();
        assert_eq!(send(&pc, &ph), [What::Deleted]);
    }

    #[test]
    fn password_change_on_one_side_reaches_the_other() {
        let mut pc = new_vault("vecchia-password-1");
        let mut ph = Vault::open_empty_for_test();
        round(&mut pc, &mut ph, "", "");
        pc.change_password("vecchia-password-1", "nuova-password-22", false).unwrap();
        round(&mut pc, &mut ph, "", "");
        assert!(ph.unlock("vecchia-password-1").is_err());
        ph.unlock("nuova-password-22").unwrap();
    }

    #[test]
    fn different_vaults_are_refused_and_nothing_changes() {
        let a = new_vault("aaaa-aaaa-aaaa-1");
        let b = new_vault("bbbb-bbbb-bbbb-1");
        let ma = a.store_ref().meta().unwrap().map(|m| wire_meta(&m));
        let before = b.store_ref().meta().unwrap().unwrap();
        assert!(apply(b.store_ref(), ma.as_ref(), &[]).is_err());
        assert_eq!(b.store_ref().meta().unwrap().unwrap(), before);
    }

    #[test]
    fn resending_is_harmless_and_a_bad_packet_changes_nothing() {
        let mut pc = new_vault("pw-pw-pw-pw-2");
        pc.save_item(None, entry("X"), &crate::vault::util::now_iso()).unwrap();
        let mut ph = Vault::open_empty_for_test();
        round(&mut pc, &mut ph, "", "");
        let m = pc.store_ref().meta().unwrap().map(|m| wire_meta(&m));
        let items = collect(pc.store_ref(), "").unwrap();
        let again = apply(ph.store_ref(), m.as_ref(), &items).unwrap();
        assert_eq!(again, Applied::default());
        let mut bad = items.clone();
        bad[0].ct = "!!non-base64!!".into();
        assert!(apply(ph.store_ref(), m.as_ref(), &bad).is_err());
    }

    #[test]
    fn newer_format_is_refused() {
        let pc = new_vault("pw-pw-pw-pw-3");
        let mut m = wire_meta(&pc.store_ref().meta().unwrap().unwrap());
        m.format = VAULT_FORMAT + 1;
        let ph = Vault::open_empty_for_test();
        assert!(apply(ph.store_ref(), Some(&m), &[]).is_err());
    }

    #[test]
    fn clock_shift_moves_timestamps() {
        let mut w = WireItem { id: "a".into(), created_at: "x".into(), updated_at: "2026-01-01T10:00:00.000Z".into(), deleted: false, fmt: 1, nonce: String::new(), ct: String::new() };
        shift_item(&mut w, 5_000);
        assert_eq!(w.updated_at, "2026-01-01T10:00:05.000Z");
    }
}
