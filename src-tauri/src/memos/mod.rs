//! Note (docs/DEVELOPER.md §11): un solo archivio per tutta l'app (`memos.db`), uguale in ogni set di dati.
//! Il nome interno è «memos» perché la tabella `notes` esiste già (i commenti dei task).
//!
//! La sincronizzazione non guarda l'orologio: ogni versione di una nota ha un identificativo (`ver`) e ricorda
//! le versioni da cui deriva (`hist`). Se una versione discende dall'altra la sostituisce; se sono nate
//! separatamente e dicono cose diverse è un **conflitto**, e sceglie l'utente. Finché non sceglie, ogni
//! dispositivo tiene la sua e ricorda quella dell'altro (una sola in attesa per nota).

pub mod commands;

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::sync::engine::{iso_to_ms, ms_to_iso, now_ms};
use crate::sync::news::{self, Touched, What};

pub const FILE: &str = "memos.db";
/// Giorni di permanenza nel cestino.
pub const TRASH_DAYS: i64 = 30;
/// Dopo questo tempo si dimentica anche la traccia di una nota eliminata (come le lapidi dei task).
const FORGET_DAYS: i64 = 90;
const HIST_MAX: usize = 40;

/// Una nota completa: è anche ciò che viaggia tra i dispositivi e nel backup.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memo {
    pub id: String,
    pub title: String,
    /// JSON `{ "blocks": [...] }`: testo Markdown e disegni.
    pub body: String,
    /// Testo semplice del corpo, per la ricerca.
    pub text: String,
    /// JSON della miniatura mostrata in elenco.
    pub preview: String,
    pub icon: String,
    pub color: String,
    pub pinned: bool,
    pub created_at: String,
    pub modified_at: String,
    /// Quando è finita nel cestino; vuoto se non c'è.
    pub deleted_at: String,
    /// Eliminata definitivamente: resta solo la traccia, senza contenuto.
    pub purged: bool,
    pub ver: String,
    pub hist: Vec<String>,
}

impl Memo {
    /// Dicono la stessa cosa? (date e versioni non contano)
    pub fn same_content(&self, o: &Memo) -> bool {
        self.title == o.title
            && self.body == o.body
            && self.icon == o.icon
            && self.color == o.color
            && self.pinned == o.pinned
            && self.deleted_at.is_empty() == o.deleted_at.is_empty()
            && self.purged == o.purged
    }

    fn descends_from(&self, ver: &str) -> bool {
        self.hist.iter().any(|v| v == ver)
    }
}

/// Quello che l'utente può cambiare di una nota.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub id: String,
    pub title: String,
    pub body: String,
    pub text: String,
    pub preview: String,
    pub icon: String,
    pub color: String,
    pub pinned: bool,
    /// versione da cui è partito l'editor (vuoto: nota nuova)
    pub base: String,
}

/// Esito di un salvataggio.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Saved {
    /// la versione ora salvata: l'editor riparte da questa
    pub ver: String,
    pub changed: bool,
    /// nel frattempo ne era arrivata un'altra: ora aspetta la scelta
    pub conflict: bool,
}

