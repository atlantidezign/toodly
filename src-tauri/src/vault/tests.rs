use super::crypto::KdfParams;
use super::error::VaultError;
use super::model::*;
use super::store::Store;
use super::util::{base32_encode, new_id};
use super::Vault;

const T0: &str = "2026-11-28T10:00:00.000Z";
const T1: &str = "2026-11-28T11:00:00.000Z";

/// Password abbastanza lunga per la politica release: i test funzionano in debug e in release.
const PW: &str = "test-master-password";
const PW2: &str = "another-master-password";

fn kdf() -> KdfParams {
    KdfParams::new(256, 1, 1)
}

fn fresh(pw: &str) -> Vault {
    Vault::create(Store::open_in_memory().unwrap(), pw, kdf(), false, true).unwrap().0
}

fn entry(title: &str, pw: &str) -> Payload {
    Payload::Entry(EntryData { title: title.into(), username: "user".into(), password: pw.into(), ..Default::default() })
}

fn group(name: &str, parent: Option<&str>) -> Payload {
    Payload::Group(GroupData { name: name.into(), parent_id: parent.map(String::from), icon: None })
}

fn entry_of(v: &Vault, id: &str) -> EntryData {
    match v.get_item(id).unwrap().payload {
        Payload::Entry(e) => e,
        _ => panic!("not an entry"),
    }
}

#[test]
fn create_lock_unlock_roundtrip() {
    let mut v = fresh("correct horse battery");
    assert!(v.is_unlocked());
    let id = v.save_item(None, entry("Gmail", "p@ss"), T0).unwrap().id;
    v.lock();
    assert!(!v.is_unlocked());
    assert_eq!(v.unlock("wrong"), Err(VaultError::WrongPassword));
    assert!(!v.is_unlocked());
    v.unlock("correct horse battery").unwrap();
    assert_eq!(entry_of(&v, &id).password, "p@ss");
}

#[test]
fn locked_vault_refuses_everything() {
    let mut v = fresh(PW);
    let id = v.save_item(None, entry("A", "x"), T0).unwrap().id;
    v.lock();
    assert_eq!(v.list_headers(), Err(VaultError::Locked));
    assert_eq!(v.get_item(&id), Err(VaultError::Locked));
    assert_eq!(v.save_item(None, entry("B", "x"), T0), Err(VaultError::Locked));
    assert_eq!(v.delete_item(&id, T0), Err(VaultError::Locked));
    assert_eq!(v.totp_code(&id, 0), Err(VaultError::Locked));
    assert_eq!(v.change_password(PW, PW2, false), Err(VaultError::Locked));
    assert_eq!(v.set_recovery(), Err(VaultError::Locked));
}

#[test]
fn create_twice_is_refused() {
    let v = fresh(PW);
    let store = v.into_store();
    assert_eq!(Vault::create(store, PW, kdf(), false, true).err(), Some(VaultError::AlreadyExists));
}

#[test]
fn weak_password_needs_explicit_confirmation_at_creation() {
    let e = Vault::create(Store::open_in_memory().unwrap(), "short", kdf(), false, false).err();
    assert_eq!(e, Some(VaultError::WeakPassword(super::policy::MIN_LEN)));
    assert!(Vault::create(Store::open_in_memory().unwrap(), "long enough pw!", kdf(), false, false).is_ok());
    // confermata, anche una sola lettera funziona e poi si sblocca
    let mut v = Vault::create(Store::open_in_memory().unwrap(), "a", kdf(), false, true).unwrap().0;
    v.lock();
    v.unlock("a").unwrap();
    // la password vuota non passa mai
    assert!(Vault::create(Store::open_in_memory().unwrap(), "", kdf(), false, true).is_err());
}

