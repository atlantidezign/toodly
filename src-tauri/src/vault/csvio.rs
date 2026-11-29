//! Importazione ed esportazione CSV e copia di sicurezza del vault.
//!
//! Importazione: le colonne si riconoscono dal nome dell'intestazione (Bitwarden, Chrome/Edge,
//! Firefox, KeePass/KeePassXC e sinonimi comuni). Esportazione: formato compatibile con Bitwarden,
//! **in chiaro** — il frontend la chiede solo dopo aver richiesto di nuovo la master password.

use super::error::{Result, VaultError};
use super::model::{EntryData, GroupData, Item, Payload, Totp};
use super::{crypto, load_all, totp, write_item, Vault};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Riga letta da un CSV, già normalizzata.
#[derive(Debug, PartialEq, Clone)]
pub struct ParsedRow {
    /// Percorso del gruppo, un elemento per livello (può essere vuoto).
    pub folder: Vec<String>,
    pub entry: EntryData,
    /// Il segreto TOTP della riga non era valido e non è stato importato.
    pub totp_ignored: bool,
    /// Data di creazione e di ultima modifica lette dal file (ISO UTC), se presenti e valide.
    pub created: Option<String>,
    pub modified: Option<String>,
}

#[derive(Serialize, Debug, Default, PartialEq)]
pub struct ImportReport {
    pub imported: usize,
    pub duplicates: usize,
    pub empty: usize,
    pub groups_created: usize,
    pub totp_ignored: usize,
}

const MAX_ROWS: usize = 50_000;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Col {
    Title,
    Username,
    Password,
    Url,
    Notes,
    Totp,
    Folder,
    Favorite,
    Expires,
    Created,
    Modified,
}

fn col_for(header: &str) -> Option<Col> {
    let h = header.trim().trim_start_matches('\u{feff}').to_lowercase().replace(['_', '-'], " ");
    Some(match h.as_str() {
        "name" | "title" | "account" | "entry" | "login name" | "site name" => Col::Title,
        "username" | "user name" | "login username" | "login" | "user" | "login user" | "email" => Col::Username,
        "password" | "login password" | "pass" | "pwd" => Col::Password,
        "url" | "login uri" | "uri" | "web site" | "website" | "web address" | "login url" | "hostname" => Col::Url,
        "notes" | "note" | "extra" | "comments" | "comment" => Col::Notes,
        "totp" | "login totp" | "otpauth" | "one time password" | "totp key" | "otp" | "totp secret" => Col::Totp,
        "folder" | "group" | "grouping" | "group path" | "category" | "path" => Col::Folder,
        "favorite" | "favourite" => Col::Favorite,
        "expires" | "expiration" | "expiry" | "expiry time" | "expires at" | "expiration date" => Col::Expires,
        "created" | "created at" | "creation date" | "date created" | "created date" | "created time" => Col::Created,
        "last modified" | "modified" | "modified at" | "last modified date" | "last modification" | "date modified" | "updated" | "updated at" | "last updated" | "last modified time" | "revision date" => Col::Modified,
        _ => return None,
    })
}

/// Data (e ora, se c'è) in vari formati → ISO UTC con millisecondi: `2026-01-31`, `2026-01-31 10:20[:30]`,
/// `2026-01-31T10:20:30Z`, `31/01/2026 [10:20[:30]]`. Senza ora si usa mezzogiorno UTC (evita scarti di giorno).
fn normalize_datetime(s: &str) -> Option<String> {
    let s = s.trim();
    let (date_part, rest) = match s.find(['T', ' ']) {
        Some(i) => (&s[..i], s[i + 1..].trim()),
        None => (s, ""),
    };
    let date = normalize_date(date_part)?;
    let clock: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == ':').collect();
    let mut it = clock.split(':').map(|x| x.parse::<u32>().ok());
    let (h, m, sec) = (it.next().flatten(), it.next().flatten(), it.next().flatten().unwrap_or(0));
    Some(match (h, m) {
        (Some(h), Some(m)) if h < 24 && m < 60 && sec < 60 => format!("{date}T{h:02}:{m:02}:{sec:02}.000Z"),
        _ => format!("{date}T12:00:00.000Z"),
    })
}