/// Una riga dell'elenco (senza il corpo, che può essere pesante).
#[derive(Debug, Clone, Serialize)]
pub struct Head {
    pub id: String,
    pub title: String,
    pub text: String,
    pub preview: String,
    pub icon: String,
    pub color: String,
    pub pinned: bool,
    pub created_at: String,
    pub modified_at: String,
    pub deleted_at: String,
    pub conflict: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Conflict {
    pub memo: Memo,
    /// Nome del dispositivo da cui arriva.
    pub device: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Full {
    #[serde(flatten)]
    pub memo: Memo,
    pub conflict: Option<Conflict>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub ver: String,
}

/// Esito dell'unione di un pacchetto.
#[derive(Debug, Default)]
pub struct Merged {
    pub applied: u32,
    pub conflicts: u32,
    pub touched: Vec<Touched>,
}

pub fn new_id() -> String {
    use rand::RngCore;
    let mut b = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn e(x: rusqlite::Error) -> String {
    x.to_string()
}

fn now() -> String {
    ms_to_iso(now_ms())
}

fn older_than(iso: &str, days: i64, now: i64) -> bool {
    iso_to_ms(iso).is_some_and(|t| now - t > days * 86_400_000)
}

fn push_hist(hist: &mut Vec<String>, ver: &str) {
    if ver.is_empty() || hist.iter().any(|v| v == ver) {
        return;
    }
    hist.insert(0, ver.to_string());
    hist.truncate(HIST_MAX);
}

fn union_hist(mut a: Vec<String>, b: &[String]) -> Vec<String> {
    for v in b {
        if !a.iter().any(|x| x == v) {
            a.push(v.clone());
        }
    }
    a.truncate(HIST_MAX);
    a
}

pub struct Store {
    conn: Connection,
}

const COLS: &str = "id,title,body,text,preview,icon,color,pinned,created_at,modified_at,deleted_at,purged,ver,hist";

fn from_row(r: &rusqlite::Row) -> rusqlite::Result<Memo> {
    let hist: String = r.get(13)?;
    Ok(Memo {
        id: r.get(0)?,
        title: r.get(1)?,
        body: r.get(2)?,
        text: r.get(3)?,
        preview: r.get(4)?,
        icon: r.get(5)?,
        color: r.get(6)?,
        pinned: r.get(7)?,
        created_at: r.get(8)?,
        modified_at: r.get(9)?,
        deleted_at: r.get(10)?,
        purged: r.get(11)?,
        ver: r.get(12)?,
        hist: hist.split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, String> {
        let conn = Connection::open(path).map_err(e)?;
        conn.busy_timeout(Duration::from_secs(8)).map_err(e)?;
        // `sent`: questa versione è già stata vista da un altro dispositivo (vedi `save`)
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS memos (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT NOT NULL DEFAULT '', body TEXT NOT NULL DEFAULT '', text TEXT NOT NULL DEFAULT '',
                preview TEXT NOT NULL DEFAULT '', icon TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT '',
                pinned INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL DEFAULT '', modified_at TEXT NOT NULL DEFAULT '',
                deleted_at TEXT NOT NULL DEFAULT '', purged INTEGER NOT NULL DEFAULT 0,
                ver TEXT NOT NULL DEFAULT '', hist TEXT NOT NULL DEFAULT '', sent INTEGER NOT NULL DEFAULT 0,
                conflict TEXT);",
        )
        .map_err(e)?;
        Ok(Store { conn })
    }

    fn get_row(&self, id: &str) -> Result<Option<(Memo, bool, Option<Conflict>)>, String> {
        self.conn
            .query_row(&format!("SELECT {COLS},sent,conflict FROM memos WHERE id=?1"), [id], |r| {
                let c: Option<String> = r.get(15)?;
                Ok((from_row(r)?, r.get::<_, bool>(14)?, c.and_then(|s| serde_json::from_str(&s).ok())))
            })
            .optional()
            .map_err(e)
    }

    fn put(&self, m: &Memo, sent: bool, conflict: Option<&Conflict>) -> Result<(), String> {
        let c = conflict.map(serde_json::to_string).transpose().map_err(|x| x.to_string())?;
        self.conn
            .execute(
                &format!("INSERT OR REPLACE INTO memos({COLS},sent,conflict) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)"),
                params![m.id, m.title, m.body, m.text, m.preview, m.icon, m.color, m.pinned, m.created_at, m.modified_at, m.deleted_at, m.purged, m.ver, m.hist.join(","), sent, c],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Nuova versione a partire da quella salvata. La versione precedente entra in `hist` solo se un altro
    /// dispositivo l'ha vista: così gli infiniti salvataggi automatici non riempiono la storia.
    fn advance(m: &mut Memo, sent: bool) {
        if sent {
            let old = m.ver.clone();
            push_hist(&mut m.hist, &old);
        }
        m.ver = new_id();
    }

    pub fn list(&self, trash: bool) -> Result<Vec<Head>, String> {
        let cond = if trash { "deleted_at<>''" } else { "deleted_at=''" };
        let mut st = self
            .conn
            .prepare(&format!("SELECT id,title,text,preview,icon,color,pinned,created_at,modified_at,deleted_at,conflict IS NOT NULL FROM memos WHERE purged=0 AND {cond} ORDER BY modified_at DESC"))
            .map_err(e)?;
        let rows = st
            .query_map([], |r| {
                Ok(Head {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    text: r.get(2)?,
                    preview: r.get(3)?,
                    icon: r.get(4)?,
                    color: r.get(5)?,
                    pinned: r.get(6)?,
                    created_at: r.get(7)?,
                    modified_at: r.get(8)?,
                    deleted_at: r.get(9)?,
                    conflict: r.get(10)?,
                })
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    pub fn get(&self, id: &str) -> Result<Option<Full>, String> {
        Ok(self.get_row(id)?.filter(|x| !x.0.purged).map(|(memo, _, conflict)| Full { memo, conflict }))
    }

    /// Salva ciò che l'utente ha scritto. Senza differenze non cambia nulla (né la data).
    /// Se mentre l'utente scriveva è arrivata un'altra versione (`base` non è più quella salvata), resta la
    /// sua e quella arrivata aspetta la scelta, come in ogni conflitto.
    pub fn save(&self, d: Draft) -> Result<Saved, String> {
        let old = self.get_row(&d.id)?;
        let (m, sent, mut conflict) = match old {
            Some(x) => x,
            None => (Memo { id: d.id.clone(), created_at: now(), ..Default::default() }, false, None),
        };
        let mut next = Memo {
            title: d.title,
            body: d.body,
            text: d.text,
            preview: d.preview,
            icon: d.icon,
            color: d.color,
            pinned: d.pinned,
            purged: false,
            deleted_at: String::new(),
            ..m.clone()
        };
        if !m.ver.is_empty() && m.same_content(&next) {
            return Ok(Saved { ver: m.ver, changed: false, conflict: false });
        }
        next.modified_at = now();
        let crossed = !d.base.is_empty() && !m.ver.is_empty() && d.base != m.ver && m.deleted_at.is_empty();
        if crossed {
            let mut hist = vec![d.base.clone()];
            if let Some(i) = m.hist.iter().position(|v| *v == d.base) {
                hist = union_hist(hist, &m.hist[i + 1..]);
            }
            next.hist = hist;
            next.ver = new_id();
            conflict = Some(Conflict { memo: m, device: String::new() });
        } else {
            Self::advance(&mut next, sent);
        }
        self.put(&next, false, conflict.as_ref())?;
        Ok(Saved { ver: next.ver, changed: true, conflict: crossed })
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut Memo)) -> Result<bool, String> {
        let Some((mut m, sent, conflict)) = self.get_row(id)? else { return Ok(false) };
        let before = m.clone();
        f(&mut m);
        if before.same_content(&m) {
            return Ok(false);
        }
        Self::advance(&mut m, sent);
        self.put(&m, false, conflict.as_ref())?;
        Ok(true)
    }

    pub fn trash(&self, id: &str) -> Result<bool, String> {
        self.change(id, |m| m.deleted_at = now())
    }

    pub fn restore(&self, id: &str) -> Result<bool, String> {
        self.change(id, |m| m.deleted_at.clear())
    }

    /// Elimina definitivamente una nota del cestino.
    pub fn purge(&self, id: &str) -> Result<bool, String> {
        self.change(id, empty_out)
    }

    /// Scadenze del cestino. Restituisce quante note ha svuotato.
    pub fn gc(&self, now_ms: i64) -> Result<u32, String> {
        let mut st = self.conn.prepare("SELECT id,deleted_at,purged FROM memos WHERE deleted_at<>''").map_err(e)?;
        let rows: Vec<(String, String, bool)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        drop(st);
        let mut n = 0;
        for (id, at, purged) in rows {
            if purged && older_than(&at, FORGET_DAYS, now_ms) {
                self.conn.execute("DELETE FROM memos WHERE id=?1", [&id]).map_err(e)?;
            } else if !purged && older_than(&at, TRASH_DAYS, now_ms) && self.purge(&id)? {
                n += 1;
            }
        }
        Ok(n)
    }

    /// Scelta dell'utente in un conflitto: `keep_theirs` adotta la versione dell'altro dispositivo.
    /// Il risultato discende da entrambe, così l'altro lo accetta senza chiedere di nuovo.
    pub fn resolve(&self, id: &str, keep_theirs: bool) -> Result<bool, String> {
        let Some((mine, _, Some(c))) = self.get_row(id)? else { return Ok(false) };
        let theirs = c.memo;
        let mut out = if keep_theirs { theirs.clone() } else { mine.clone() };
        let mut hist = union_hist(vec![mine.ver.clone(), theirs.ver.clone()], &mine.hist);
        hist = union_hist(hist, &theirs.hist);
        out.hist = hist;
        out.ver = new_id();
        out.modified_at = now();
        self.put(&out, false, None)?;
        Ok(true)
    }

    // ----- sincronizzazione -----

    pub fn index(&self) -> Result<Vec<IndexEntry>, String> {
        let mut st = self.conn.prepare("SELECT id,ver FROM memos").map_err(e)?;
        let rows = st.query_map([], |r| Ok(IndexEntry { id: r.get(0)?, ver: r.get(1)? })).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    /// Le note indicate, pronte da spedire; da qui in poi la loro versione risulta vista da altri.
    pub fn outgoing(&self, ids: &[String]) -> Result<Vec<Memo>, String> {
        let mut out = Vec::new();
        for id in ids {
            if let Some((m, _, _)) = self.get_row(id)? {
                self.conn.execute("UPDATE memos SET sent=1 WHERE id=?1", [id]).map_err(e)?;
                out.push(m);
            }
        }
        Ok(out)
    }

    /// Unisce le note arrivate da `device`. Riapplicare lo stesso pacchetto non cambia nulla.
    pub fn merge(&self, incoming: &[Memo], device: &str) -> Result<Merged, String> {
        let tx = self.conn.unchecked_transaction().map_err(e)?;
        let mut rep = Merged::default();
        for r in incoming {
            self.merge_one(r, device, &mut rep)?;
        }
        tx.commit().map_err(e)?;
        Ok(rep)
    }

    fn merge_one(&self, r: &Memo, device: &str, rep: &mut Merged) -> Result<(), String> {
        if r.id.is_empty() || r.ver.is_empty() {
            return Ok(());
        }
        let Some((l, _, conflict)) = self.get_row(&r.id)? else {
            // traccia di una nota che qui non è mai esistita, ormai vecchia: non serve
            if r.purged && older_than(&r.deleted_at, FORGET_DAYS, now_ms()) {
                return Ok(());
            }
            self.put(r, true, None)?;
            rep.applied += 1;
            if r.deleted_at.is_empty() {
                news::touch(&mut rep.touched, news::MEMO, &r.id, What::New);
            }
            return Ok(());
        };
        let tell = |rep: &mut Merged, m: &Memo| {
            let what = if m.deleted_at.is_empty() { What::Changed } else { What::Deleted };
            news::touch(&mut rep.touched, news::MEMO, &m.id, what);
        };
        if l.ver == r.ver {
            self.conn.execute("UPDATE memos SET sent=1 WHERE id=?1", [&r.id]).map_err(e)?;
            return Ok(());
        }
        if r.descends_from(&l.ver) {
            self.put(r, true, None)?;
            rep.applied += 1;
            if !l.same_content(r) {
                tell(rep, r);
            }
            return Ok(());
        }
        if l.descends_from(&r.ver) {
            return Ok(()); // la nostra è più avanti
        }
        if l.same_content(r) || (!l.deleted_at.is_empty() && !r.deleted_at.is_empty()) {
            // stessa cosa da due strade (o eliminata da entrambe le parti): stesso esito sui due dispositivi
            let (mut win, lose) = if r.ver > l.ver { (r.clone(), l) } else { (l, r.clone()) };
            if lose.purged {
                empty_out(&mut win);
            }
            win.hist = union_hist(win.hist, &lose.hist);
            push_hist(&mut win.hist, &lose.ver);
            self.put(&win, false, None)?;
            return Ok(());
        }
        if l.deleted_at.is_empty() != r.deleted_at.is_empty() {
            // eliminata da una parte, modificata dall'altra: vince quella viva, niente va perso
            let l_alive = l.deleted_at.is_empty();
            let (mut win, lose) = if l_alive { (l, r.clone()) } else { (r.clone(), l) };
            win.hist = union_hist(win.hist, &lose.hist);
            push_hist(&mut win.hist, &lose.ver);
            self.put(&win, !l_alive, None)?;
            if !l_alive {
                rep.applied += 1;
                tell(rep, &win);
            }
            return Ok(());
        }
        // conflitto vero: la nostra resta, l'altra aspetta la scelta (l'eventuale attesa precedente è superata)
        let known = conflict.as_ref().is_some_and(|c| c.memo.ver == r.ver);
        if !known {
            let c = Conflict { memo: r.clone(), device: device.to_string() };
            let s = serde_json::to_string(&c).map_err(|x| x.to_string())?;
            self.conn.execute("UPDATE memos SET conflict=?2 WHERE id=?1", params![r.id, s]).map_err(e)?;
            rep.conflicts += 1;
            tell(rep, &l);
        }
        self.conn.execute("UPDATE memos SET sent=1 WHERE id=?1", [&r.id]).map_err(e)?;
        Ok(())
    }

    /// Cancella ogni nota di questo dispositivo, senza lasciare tracce: non si propaga agli altri.
    pub fn wipe(&self) -> Result<(), String> {
        self.conn.execute_batch("DELETE FROM memos; VACUUM;").map_err(e)
    }

    // ----- backup -----

    /// Tutte le note (cestino compreso), senza i conflitti in attesa.
    pub fn dump(&self) -> Result<Vec<Memo>, String> {
        let mut st = self.conn.prepare(&format!("SELECT {COLS} FROM memos WHERE purged=0 ORDER BY created_at")).map_err(e)?;
        let rows = st.query_map([], from_row).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    /// Carica note da un backup. `replace`: prima si svuota l'archivio; altrimenti si aggiungono quelle che mancano.
    pub fn load(&self, memos: &[Memo], replace: bool) -> Result<u32, String> {
        let tx = self.conn.unchecked_transaction().map_err(e)?;
        if replace {
            self.conn.execute("DELETE FROM memos", []).map_err(e)?;
        }
        let mut n = 0;
        for m in memos {
            if m.id.is_empty() || self.get_row(&m.id)?.is_some_and(|x| !x.0.purged) {
                continue;
            }
            let mut m = m.clone();
            if m.ver.is_empty() {
                m.ver = new_id();
            }
            self.put(&m, true, None)?;
            n += 1;
        }
        tx.commit().map_err(e)?;
        Ok(n)
    }
}

fn empty_out(m: &mut Memo) {
    if m.deleted_at.is_empty() {
        m.deleted_at = now();
    }
    m.title.clear();
    m.body.clear();
    m.text.clear();
    m.preview.clear();
    m.purged = true;
}

#[cfg(test)]
mod tests;
