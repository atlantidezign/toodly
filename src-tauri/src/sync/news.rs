//! Novità arrivate con la sincronizzazione e non ancora viste (docs/DEVELOPER.md §10).
//!
//! Il motore dice quali elementi sono arrivati nuovi, cambiati o cancellati; qui si tiene l'elenco di quelli
//! da guardare, salvato in `news.json` nella cartella dati: sopravvive alla chiusura dell'app e non viaggia
//! mai verso gli altri dispositivi. Contiene solo identificativi, mai titoli o contenuti (il vault è cifrato).
//!
//! `kind` è un testo qualunque: task, voci del vault, note (`memo`, vedi `memos/`).

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const TASK: &str = "task";
pub const VAULT: &str = "vault";
pub const MEMO: &str = "memo";
/// Oltre questo numero si dimenticano le più vecchie.
const MAX: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    New,
    Changed,
    Deleted,
}

/// Un elemento toccato da una sincronizzazione.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touched {
    pub kind: &'static str,
    pub id: String,
    pub what: What,
}

/// Aggiunge un elemento all'elenco dei toccati, una volta sola: «nuovo» prevale su «cambiato», la cancellazione su tutto.
pub fn touch(list: &mut Vec<Touched>, kind: &'static str, id: &str, what: What) {
    match list.iter_mut().find(|t| t.kind == kind && t.id == id) {
        Some(t) => {
            if what == What::Deleted || (what == What::New && t.what != What::Deleted) {
                t.what = what;
            }
        }
        None => list.push(Touched { kind, id: id.to_string(), what }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub kind: String,
    /// Set di dati (vuoto per il vault, che è uno solo).
    pub store: String,
    pub id: String,
    pub what: What,
    /// Quando è arrivato (ISO UTC).
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Key {
    pub kind: String,
    pub store: String,
    pub id: String,
}

impl Item {
    fn is(&self, kind: &str, store: &str, id: &str) -> bool {
        self.id == id && self.kind == kind && self.store == store
    }
}

pub struct News {
    path: PathBuf,
    items: Mutex<Vec<Item>>,
}

impl News {
    /// Un file assente o rovinato vale come «nessuna novità».
    pub fn load(path: PathBuf) -> News {
        let items = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        News { path, items: Mutex::new(items) }
    }

    pub fn list(&self) -> Vec<Item> {
        self.items.lock().unwrap().clone()
    }

    /// Registra ciò che è arrivato. Ritorna gli elementi da segnalare (nuovi o cambiati) e se l'elenco è cambiato.
    pub fn arrived(&self, store: &str, touched: &[Touched], at: &str) -> (Vec<Item>, bool) {
        let mut added = Vec::new();
        let changed = self.edit(|items| {
            for t in touched {
                let pos = items.iter().position(|i| i.is(t.kind, store, &t.id));
                // già tra le novità come «nuovo» e poi ritoccato: resta nuovo, finché non viene visto
                let was_new = pos.map(|p| items.remove(p).what == What::New).unwrap_or(false);
                if t.what == What::Deleted {
                    continue;
                }
                let what = if was_new { What::New } else { t.what };
                let item = Item { kind: t.kind.into(), store: store.into(), id: t.id.clone(), what, at: at.into() };
                items.push(item.clone());
                added.push(item);
            }
            if items.len() > MAX {
                items.drain(..items.len() - MAX);
            }
        });
        (added, changed)
    }

    /// Toglie gli elementi visti. Ritorna `true` se l'elenco è cambiato.
    pub fn seen(&self, keys: &[Key]) -> bool {
        self.retain(|i| !keys.iter().any(|k| i.is(&k.kind, &k.store, &k.id)))
    }

    pub fn retain(&self, keep: impl Fn(&Item) -> bool) -> bool {
        self.edit(|items| items.retain(|i| keep(i)))
    }

    fn edit(&self, f: impl FnOnce(&mut Vec<Item>)) -> bool {
        let mut g = self.items.lock().unwrap();
        let before = g.clone();
        f(&mut g);
        if *g == before {
            return false;
        }
        if let Err(e) = self.save(&g) {
            eprintln!("sync: novità non salvate: {e}");
        }
        true
    }

    fn save(&self, items: &[Item]) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string(items).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("toodly-news-{tag}-{}.json", std::process::id()))
    }
    fn t(id: &str, what: What) -> Touched {
        Touched { kind: TASK, id: id.into(), what }
    }
    fn key(id: &str) -> Key {
        Key { kind: TASK.into(), store: "main".into(), id: id.into() }
    }

    #[test]
    fn counts_each_item_once_until_seen_and_survives_a_restart() {
        let p = tmp("once");
        let _ = std::fs::remove_file(&p);
        let n = News::load(p.clone());
        assert_eq!(n.arrived("main", &[t("a", What::New), t("b", What::Changed)], "1").0.len(), 2);
        n.arrived("main", &[t("a", What::Changed)], "2");
        let n = News::load(p.clone());
        let l = n.list();
        assert_eq!(l.len(), 2);
        assert_eq!(l.iter().find(|i| i.id == "a").unwrap().what, What::New, "mai visto: resta nuovo");
        assert!(n.seen(&[key("a")]));
        assert!(!n.seen(&[key("a")]), "già visto: niente da avvisare");
        assert_eq!(News::load(p.clone()).list().len(), 1);
        // stesso id in un altro set: sono due elementi diversi
        n.arrived("altro", &[t("b", What::New)], "3");
        n.seen(&[key("b")]);
        assert_eq!(n.list().len(), 1);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_deleted_item_is_no_longer_news() {
        let p = tmp("del");
        let _ = std::fs::remove_file(&p);
        let n = News::load(p.clone());
        n.arrived("main", &[t("a", What::New)], "1");
        let (added, changed) = n.arrived("main", &[t("a", What::Deleted), t("z", What::Deleted)], "2");
        assert!(added.is_empty() && changed);
        assert!(n.list().is_empty());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn touch_merges_rows_of_the_same_item() {
        let mut l = vec![];
        touch(&mut l, TASK, "a", What::Changed);
        touch(&mut l, TASK, "a", What::New);
        touch(&mut l, TASK, "a", What::Changed);
        assert_eq!(l, [t("a", What::New)]);
        touch(&mut l, TASK, "a", What::Deleted);
        touch(&mut l, TASK, "a", What::New);
        assert_eq!(l, [t("a", What::Deleted)]);
    }
}