/// Spezza «Root/Banche/Personale» in livelli, togliendo un eventuale «Root» iniziale.
fn split_folder(s: &str) -> Vec<String> {
    let mut parts: Vec<String> = s.split(['/', '\\']).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if parts.len() > 1 && parts[0].eq_ignore_ascii_case("root") {
        parts.remove(0);
    } else if parts.len() == 1 && parts[0].eq_ignore_ascii_case("root") {
        parts.clear();
    }
    parts
}

fn host_of(url: &str) -> String {
    let s = url.trim();
    let rest = s.split_once("://").map(|x| x.1).unwrap_or(s);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("").trim_start_matches("www.").to_string()
}

fn truthy(s: &str) -> bool {
    matches!(s.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "y" | "si" | "sì")
}

/// Accetta `2027-01-31`, `2027-01-31T10:00:00Z`, `31/01/2027` e simili: restituisce `YYYY-MM-DD` o `None`.
fn normalize_date(s: &str) -> Option<String> {
    let s = s.trim();
    if s.len() >= 10 {
        let h = &s[..10];
        let b = h.as_bytes();
        if b[4] == b'-' && b[7] == b'-' && h[..4].chars().all(|c| c.is_ascii_digit()) && h[5..7].chars().all(|c| c.is_ascii_digit()) && h[8..10].chars().all(|c| c.is_ascii_digit()) {
            return Some(h.to_string());
        }
    }
    let p: Vec<&str> = s.split(['/', '.']).collect();
    if p.len() == 3 && p[2].len() >= 4 {
        let (d, m, y) = (p[0].trim().parse::<u32>().ok()?, p[1].trim().parse::<u32>().ok()?, p[2].get(..4)?.parse::<u32>().ok()?);
        if (1..=31).contains(&d) && (1..=12).contains(&m) && y > 1900 {
            return Some(format!("{y:04}-{m:02}-{d:02}"));
        }
    }
    None
}

/// Rende un TOTP da un URI `otpauth://` o da un segreto base32 nudo; `None` se non valido.
fn parse_totp_cell(raw: &str) -> Option<Totp> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let t = if raw.to_lowercase().starts_with("otpauth://") {
        totp::parse_otpauth(raw).ok()?
    } else {
        Totp { secret_b32: raw.replace([' ', '-'], "").to_uppercase(), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() }
    };
    totp::code_at(&t, 0).ok().map(|_| t)
}

/// Legge un CSV (UTF-8, con o senza BOM; virgola o punto e virgola).
pub fn parse_csv(text: &str) -> Result<Vec<ParsedRow>> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let delim = if first.matches(';').count() > first.matches(',').count() { b';' } else { b',' };
    let mut rdr = csv::ReaderBuilder::new().delimiter(delim).flexible(true).from_reader(text.as_bytes());
    let headers = rdr.headers().map_err(|e| VaultError::Invalid(format!("csv: {e}")))?.clone();
    let mut cols: HashMap<Col, usize> = HashMap::new();
    for (i, h) in headers.iter().enumerate() {
        if let Some(c) = col_for(h) {
            cols.entry(c).or_insert(i);
        }
    }
    if !cols.contains_key(&Col::Password) && !cols.contains_key(&Col::Title) && !cols.contains_key(&Col::Url) {
        return Err(VaultError::Invalid("csv: unrecognized columns".into()));
    }
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| VaultError::Invalid(format!("csv: {e}")))?;
        if rows.len() >= MAX_ROWS {
            return Err(VaultError::Invalid("csv: too many rows".into()));
        }
        let get = |c: Col| cols.get(&c).and_then(|&i| rec.get(i)).unwrap_or("").to_string();
        let url = get(Col::Url).trim().to_string();
        let mut title = get(Col::Title).trim().to_string();
        let username = get(Col::Username);
        let password = get(Col::Password);
        if title.is_empty() {
            title = host_of(&url);
        }
        if title.is_empty() {
            title = username.clone();
        }
        let totp_raw = get(Col::Totp);
        let t = parse_totp_cell(&totp_raw);
        let totp_ignored = !totp_raw.trim().is_empty() && t.is_none();
        let entry = EntryData {
            group_id: None,
            title,
            username,
            password,
            url,
            notes: get(Col::Notes),
            totp: t,
            icon: None,
            expires_at: normalize_date(&get(Col::Expires)),
            favorite: truthy(&get(Col::Favorite)),
            history: Vec::new(),
        };
        rows.push(ParsedRow { folder: split_folder(&get(Col::Folder)), entry, totp_ignored, created: normalize_datetime(&get(Col::Created)), modified: normalize_datetime(&get(Col::Modified)) });
    }
    Ok(rows)
}

fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// URI `otpauth://` per un TOTP (così un altro gestore lo importa con algoritmo, cifre e periodo).
pub fn to_otpauth(t: &Totp, label: &str) -> String {
    let mut u = format!("otpauth://totp/{}?secret={}&algorithm={}&digits={}&period={}", pct(label), t.secret_b32, t.algo, t.digits, t.period);
    if !t.issuer.is_empty() {
        u.push_str(&format!("&issuer={}", pct(&t.issuer)));
    }
    u
}

/// CSV in chiaro (formato Bitwarden) di tutte le voci.
pub fn export_csv(items: &[Item]) -> Result<String> {
    let groups: HashMap<&str, (&str, Option<&str>)> = items
        .iter()
        .filter_map(|i| match &i.payload {
            Payload::Group(g) => Some((i.id.as_str(), (g.name.as_str(), g.parent_id.as_deref()))),
            _ => None,
        })
        .collect();
    let path_of = |id: &Option<String>| -> String {
        let mut parts = Vec::new();
        let mut cur = id.as_deref();
        for _ in 0..50 {
            match cur.and_then(|c| groups.get(c)) {
                Some((name, parent)) => {
                    parts.push(name.to_string());
                    cur = *parent;
                }
                None => break,
            }
        }
        parts.reverse();
        parts.join("/")
    };
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(["folder", "favorite", "type", "name", "notes", "fields", "reprompt", "login_uri", "login_username", "login_password", "login_totp"])
        .map_err(|e| VaultError::Storage(e.to_string()))?;
    let mut entries: Vec<&Item> = items.iter().filter(|i| matches!(i.payload, Payload::Entry(_))).collect();
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    for it in entries {
        let Payload::Entry(e) = &it.payload else { continue };
        let totp = e.totp.as_ref().map(|t| to_otpauth(t, &e.title)).unwrap_or_default();
        w.write_record([
            path_of(&e.group_id).as_str(),
            if e.favorite { "1" } else { "" },
            "login",
            e.title.as_str(),
            e.notes.as_str(),
            "",
            "0",
            e.url.as_str(),
            e.username.as_str(),
            e.password.as_str(),
            totp.as_str(),
        ])
        .map_err(|e| VaultError::Storage(e.to_string()))?;
    }
    let bytes = w.into_inner().map_err(|e| VaultError::Storage(e.to_string()))?;
    String::from_utf8(bytes).map_err(|e| VaultError::Storage(e.to_string()))
}

impl Vault {
    /// Verifica la master password senza cambiare lo stato di blocco (serve prima di operazioni delicate).
    pub fn verify_password(&self, password: &str) -> Result<()> {
        let meta = self.meta()?;
        let kek = crypto::derive_kek(password.as_bytes(), &meta.kdf)?;
        crypto::unwrap_vault_key(&kek, &meta.wrap_nonce, &meta.wrapped_key, &meta.vault_id, meta.meta_version).ok_or(VaultError::WrongPassword)?;
        Ok(())
    }

    /// Tutte le voci in CSV in chiaro, dopo aver riverificato la password.
    pub fn export_csv(&self, password: &str) -> Result<(String, usize)> {
        let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        self.verify_password(password)?;
        let items = load_all(&self.store, u)?;
        let n = items.iter().filter(|i| matches!(i.payload, Payload::Entry(_))).count();
        Ok((export_csv(&items)?, n))
    }