#[test]
fn headers_never_contain_secrets() {
    let mut v = fresh(PW);
    v.save_item(
        None,
        Payload::Entry(EntryData {
            title: "Bank".into(),
            username: "alessandro".into(),
            password: "TOP-SECRET-PW".into(),
            notes: "SECRET-NOTE".into(),
            totp: Some(Totp { secret_b32: "JBSWY3DPEHPK3PXP".into(), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() }),
            ..Default::default()
        }),
        T0,
    )
    .unwrap();
    let json = serde_json::to_string(&v.list_headers().unwrap()).unwrap();
    assert!(json.contains("Bank") && json.contains("alessandro"));
    assert!(!json.contains("SECRET") && !json.contains("JBSWY3DP"));
}

#[test]
fn tampered_ciphertext_is_detected() {
    let mut v = fresh(PW);
    let id = v.save_item(None, entry("A", "x"), T0).unwrap().id;
    let mut raw = v.store.get_item(&id).unwrap().unwrap();
    raw.ct[0] ^= 0xff;
    v.store.put_item(&raw).unwrap();
    assert!(matches!(v.get_item(&id), Err(VaultError::Corrupt(_))));
    assert!(matches!(v.list_headers(), Err(VaultError::Corrupt(_))));
}

#[test]
fn swapping_ciphertext_between_rows_is_detected() {
    let mut v = fresh(PW);
    let a = v.save_item(None, entry("A", "pa"), T0).unwrap().id;
    let b = v.save_item(None, entry("B", "pb"), T0).unwrap().id;
    let ra = v.store.get_item(&a).unwrap().unwrap();
    let mut rb = v.store.get_item(&b).unwrap().unwrap();
    rb.ct = ra.ct.clone();
    rb.nonce = ra.nonce.clone();
    v.store.put_item(&rb).unwrap();
    assert!(matches!(v.get_item(&b), Err(VaultError::Corrupt(_))));
    assert_eq!(entry_of(&v, &a).password, "pa");
}

#[test]
fn change_password_keeps_data_and_recovery() {
    let (mut v, rec) = Vault::create(Store::open_in_memory().unwrap(), "old master password", kdf(), true, true).unwrap();
    let rec = rec.unwrap();
    let id = v.save_item(None, entry("A", "secret"), T0).unwrap().id;
    assert_eq!(v.change_password("not the old one", PW2, false), Err(VaultError::WrongPassword));
    v.change_password("old master password", PW2, false).unwrap();
    v.lock();
    assert_eq!(v.unlock("old master password"), Err(VaultError::WrongPassword));
    v.unlock(PW2).unwrap();
    assert_eq!(entry_of(&v, &id).password, "secret");
    // la chiave di recupero resta valida (la chiave del vault non è cambiata)
    v.lock();
    v.unlock_with_recovery(&rec).unwrap();
    assert_eq!(entry_of(&v, &id).password, "secret");
}

#[test]
fn change_password_applies_the_policy_unless_confirmed() {
    let (mut v, _) = Vault::create(Store::open_in_memory().unwrap(), "long enough pw!", kdf(), false, false).unwrap();
    assert!(matches!(v.change_password("long enough pw!", "short", false), Err(VaultError::WeakPassword(_))));
    v.change_password("long enough pw!", "another long password", false).unwrap();
    v.change_password("another long password", "short", true).unwrap();
    v.lock();
    v.unlock("short").unwrap();
}

#[test]
fn recovery_key_unlocks_and_wrong_key_does_not() {
    let (mut v, rec) = Vault::create(Store::open_in_memory().unwrap(), PW, kdf(), true, true).unwrap();
    let rec = rec.unwrap();
    v.lock();
    let wrong = super::crypto::recovery_to_string(&super::crypto::new_key());
    assert_eq!(v.unlock_with_recovery(&wrong), Err(VaultError::WrongPassword));
    assert_eq!(v.unlock_with_recovery("garbage"), Err(VaultError::WrongPassword));
    v.unlock_with_recovery(&rec).unwrap();
    // senza chiave di recupero impostata
    let mut v2 = fresh(PW);
    v2.lock();
    assert!(matches!(v2.unlock_with_recovery(&rec), Err(VaultError::Invalid(_))));
}

