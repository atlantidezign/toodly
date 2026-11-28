//! Contenuto delle voci (il "payload" JSON che finisce cifrato) e viste per l'interfaccia.

use serde::{Deserialize, Serialize};

pub const PAYLOAD_FORMAT: u32 = 1;
/// Quante password precedenti si conservano per voce.
pub const HISTORY_MAX: usize = 10;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Totp {
    pub secret_b32: String,
    #[serde(default = "default_algo")]
    pub algo: String,
    #[serde(default = "default_digits")]
    pub digits: u32,
    #[serde(default = "default_period")]
    pub period: u32,
    #[serde(default)]
    pub issuer: String,
}

fn default_algo() -> String {
    "SHA1".into()
}
fn default_digits() -> u32 {
    6
}
fn default_period() -> u32 {
    30
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Icon {
    /// Nome di un'icona lucide inclusa nell'app (nessun favicon scaricato dalla rete).
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HistoryItem {
    pub password: String,
    pub changed_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct EntryData {
    #[serde(default)]
    pub group_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub url: String,
    /// Testo semplice: non viene mai interpretato come markdown/HTML.
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub totp: Option<Totp>,
    #[serde(default)]
    pub icon: Option<Icon>,
    /// Data di scadenza (ISO, solo giorno o data/ora).
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    /// Gestito dal vault: i client non possono scriverlo.
    #[serde(default)]
    pub history: Vec<HistoryItem>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct GroupData {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub icon: Option<Icon>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Payload {
    Entry(EntryData),
    Group(GroupData),
}

/// Voce completa (con segreti): si ottiene solo a richiesta, per singolo id.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(flatten)]
    pub payload: Payload,
}

/// Vista per elenchi e ricerca: **nessuna password, nota o segreto TOTP**.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ItemHeader {
    pub id: String,
    pub kind: &'static str,
    /// Titolo della voce o nome del gruppo.
    pub title: String,
    pub username: String,
    pub url: String,
    /// `group_id` per le voci, `parent_id` per i gruppi.
    pub parent_id: Option<String>,
    pub icon: Option<Icon>,
    pub expires_at: Option<String>,
    pub favorite: bool,
    pub has_totp: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl Item {
    pub fn header(&self) -> ItemHeader {
        match &self.payload {
            Payload::Entry(e) => ItemHeader {
                id: self.id.clone(),
                kind: "entry",
                title: e.title.clone(),
                username: e.username.clone(),
                url: e.url.clone(),
                parent_id: e.group_id.clone(),
                icon: e.icon.clone(),
                expires_at: e.expires_at.clone(),
                favorite: e.favorite,
                has_totp: e.totp.is_some(),
                created_at: self.created_at.clone(),
                updated_at: self.updated_at.clone(),
            },
            Payload::Group(g) => ItemHeader {
                id: self.id.clone(),
                kind: "group",
                title: g.name.clone(),
                username: String::new(),
                url: String::new(),
                parent_id: g.parent_id.clone(),
                icon: g.icon.clone(),
                expires_at: None,
                favorite: false,
                has_totp: false,
                created_at: self.created_at.clone(),
                updated_at: self.updated_at.clone(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_json_is_tagged_and_forward_compatible() {
        let p = Payload::Entry(EntryData { title: "t".into(), ..Default::default() });
        let s = serde_json::to_string(&p).unwrap();
        assert!(s.contains(r#""kind":"entry""#));
        // JSON minimale (campi opzionali assenti) si legge comunque
        let q: Payload = serde_json::from_str(r#"{"kind":"entry","title":"x"}"#).unwrap();
        assert!(matches!(q, Payload::Entry(e) if e.title == "x" && e.history.is_empty()));
        let g: Payload = serde_json::from_str(r#"{"kind":"group","name":"Email"}"#).unwrap();
        assert!(matches!(g, Payload::Group(g) if g.name == "Email"));
    }

    #[test]
    fn totp_defaults() {
        let t: Totp = serde_json::from_str(r#"{"secret_b32":"JBSWY3DPEHPK3PXP"}"#).unwrap();
        assert_eq!((t.algo.as_str(), t.digits, t.period), ("SHA1", 6, 30));
    }

    #[test]
    fn header_never_contains_secrets() {
        let item = Item {
            id: "1".into(),
            created_at: "c".into(),
            updated_at: "u".into(),
            payload: Payload::Entry(EntryData {
                title: "Bank".into(),
                password: "hunter2-SECRET".into(),
                notes: "NOTE-SECRET".into(),
                totp: Some(Totp { secret_b32: "TOTP-SECRET".into(), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() }),
                ..Default::default()
            }),
        };
        let json = serde_json::to_string(&item.header()).unwrap();
        assert!(!json.contains("SECRET") && !json.contains("hunter2"));
        assert!(json.contains(r#""has_totp":true"#));
    }
}