    /// Importa righe già lette: crea i gruppi che mancano, salta le voci identiche a quelle presenti.
    pub fn import_rows(&mut self, rows: Vec<ParsedRow>, now: &str) -> Result<ImportReport> {
        if self.unlocked.is_none() {
            return Err(VaultError::Locked);
        }
        let mut report = ImportReport::default();
        // gruppi esistenti: (genitore, nome minuscolo) → id
        let existing = {
            let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
            load_all(&self.store, u)?
        };
        let mut group_ids: HashMap<(Option<String>, String), String> = HashMap::new();
        let mut group_path: HashMap<String, String> = HashMap::new();
        for it in &existing {
            if let Payload::Group(g) = &it.payload {
                group_ids.insert((g.parent_id.clone(), g.name.trim().to_lowercase()), it.id.clone());
            }
        }
        for it in &existing {
            if let Payload::Group(_) = &it.payload {
                group_path.insert(it.id.clone(), path_string(&existing, &it.id));
            }
        }
        let mut seen: HashSet<(String, String, String, String, String)> = HashSet::new();
        for it in &existing {
            if let Payload::Entry(e) = &it.payload {
                let folder = e.group_id.as_ref().and_then(|g| group_path.get(g)).cloned().unwrap_or_default();
                seen.insert((folder.to_lowercase(), e.title.clone(), e.username.clone(), e.password.clone(), e.url.clone()));
            }
        }
        for row in rows {
            let mut e = row.entry;
            if e.title.trim().is_empty() && e.password.is_empty() && e.username.is_empty() && e.url.is_empty() {
                report.empty += 1;
                continue;
            }
            if e.title.trim().is_empty() {
                e.title = "(senza titolo)".into();
            }
            if row.totp_ignored {
                report.totp_ignored += 1;
            }
            let key = (row.folder.join("/").to_lowercase(), e.title.clone(), e.username.clone(), e.password.clone(), e.url.clone());
            if !seen.insert(key) {
                report.duplicates += 1;
                continue;
            }
            // gruppi del percorso
            let mut parent: Option<String> = None;
            for name in &row.folder {
                let k = (parent.clone(), name.trim().to_lowercase());
                let id = match group_ids.get(&k) {
                    Some(id) => id.clone(),
                    None => {
                        let g = self.save_item(None, Payload::Group(GroupData { name: name.clone(), parent_id: parent.clone(), icon: None }), now)?;
                        report.groups_created += 1;
                        group_ids.insert(k, g.id.clone());
                        g.id
                    }
                };
                parent = Some(id);
            }
            e.group_id = parent;
            // date del file di origine, se ci sono (mai nel futuro; la creazione non dopo la modifica)
            let modified = row.modified.clone().filter(|m| m.as_str() <= now).unwrap_or_else(|| now.to_string());
            let created = row.created.clone().filter(|c| c.as_str() <= now).map(|c| if c > modified { modified.clone() } else { c });
            let mut item = self.save_item(None, Payload::Entry(e), &modified)?;
            if let Some(c) = created {
                item.created_at = c;
                let u = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
                write_item(&self.store, u, &item)?;
            }
            report.imported += 1;
        }
        Ok(report)
    }

    pub fn import_csv(&mut self, text: &str, now: &str) -> Result<ImportReport> {
        let rows = parse_csv(text)?;
        self.import_rows(rows, now)
    }

    /// Copia coerente del file del vault (solo dati cifrati: si può fare anche a vault bloccato).
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        self.store.backup_to(path)
    }
}

fn path_string(items: &[Item], id: &str) -> String {
    let by: HashMap<&str, &GroupData> = items
        .iter()
        .filter_map(|i| match &i.payload {
            Payload::Group(g) => Some((i.id.as_str(), g)),
            _ => None,
        })
        .collect();
    let mut parts = Vec::new();
    let mut cur = Some(id);
    for _ in 0..50 {
        match cur.and_then(|c| by.get(c)) {
            Some(g) => {
                parts.push(g.name.clone());
                cur = g.parent_id.as_deref();
            }
            None => break,
        }
    }
    parts.reverse();
    parts.join("/")
}

/// Controlla che un file sia un vault valido per questa build (formato, build di sviluppo) prima di ripristinarlo.
pub fn validate_backup(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(VaultError::NotFound);
    }
    let store = super::store::Store::open(path)?;
    Vault::open(store)?;
    Ok(())
}