#[test]
fn set_recovery_replaces_the_old_key() {
    let (mut v, old) = Vault::create(Store::open_in_memory().unwrap(), PW, kdf(), true, true).unwrap();
    let old = old.unwrap();
    let new = v.set_recovery().unwrap();
    assert_ne!(old, new);
    v.lock();
    assert_eq!(v.unlock_with_recovery(&old), Err(VaultError::WrongPassword));
    v.unlock_with_recovery(&new).unwrap();
    // la master password continua a funzionare
    v.lock();
    v.unlock(PW).unwrap();
}

#[test]
fn update_keeps_created_at_and_records_history() {
    let mut v = fresh(PW);
    let it = v.save_item(None, entry("Site", "one"), T0).unwrap();
    assert_eq!((it.created_at.as_str(), it.updated_at.as_str()), (T0, T0));
    let it2 = v.save_item(Some(&it.id), entry("Site", "two"), T1).unwrap();
    assert_eq!((it2.created_at.as_str(), it2.updated_at.as_str()), (T0, T1));
    let e = entry_of(&v, &it.id);
    assert_eq!(e.password, "two");
    assert_eq!(e.history, vec![HistoryItem { password: "one".into(), changed_at: T1.into() }]);
    // stessa password: lo storico non cresce
    v.save_item(Some(&it.id), entry("Site renamed", "two"), T1).unwrap();
    assert_eq!(entry_of(&v, &it.id).history.len(), 1);
}

#[test]
fn history_is_capped_and_cannot_be_forged_by_clients() {
    let mut v = fresh(PW);
    let id = v.save_item(None, entry("S", "p0"), T0).unwrap().id;
    for i in 1..=12 {
        v.save_item(Some(&id), entry("S", &format!("p{i}")), T1).unwrap();
    }
    let e = entry_of(&v, &id);
    assert_eq!(e.history.len(), HISTORY_MAX);
    assert_eq!(e.history[0].password, "p11"); // la più recente per prima
    // un client che manda uno storico inventato non lo ottiene
    let forged = Payload::Entry(EntryData { title: "S".into(), password: "p12".into(), history: vec![HistoryItem { password: "FORGED".into(), changed_at: T1.into() }], ..Default::default() });
    v.save_item(Some(&id), forged, T1).unwrap();
    assert!(entry_of(&v, &id).history.iter().all(|h| h.password != "FORGED"));
    // e in creazione lo storico parte vuoto
    let forged = Payload::Entry(EntryData { title: "N".into(), history: vec![HistoryItem { password: "FORGED".into(), changed_at: T1.into() }], ..Default::default() });
    let nid = v.save_item(None, forged, T1).unwrap().id;
    assert!(entry_of(&v, &nid).history.is_empty());
}

#[test]
fn validation_errors() {
    let mut v = fresh(PW);
    assert!(matches!(v.save_item(None, entry("   ", "x"), T0), Err(VaultError::Invalid(_))));
    assert!(matches!(v.save_item(None, group("", None), T0), Err(VaultError::Invalid(_))));
    let bad_totp = Payload::Entry(EntryData { title: "t".into(), totp: Some(Totp { secret_b32: "!!".into(), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() }), ..Default::default() });
    assert!(matches!(v.save_item(None, bad_totp, T0), Err(VaultError::Invalid(_))));
    let orphan = Payload::Entry(EntryData { title: "t".into(), group_id: Some(new_id()), ..Default::default() });
    assert!(matches!(v.save_item(None, orphan, T0), Err(VaultError::Invalid(_))));
    assert_eq!(v.get_item("missing"), Err(VaultError::NotFound));
    assert_eq!(v.delete_item("missing", T0), Err(VaultError::NotFound));
    // non si cambia il tipo di una voce
    let g = v.save_item(None, group("G", None), T0).unwrap().id;
    assert!(matches!(v.save_item(Some(&g), entry("x", "y"), T0), Err(VaultError::Invalid(_))));
    // un'entry non può fare da gruppo
    let e = v.save_item(None, entry("E", "p"), T0).unwrap().id;
    let under_entry = Payload::Entry(EntryData { title: "t".into(), group_id: Some(e), ..Default::default() });
    assert!(matches!(v.save_item(None, under_entry, T0), Err(VaultError::Invalid(_))));
}

#[test]
fn groups_nesting_cycles_and_deletion() {
    let mut v = fresh(PW);
    let a = v.save_item(None, group("A", None), T0).unwrap().id;
    let b = v.save_item(None, group("B", Some(&a)), T0).unwrap().id;
    let e = v.save_item(None, Payload::Entry(EntryData { title: "E".into(), group_id: Some(b.clone()), ..Default::default() }), T0).unwrap().id;
    // cicli
    assert!(matches!(v.save_item(Some(&a), group("A", Some(&b)), T0), Err(VaultError::Invalid(_))));
    assert!(matches!(v.save_item(Some(&a), group("A", Some(&a)), T0), Err(VaultError::Invalid(_))));
    // cancellando B, la voce passa ad A
    v.delete_item(&b, T1).unwrap();
    assert_eq!(entry_of(&v, &e).group_id.as_deref(), Some(a.as_str()));
    // cancellando A, la voce resta senza gruppo
    v.delete_item(&a, T1).unwrap();
    assert_eq!(entry_of(&v, &e).group_id, None);
    assert_eq!(v.list_headers().unwrap().len(), 1);
}

#[test]
fn delete_leaves_an_empty_tombstone() {
    let mut v = fresh(PW);
    let id = v.save_item(None, entry("Gone", "TOMBSTONE-PW"), T0).unwrap().id;
    v.delete_item(&id, T1).unwrap();
    assert_eq!(v.get_item(&id), Err(VaultError::NotFound));
    assert!(v.list_headers().unwrap().is_empty());
    let raw = v.store.get_item(&id).unwrap().unwrap();
    assert!(raw.deleted && raw.ct.is_empty() && raw.nonce.is_empty());
    assert_eq!(raw.updated_at, T1);
    // non si aggiorna una voce cancellata
    assert_eq!(v.save_item(Some(&id), entry("Gone", "x"), T1).err(), Some(VaultError::NotFound));
}

#[test]
fn list_headers_sorts_groups_first_then_by_title() {
    let mut v = fresh(PW);
    v.save_item(None, entry("zeta", "x"), T0).unwrap();
    v.save_item(None, entry("Alpha", "x"), T0).unwrap();
    v.save_item(None, group("Mail", None), T0).unwrap();
    let kinds: Vec<_> = v.list_headers().unwrap().iter().map(|h| (h.kind, h.title.clone())).collect();
    assert_eq!(kinds, vec![("group", "Mail".to_string()), ("entry", "Alpha".to_string()), ("entry", "zeta".to_string())]);
}

#[test]
fn totp_code_for_an_entry() {
    let mut v = fresh(PW);
    let t = Totp { secret_b32: base32_encode(b"12345678901234567890"), algo: "SHA1".into(), digits: 6, period: 30, issuer: "X".into() };
    let id = v.save_item(None, Payload::Entry(EntryData { title: "T".into(), totp: Some(t), ..Default::default() }), T0).unwrap().id;
    assert_eq!(v.totp_code(&id, 59).unwrap(), ("287082".to_string(), 1));
    let plain = v.save_item(None, entry("NoTotp", "x"), T0).unwrap().id;
    assert!(matches!(v.totp_code(&plain, 59), Err(VaultError::Invalid(_))));
}

fn tmp_db() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("vaultcore-test-{}.db", new_id()))
}

fn cleanup(p: &std::path::Path) {
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
    }
}

#[test]
fn persists_on_disk_and_file_contains_no_plaintext() {
    let path = tmp_db();
    let id;
    {
        let (mut v, _) = Vault::create(Store::open(&path).unwrap(), "disk master password", kdf(), false, true).unwrap();
        let g = v.save_item(None, group("GROUP-NAME-MARKER", None), T0).unwrap().id;
        id = v
            .save_item(
                None,
                Payload::Entry(EntryData {
                    group_id: Some(g),
                    title: "TITLE-MARKER".into(),
                    username: "USER-MARKER".into(),
                    password: "PASSWORD-MARKER".into(),
                    url: "https://URL-MARKER.example".into(),
                    notes: "NOTES-MARKER".into(),
                    ..Default::default()
                }),
                T0,
            )
            .unwrap()
            .id;
    } // chiusura: il WAL viene riportato nel file principale
    let mut bytes = std::fs::read(&path).unwrap();
    if let Ok(w) = std::fs::read(format!("{}-wal", path.display())) {
        bytes.extend(w);
    }
    let hay = String::from_utf8_lossy(&bytes).into_owned();
    for marker in ["GROUP-NAME-MARKER", "TITLE-MARKER", "USER-MARKER", "PASSWORD-MARKER", "URL-MARKER", "NOTES-MARKER", "disk master password"] {
        assert!(!hay.contains(marker), "{marker} found in the vault file in clear");
    }
    // riapertura
    let mut v = Vault::open(Store::open(&path).unwrap()).unwrap();
    assert!(!v.is_unlocked());
    v.unlock("disk master password").unwrap();
    assert_eq!(entry_of(&v, &id).password, "PASSWORD-MARKER");
    cleanup(&path);
}

#[test]
fn meta_never_stores_the_password_or_vault_key_in_clear() {
    let (v, _) = Vault::create(Store::open_in_memory().unwrap(), "UNIQUE-MASTER-PW", kdf(), true, true).unwrap();
    let m = v.store.meta().unwrap().unwrap();
    let dump = format!("{m:?}");
    assert!(!dump.contains("UNIQUE-MASTER-PW"));
    assert_eq!(m.meta_version, 1);
}

#[test]
fn newer_vault_format_is_refused() {
    let (v, _) = Vault::create(Store::open_in_memory().unwrap(), PW, kdf(), false, true).unwrap();
    let store = v.into_store();
    let mut m = store.meta().unwrap().unwrap();
    m.format = super::VAULT_FORMAT + 1;
    store.put_meta(&m).unwrap();
    assert!(matches!(Vault::open(store).err(), Some(VaultError::Invalid(_))));
}

#[test]
fn open_without_a_vault_is_not_found() {
    assert_eq!(Vault::open(Store::open_in_memory().unwrap()).err(), Some(VaultError::NotFound));
    assert!(!Vault::exists(&Store::open_in_memory().unwrap()).unwrap());
}

/// Misura il tempo di sblocco con i parametri reali: `cargo test --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn measure_production_kdf_time() {
    let t = std::time::Instant::now();
    let (mut v, _) = Vault::create(Store::open_in_memory().unwrap(), "long enough pw!", KdfParams::production(), false, false).unwrap();
    println!("create (1 KDF): {:?}", t.elapsed());
    v.lock();
    let t = std::time::Instant::now();
    v.unlock("long enough pw!").unwrap();
    println!("unlock with production params (64 MiB, t=3, p=1): {:?}", t.elapsed());
}

// ------------------------------------------------------------------ CSV e copia di sicurezza

mod csv_tests {
    use super::*;
    use crate::vault::csvio::{export_csv, parse_csv, validate_backup};

    #[test]
    fn parses_bitwarden_columns() {
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                   Banche/Personale,1,login,Banca,\"riga1\nriga2\",,0,https://bank.example,mario,s3cret,otpauth://totp/Banca?secret=JBSWY3DPEHPK3PXP&issuer=Banca\n";
        let rows = parse_csv(csv).unwrap();
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.folder, vec!["Banche", "Personale"]);
        assert!(r.entry.favorite);
        assert_eq!(r.entry.title, "Banca");
        assert_eq!(r.entry.notes, "riga1\nriga2");
        assert_eq!(r.entry.url, "https://bank.example");
        assert_eq!(r.entry.username, "mario");
        assert_eq!(r.entry.password, "s3cret");
        assert_eq!(r.entry.totp.as_ref().unwrap().issuer, "Banca");
        assert!(!r.totp_ignored);
    }

    #[test]
    fn parses_firefox_and_chrome_style() {
        // Firefox: nessun titolo → si usa il dominio; colonne extra ignorate
        let ff = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\"https://www.example.com/login\",\"ann\",\"pw1\",\"\",\"\",\"{x}\"\n";
        let rows = parse_csv(ff).unwrap();
        assert_eq!(rows[0].entry.title, "example.com");
        assert_eq!(rows[0].entry.username, "ann");
        // Chrome/Edge: name,url,username,password,note
        let ch = "name,url,username,password,note\nSito,https://s.example,bob,pw2,una nota\n";
        let rows = parse_csv(ch).unwrap();
        assert_eq!(rows[0].entry.title, "Sito");
        assert_eq!(rows[0].entry.notes, "una nota");
    }

    #[test]
    fn parses_keepassxc_with_root_and_semicolons() {
        let kp = "\"Group\";\"Title\";\"Username\";\"Password\";\"URL\";\"Notes\";\"TOTP\";\"Expires\"\n\
                  \"Root/Lavoro/VPN\";\"Rete\";\"u\";\"p\";\"\";\"\";\"jbsw y3dp ehpk 3pxp\";\"31/01/2030\"\n\
                  \"Root\";\"Radice\";\"u2\";\"p2\";\"\";\"\";\"non-valido!\";\"\"\n";
        let rows = parse_csv(kp).unwrap();
        assert_eq!(rows[0].folder, vec!["Lavoro", "VPN"]);
        assert_eq!(rows[0].entry.totp.as_ref().unwrap().secret_b32, "JBSWY3DPEHPK3PXP");
        assert_eq!(rows[0].entry.expires_at.as_deref(), Some("2030-01-31"));
        assert!(rows[1].folder.is_empty());
        assert!(rows[1].entry.totp.is_none() && rows[1].totp_ignored);
    }

    #[test]
    fn rejects_unknown_columns() {
        assert!(parse_csv("foo,bar\n1,2\n").is_err());
    }

    #[test]
    fn import_keeps_favorite_and_the_dates_of_the_file() {
        let mut v = fresh(PW);
        let csv = "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\",\"Last Modified\",\"Created\",\"Favorite\"\n\
                   \"Banche\",\"Una\",\"u\",\"p\",\"\",\"\",\"\",\"\",\"2025-03-04 10:20:30\",\"01/02/2024\",\"1\"\n\
                   \"\",\"Due\",\"u\",\"p2\",\"\",\"\",\"\",\"\",\"data sbagliata\",\"2099-01-01\",\"no\"\n";
        let r = v.import_csv(csv, T0).unwrap();
        assert_eq!(r.imported, 2);
        let heads = v.list_headers().unwrap();
        let una = heads.iter().find(|h| h.title == "Una").unwrap();
        assert!(una.favorite);
        let it = v.get_item(&una.id).unwrap();
        assert_eq!(it.updated_at, "2025-03-04T10:20:30.000Z");
        assert_eq!(it.created_at, "2024-02-01T12:00:00.000Z");
        let due = heads.iter().find(|h| h.title == "Due").unwrap();
        assert!(!due.favorite);
        let it = v.get_item(&due.id).unwrap();
        assert_eq!(it.updated_at, T0, "data non valida o nel futuro: si usa quella dell'importazione");
        assert_eq!(it.created_at, T0);
    }

    #[test]
    fn import_creates_groups_and_skips_duplicates() {
        let mut v = fresh(PW);
        let csv = "folder,name,login_username,login_password,login_uri\nA/B,uno,u,p,x\nA/B,uno,u,p,x\nA,due,u,p,x\n,,,,\n";
        let r = v.import_csv(csv, T0).unwrap();
        assert_eq!((r.imported, r.duplicates, r.empty, r.groups_created), (2, 1, 1, 2));
        // un secondo import identico non aggiunge nulla e non ricrea i gruppi
        let r = v.import_csv(csv, T1).unwrap();
        assert_eq!((r.imported, r.duplicates, r.groups_created), (0, 3, 0));
        let h = v.list_headers().unwrap();
        assert_eq!(h.iter().filter(|x| x.kind == "group").count(), 2);
        assert_eq!(h.iter().filter(|x| x.kind == "entry").count(), 2);
    }

    #[test]
    fn export_requires_password_and_roundtrips() {
        let mut v = fresh(PW);
        let g = v.save_item(None, group("Banche", None), T0).unwrap();
        let sub = v.save_item(None, group("Personale", Some(&g.id)), T0).unwrap();
        let mut e = EntryData { title: "Conto, \"principale\"".into(), username: "mario".into(), password: "p;w\"d".into(), url: "https://b.example".into(), notes: "a\nb".into(), favorite: true, group_id: Some(sub.id.clone()), ..Default::default() };
        e.totp = Some(Totp { secret_b32: "JBSWY3DPEHPK3PXP".into(), algo: "SHA256".into(), digits: 8, period: 60, issuer: "Ban ca".into() });
        v.save_item(None, Payload::Entry(e), T0).unwrap();

        assert_eq!(v.export_csv("sbagliata-sbagliata").unwrap_err(), VaultError::WrongPassword);
        let (text, n) = v.export_csv(PW).unwrap();
        assert_eq!(n, 1);
        assert!(text.contains("Banche/Personale"));

        // reimporta in un altro vault: stessi dati, TOTP compreso
        let mut w = fresh(PW2);
        let r = w.import_csv(&text, T1).unwrap();
        assert_eq!((r.imported, r.groups_created), (1, 2));
        let h = w.list_headers().unwrap();
        let id = &h.iter().find(|x| x.kind == "entry").unwrap().id;
        let got = entry_of(&w, id);
        assert_eq!(got.title, "Conto, \"principale\"");
        assert_eq!(got.password, "p;w\"d");
        assert_eq!(got.notes, "a\nb");
        assert!(got.favorite);
        let t = got.totp.unwrap();
        assert_eq!((t.algo.as_str(), t.digits, t.period, t.issuer.as_str()), ("SHA256", 8, 60, "Ban ca"));
    }

    #[test]
    fn export_of_empty_vault_is_header_only() {
        let text = export_csv(&[]).unwrap();
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn locked_vault_cannot_import_or_export() {
        let mut v = fresh(PW);
        v.lock();
        assert_eq!(v.import_csv("name,password\na,b\n", T0).unwrap_err(), VaultError::Locked);
        assert_eq!(v.export_csv(PW).unwrap_err(), VaultError::Locked);
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("toodly-vault-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn backup_is_a_valid_vault_that_opens_with_the_same_password() {
        let path = temp("a.db");
        let src = temp("src.db");
        let store = Store::open(&src).unwrap();
        let (mut v, _) = Vault::create(store, PW, kdf(), false, true).unwrap();
        let id = v.save_item(None, entry("Mail", "pw-1"), T0).unwrap().id;
        v.backup_to(&path).unwrap();
        // sovrascrive senza errori una copia già esistente
        v.backup_to(&path).unwrap();
        validate_backup(&path).unwrap();
        let mut w = Vault::open(Store::open(&path).unwrap()).unwrap();
        w.unlock(PW).unwrap();
        assert_eq!(entry_of(&w, &id).password, "pw-1");
        drop(w);
        drop(v);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&src);
    }

    #[test]
    fn validate_rejects_garbage_and_missing_files() {
        assert!(validate_backup(&temp("missing.db")).is_err());
        let p = temp("garbage.db");
        std::fs::write(&p, b"not a database at all, just text").unwrap();
        assert!(validate_backup(&p).is_err());
        let _ = std::fs::remove_file(&p);
    }
}

#[test]
fn audit_reads_entries_and_dates_the_current_password() {
    let mut v = fresh(PW);
    v.save_item(None, group("G", None), T0).unwrap();
    let a = v.save_item(None, entry("Uno", "abc"), T0).unwrap().id;
    let f = v.audit(None).unwrap();
    assert_eq!(f.len(), 1);
    assert!(f[0].weak && f[0].since == T0);
    v.save_item(Some(&a), entry("Uno", "abd"), T1).unwrap();
    assert_eq!(v.audit(None).unwrap()[0].since, T1);
    v.lock();
    assert_eq!(v.audit(None), Err(VaultError::Locked));
}
