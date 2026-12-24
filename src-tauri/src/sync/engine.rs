//! Motore di sincronizzazione (docs/DEVELOPER.md §10).
//!
//! Basato sullo **stato**, non su un log: ogni riga ha `updated_at` (ISO UTC, millisecondi), le
//! cancellazioni lasciano una lapide in `_tombstones`. Due dispositivi si scambiano le modifiche
//! successive a un cursore e le fondono con «vince l'ultima scrittura» per riga. L'unione è
//! idempotente: riapplicare lo stesso pacchetto non cambia nulla.
//!
//! Il motore lavora su una connessione `rusqlite` qualunque, quindi si prova su SQLite temporanei.
//! I trigger installati da [`ensure`] vivono nel database: scattano anche per le scritture che fa
//! il frontend tramite tauri-plugin-sql.

use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::news::{self, Touched, What};

/// Tabelle sincronizzate, in ordine «genitori prima dei figli». Gli allegati restano fuori (v1).
pub const TABLES: [&str; 6] = ["lists", "task_groups", "tasks", "notes", "filters", "task_deps"];

/// Ora attuale. `clock_shift_ms` in `_sync_meta` esiste solo per le prove (sposta l'orologio del database).
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ','now', printf('%+.3f seconds', COALESCE((SELECT CAST(v AS REAL) FROM _sync_meta WHERE k='clock_shift_ms'),0)/1000.0))";
/// Ultimo timbro emesso o visto su questo database (orologio logico ibrido): i timbri non tornano mai indietro,
/// anche se l'orologio del dispositivo viene spostato all'indietro.
const HLC: &str = "(SELECT v FROM _sync_meta WHERE k='hlc')";
/// Il primo timbro possibile dopo l'ultimo emesso (+1 ms); vuoto se non c'è ancora.
const HLC_NEXT: &str = "COALESCE(strftime('%Y-%m-%dT%H:%M:%fZ', (SELECT v FROM _sync_meta WHERE k='hlc'), '+0.001 seconds'), '')";
const NOT_APPLYING: &str = "COALESCE((SELECT v FROM _sync_meta WHERE k='applying'),'0')<>'1'";

#[derive(Debug)]
pub struct SyncError(pub String);
impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl From<rusqlite::Error> for SyncError {
    fn from(e: rusqlite::Error) -> Self {
        SyncError(e.to_string())
    }
}
pub type Result<T> = std::result::Result<T, SyncError>;

/// Una modifica: la riga com'è adesso (`put`) oppure la sua cancellazione (`del`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub table: String,
    pub id: String,
    pub op: String,
    /// Istante della modifica (ISO UTC, millisecondi).
    pub ts: String,
    /// Tutte le colonne della riga (solo per `put`). I campi sconosciuti viaggiano e non si perdono.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<Map<String, Json>>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub applied: u32,
    pub skipped: u32,
    pub deleted: u32,
    /// Elementi da segnalare all'utente (vedi `news_of`).
    #[serde(skip)]
    pub touched: Vec<Touched>,
}

// ---------- tempo ----------

/// «2026-11-28T08:00:00.123Z» → millisecondi dall'epoca Unix.
pub fn iso_to_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let mut ms = 0i64;
    if b.len() > 20 && b[19] == b'.' {
        let frac: String = s[20..].chars().take_while(|c| c.is_ascii_digit()).take(3).collect();
        ms = format!("{:0<3}", frac).parse().ok()?;
    }
    // giorni dall'epoca (algoritmo «days from civil»)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + se * 1000 + ms)
}

/// Millisecondi dall'epoca Unix → «2026-11-28T08:00:00.123Z».
pub fn ms_to_iso(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        y,
        m,
        d,
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

/// Sposta di `skew_ms` tutti gli istanti di un pacchetto (correzione dello scarto tra gli orologi).
pub fn shift(changes: &mut [Change], skew_ms: i64) {
    if skew_ms == 0 {
        return;
    }
    let mv = |s: &str| iso_to_ms(s).map(|v| ms_to_iso(v + skew_ms)).unwrap_or_else(|| s.to_string());
    for c in changes {
        c.ts = mv(&c.ts);
        if let Some(Json::String(u)) = c.row.as_mut().and_then(|r| r.get_mut("updated_at")) {
            *u = mv(u);
        }
    }
}

// ---------- schema ----------

struct Col {
    name: String,
    pk: bool,
}

fn columns(conn: &Connection, table: &str) -> Result<Vec<Col>> {
    let mut st = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let v = st
        .query_map([], |r| Ok(Col { name: r.get(1)?, pk: r.get::<_, i64>(5)? > 0 }))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(v)
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1", [table], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Espressione SQL che identifica la riga (`id`, oppure `task_id|depends_on_id` per le dipendenze).
fn id_expr(table: &str, prefix: &str) -> String {
    if table == "task_deps" {
        format!("{p}task_id || '|' || {p}depends_on_id", p = prefix)
    } else {
        format!("{prefix}id")
    }
}

/// Prepara un database alla sincronizzazione: colonna `updated_at` ovunque, tabelle di supporto, trigger.
/// Idempotente. Va chiamata dopo che lo schema dell'app è stato creato.
pub fn ensure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _sync_meta (k TEXT PRIMARY KEY NOT NULL, v TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS _tombstones (
             tbl TEXT NOT NULL, row_id TEXT NOT NULL, deleted_at TEXT NOT NULL, PRIMARY KEY (tbl, row_id));
         CREATE INDEX IF NOT EXISTS idx_tombstones_at ON _tombstones(deleted_at);
         CREATE TABLE IF NOT EXISTS _received (
             tbl TEXT NOT NULL, row_id TEXT NOT NULL, at TEXT NOT NULL, PRIMARY KEY (tbl, row_id));
         CREATE INDEX IF NOT EXISTS idx_received_at ON _received(at);",
    )?;
    for t in TABLES {
        if !table_exists(conn, t)? {
            continue;
        }
        let cols = columns(conn, t)?;
        if !cols.iter().any(|c| c.name == "updated_at") {
            conn.execute_batch(&format!("ALTER TABLE {t} ADD COLUMN updated_at TEXT"))?;
            // le righe esistenti partono dalla loro data di creazione (o da adesso)
            let from = if cols.iter().any(|c| c.name == "created_at") { "COALESCE(NULLIF(created_at,''), ".to_string() + NOW + ")" } else { NOW.to_string() };
            conn.execute_batch(&format!("UPDATE {t} SET updated_at = {from} WHERE updated_at IS NULL OR updated_at=''"))?;
        }
        // Timbro di ogni scrittura = il maggiore tra quello scelto dall'app (o «adesso» se manca/non è cambiato) e
        // «ultimo timbro + 1 ms»; poi diventa l'ultimo timbro. La condizione del trigger di UPDATE evita il rimbalzo
        // (l'UPDATE interno cambia updated_at e lo porta proprio all'ultimo timbro).
        let ins_base = format!("COALESCE(NULLIF(NEW.updated_at,''), {NOW})");
        let upd_base = format!("CASE WHEN NEW.updated_at IS OLD.updated_at OR NEW.updated_at='' THEN {NOW} ELSE NEW.updated_at END");
        conn.execute_batch(&format!(
            "UPDATE {t} SET updated_at = {NOW} WHERE updated_at IS NULL OR updated_at='';
             CREATE INDEX IF NOT EXISTS idx_{t}_updated ON {t}(updated_at);
             DROP TRIGGER IF EXISTS trg_sync_{t}_ins;
             DROP TRIGGER IF EXISTS trg_sync_{t}_upd;
             DROP TRIGGER IF EXISTS trg_sync_{t}_del;
             CREATE TRIGGER trg_sync_{t}_ins AFTER INSERT ON {t} WHEN {NOT_APPLYING} BEGIN
                 INSERT INTO _sync_meta(k,v) VALUES('hlc', MAX({ins_base}, {HLC_NEXT})) ON CONFLICT(k) DO UPDATE SET v = excluded.v;
                 UPDATE {t} SET updated_at = {HLC} WHERE rowid = NEW.rowid AND updated_at IS NOT {HLC};
                 DELETE FROM _tombstones WHERE tbl='{t}' AND row_id = {nid};
             END;
             CREATE TRIGGER trg_sync_{t}_upd AFTER UPDATE ON {t} WHEN {NOT_APPLYING} AND NOT (NEW.updated_at IS {HLC} AND NEW.updated_at IS NOT OLD.updated_at) BEGIN
                 INSERT INTO _sync_meta(k,v) VALUES('hlc', MAX({upd_base}, {HLC_NEXT})) ON CONFLICT(k) DO UPDATE SET v = excluded.v;
                 UPDATE {t} SET updated_at = {HLC} WHERE rowid = NEW.rowid AND updated_at IS NOT {HLC};
             END;
             CREATE TRIGGER trg_sync_{t}_del AFTER DELETE ON {t} WHEN {NOT_APPLYING} BEGIN
                 INSERT INTO _sync_meta(k,v) VALUES('hlc', MAX({NOW}, {HLC_NEXT})) ON CONFLICT(k) DO UPDATE SET v = excluded.v;
                 INSERT INTO _tombstones(tbl,row_id,deleted_at) VALUES ('{t}', {oid}, {HLC}) ON CONFLICT(tbl,row_id) DO UPDATE SET deleted_at = excluded.deleted_at;
             END;",
            nid = id_expr(t, "NEW."),
            oid = id_expr(t, "OLD."),
        ))?;
    }
    Ok(())
}

/// L'ultimo timbro emesso o visto, in millisecondi (0 se nessuno).
pub fn hlc_ms(conn: &Connection) -> i64 {
    conn.query_row("SELECT v FROM _sync_meta WHERE k='hlc'", [], |r| r.get::<_, String>(0)).optional().ok().flatten().and_then(|v| iso_to_ms(&v)).unwrap_or(0)
}

/// «Adesso» per i cursori: mai prima dell'ultimo timbro del database, così un orologio spostato all'indietro
/// non lascia modifiche (con timbri più recenti dell'orologio) fuori dal prossimo invio.
pub fn clock_ms(conn: &Connection, wall_ms: i64) -> i64 {
    wall_ms.max(hlc_ms(conn))
}

/// Porta l'ultimo timbro almeno a `ms` (chiamata a ogni sincronizzazione con l'ora del cursore): le modifiche fatte
/// dopo, anche con l'orologio spostato all'indietro, avranno timbri sopra il cursore e partiranno al giro successivo.
pub fn raise_hlc(conn: &Connection, ms: i64) -> Result<()> {
    conn.execute("INSERT INTO _sync_meta(k,v) VALUES('hlc', ?1) ON CONFLICT(k) DO UPDATE SET v = MAX(v, excluded.v)", [ms_to_iso(ms)])?;
    Ok(())
}

/// Dopo aver ricevuto dati: l'ultimo timbro avanza fino al più recente visto (limitato a un giorno nel futuro,
/// perché un orologio sbagliato di un altro dispositivo non trascini avanti tutti).
fn advance_hlc(tx: &Connection, changes: &[Change]) -> Result<()> {
    let cap = ms_to_iso(now_ms() + 86_400_000);
    let newest = changes.iter().map(|c| c.row.as_ref().and_then(|r| r.get("updated_at")).and_then(|v| v.as_str()).unwrap_or(&c.ts).to_string()).filter(|t| *t <= cap).max();
    if let Some(ts) = newest {
        tx.execute("INSERT INTO _sync_meta(k,v) VALUES('hlc', ?1) ON CONFLICT(k) DO UPDATE SET v = MAX(v, excluded.v)", [ts])?;
    }
    Ok(())
}

/// Identificatore stabile di questo database (serve ai peer per riconoscerlo).
#[allow(dead_code)] // API del motore, usata nei test
pub fn store_id(conn: &Connection) -> Result<String> {
    if let Some(v) = conn.query_row("SELECT v FROM _sync_meta WHERE k='store_id'", [], |r| r.get::<_, String>(0)).optional()? {
        return Ok(v);
    }
    let id = random_id();
    conn.execute("INSERT INTO _sync_meta(k,v) VALUES('store_id',?1)", [&id])?;
    Ok(id)
}

#[allow(dead_code)] // API del motore, usata nei test
pub fn random_id() -> String {
    use rand::RngCore;
    let mut b = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---------- raccolta ----------

fn to_json(v: Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Integer(i) => Json::from(i),
        Value::Real(f) => serde_json::Number::from_f64(f).map(Json::Number).unwrap_or(Json::Null),
        Value::Text(s) => Json::String(s),
        Value::Blob(b) => Json::String(b.iter().map(|x| format!("{x:02x}")).collect()),
    }
}

fn to_sql(v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Integer(*b as i64),
        Json::Number(n) => n.as_i64().map(Value::Integer).unwrap_or_else(|| Value::Real(n.as_f64().unwrap_or(0.0))),
        Json::String(s) => Value::Text(s.clone()),
        other => Value::Text(other.to_string()),
    }
}

/// Tutte le modifiche con istante **maggiore** di `since` (stringa ISO; vuota = tutto).
pub fn collect(conn: &Connection, since: &str) -> Result<Vec<Change>> {
    collect_inner(conn, since, false)
}

/// Come `collect`, ma include anche le righe **arrivate** da un altro dispositivo dopo `since`, qualunque sia il loro
/// timbro di modifica. Serve al server con tre o più dispositivi: una riga modificata offline su un terzo dispositivo
/// arriva tardi, con un timbro vecchio, e senza questo il primo dispositivo non la riceverebbe mai.
pub fn collect_for_pull(conn: &Connection, since: &str) -> Result<Vec<Change>> {
    collect_inner(conn, since, true)
}

fn collect_inner(conn: &Connection, since: &str, received: bool) -> Result<Vec<Change>> {
    let mut out = Vec::new();
    for t in TABLES {
        if !table_exists(conn, t)? {
            continue;
        }
        let cols = columns(conn, t)?;
        let names: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
        let also = if received { format!(" OR EXISTS (SELECT 1 FROM _received r WHERE r.tbl='{t}' AND r.row_id = {} AND r.at > ?1)", id_expr(t, &format!("{t}."))) } else { String::new() };
        let sql = format!("SELECT {}, {} AS __id FROM {t} WHERE updated_at > ?1{also} ORDER BY updated_at", names.join(","), id_expr(t, ""));
        let mut st = conn.prepare(&sql)?;
        let mut rows = st.query([since])?;
        while let Some(r) = rows.next()? {
            let mut m = Map::new();
            for (i, n) in names.iter().enumerate() {
                m.insert((*n).to_string(), to_json(r.get::<_, Value>(i)?));
            }
            let id: String = r.get(names.len())?;
            let ts = m.get("updated_at").and_then(|v| v.as_str()).unwrap_or("").to_string();
            out.push(Change { table: t.into(), id, op: "put".into(), ts, row: Some(m) });
        }
    }
    let also = if received { " OR EXISTS (SELECT 1 FROM _received r WHERE r.tbl=_tombstones.tbl AND r.row_id=_tombstones.row_id AND r.at > ?1)" } else { "" };
    let mut st = conn.prepare(&format!("SELECT tbl,row_id,deleted_at FROM _tombstones WHERE deleted_at > ?1{also} ORDER BY deleted_at"))?;
    let tombs = st
        .query_map([since], |r| Ok(Change { table: r.get(0)?, id: r.get(1)?, op: "del".into(), ts: r.get(2)?, row: None }))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    out.extend(tombs.into_iter().filter(|c| TABLES.contains(&c.table.as_str())));
    Ok(out)
}

/// Il massimo istante presente in un pacchetto (serve a far avanzare il cursore).
#[allow(dead_code)] // API del motore, usata nei test
pub fn max_ts(changes: &[Change]) -> Option<String> {
    changes.iter().map(|c| c.ts.clone()).max()
}

// ---------- applicazione ----------

fn local_row(conn: &Connection, table: &str, id: &str) -> Result<Option<(String, Map<String, Json>)>> {
    let cols = columns(conn, table)?;
    let names: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
    let sql = format!("SELECT {} FROM {table} WHERE {} = ?1", names.join(","), id_expr(table, ""));
    let row = conn
        .query_row(&sql, [id], |r| {
            let mut m = Map::new();
            for (i, n) in names.iter().enumerate() {
                m.insert((*n).to_string(), to_json(r.get::<_, Value>(i)?));
            }
            Ok(m)
        })
        .optional()?;
    Ok(row.map(|m| (m.get("updated_at").and_then(|v| v.as_str()).unwrap_or("").to_string(), m)))
}

fn tombstone(conn: &Connection, table: &str, id: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT deleted_at FROM _tombstones WHERE tbl=?1 AND row_id=?2", [table, id], |r| r.get(0)).optional()?)
}

fn upsert(conn: &Connection, table: &str, row: &Map<String, Json>) -> Result<()> {
    let cols = columns(conn, table)?;
    // solo le colonne che esistono anche qui (un dispositivo più vecchio non si rompe)
    let names: Vec<&Col> = cols.iter().filter(|c| row.contains_key(&c.name)).collect();
    if names.is_empty() {
        return Ok(());
    }
    let pk: Vec<&str> = cols.iter().filter(|c| c.pk).map(|c| c.name.as_str()).collect();
    let list = names.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(",");
    let ph = (1..=names.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
    let upd: Vec<String> = names.iter().filter(|c| !c.pk).map(|c| format!("{0}=excluded.{0}", c.name)).collect();
    let conflict = if upd.is_empty() { format!("ON CONFLICT({}) DO NOTHING", pk.join(",")) } else { format!("ON CONFLICT({}) DO UPDATE SET {}", pk.join(","), upd.join(",")) };
    let vals: Vec<Value> = names.iter().map(|c| to_sql(&row[&c.name])).collect();
    conn.execute(&format!("INSERT INTO {table} ({list}) VALUES ({ph}) {conflict}"), params_from_iter(vals))?;
    Ok(())
}

/// Esito del confronto tra la riga locale e quella remota a parità di istante: deterministico su entrambi i lati.
fn remote_wins_tie(local: &Map<String, Json>, remote: &Map<String, Json>) -> bool {
    let a = Json::Object(local.clone()).to_string();
    let b = Json::Object(remote.clone()).to_string();
    b > a
}

/// Colonne che cambiano senza che l'utente abbia modificato davvero qualcosa: riordinare una lista ritocca `sort`
/// di tutti i vicini.
const NOT_NEWS: [&str; 5] = ["updated_at", "created_at", "sort", "board_x", "board_y"];

/// A quale elemento, tra quelli che si segnalano, appartiene una riga. Le note stanno dentro un task: una nota
/// arrivata è una novità del suo task. Liste, gruppi, filtri e dipendenze non si segnalano.
fn news_of<'a>(table: &str, row: &'a Map<String, Json>) -> Option<(&'static str, &'a str)> {
    let col = match table {
        "tasks" => "id",
        "notes" => "task_id",
        _ => return None,
    };
    row.get(col).and_then(|v| v.as_str()).map(|id| (news::TASK, id))
}

/// La riga ricevuta dice qualcosa di diverso da quella che c'era? (solo sulle colonne che esistono in entrambe)
fn differs(local: &Map<String, Json>, remote: &Map<String, Json>) -> bool {
    remote.iter().any(|(k, v)| !NOT_NEWS.contains(&k.as_str()) && local.get(k).is_some_and(|l| l != v))
}

/// Unisce un pacchetto di modifiche remote nel database. Atomico: o tutto o niente.
pub fn apply(conn: &mut Connection, changes: &[Change]) -> Result<Report> {
    apply_at(conn, changes, None)
}

/// Come `apply`; con `Some(ms)` ricorda anche *quando* ogni riga è arrivata (vedi `collect_for_pull`).
pub fn apply_at(conn: &mut Connection, changes: &[Change], received_ms: Option<i64>) -> Result<Report> {
    let mut rep = Report::default();
    let at = received_ms.map(ms_to_iso);
    let note = |tx: &Connection, table: &str, id: &str| -> Result<()> {
        if let Some(at) = &at {
            tx.execute("INSERT INTO _received(tbl,row_id,at) VALUES(?1,?2,?3) ON CONFLICT(tbl,row_id) DO UPDATE SET at = excluded.at", [table, id, at])?;
        }
        Ok(())
    };
    let tx = conn.transaction()?;
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    tx.execute("INSERT OR REPLACE INTO _sync_meta(k,v) VALUES('applying','1')", [])?;

    let rank = |t: &str| TABLES.iter().position(|x| *x == t).unwrap_or(usize::MAX);
    let mut puts: Vec<&Change> = changes.iter().filter(|c| c.op == "put" && rank(&c.table) != usize::MAX).collect();
    let mut dels: Vec<&Change> = changes.iter().filter(|c| c.op == "del" && rank(&c.table) != usize::MAX).collect();
    puts.sort_by_key(|c| rank(&c.table));
    dels.sort_by_key(|c| std::cmp::Reverse(rank(&c.table)));

    for c in puts {
        let Some(row) = &c.row else { continue };
        let ts = row.get("updated_at").and_then(|v| v.as_str()).unwrap_or(&c.ts).to_string();
        if let Some(dt) = tombstone(&tx, &c.table, &c.id)? {
            if dt >= ts {
                rep.skipped += 1;
                continue;
            }
        }
        let local = local_row(&tx, &c.table, &c.id)?;
        if let Some((lts, lrow)) = &local {
            if *lts > ts || (*lts == ts && !remote_wins_tie(lrow, row)) {
                rep.skipped += 1;
                continue;
            }
        }
        upsert(&tx, &c.table, row)?;
        if let Some((kind, id)) = news_of(&c.table, row) {
            match &local {
                None if c.table == "tasks" => news::touch(&mut rep.touched, kind, id, What::New),
                Some((_, l)) if !differs(l, row) => {}
                _ => news::touch(&mut rep.touched, kind, id, What::Changed),
            }
        }
        tx.execute("DELETE FROM _tombstones WHERE tbl=?1 AND row_id=?2", [&c.table, &c.id])?;
        note(&tx, &c.table, &c.id)?;
        rep.applied += 1;
    }

    for c in dels {
        if let Some((lts, _)) = local_row(&tx, &c.table, &c.id)? {
            if lts > c.ts {
                rep.skipped += 1; // modificata dopo la cancellazione: la modifica vince
                continue;
            }
            let sql = format!("DELETE FROM {} WHERE {} = ?1", c.table, id_expr(&c.table, ""));
            tx.execute(&sql, [&c.id])?;
            rep.deleted += 1;
            if c.table == "tasks" {
                news::touch(&mut rep.touched, news::TASK, &c.id, What::Deleted);
            }
        } else {
            rep.skipped += 1;
        }
        // la lapide si registra comunque (e resta la più recente), così non risorge da un terzo dispositivo
        tx.execute(
            "INSERT INTO _tombstones(tbl,row_id,deleted_at) VALUES(?1,?2,?3)
             ON CONFLICT(tbl,row_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)",
            [&c.table, &c.id, &c.ts],
        )?;
        note(&tx, &c.table, &c.id)?;
    }

    // riferimenti a righe sparite nel frattempo: si sciolgono invece di far fallire l'intera sincronizzazione
    tx.execute_batch(
        "UPDATE tasks SET list_id=NULL WHERE list_id IS NOT NULL AND list_id NOT IN (SELECT id FROM lists);
         UPDATE tasks SET parent_id=NULL WHERE parent_id IS NOT NULL AND parent_id NOT IN (SELECT id FROM tasks);
         UPDATE task_groups SET parent_id=NULL WHERE parent_id IS NOT NULL AND parent_id NOT IN (SELECT id FROM task_groups);
         DELETE FROM notes WHERE task_id NOT IN (SELECT id FROM tasks);
         DELETE FROM task_deps WHERE task_id NOT IN (SELECT id FROM tasks) OR depends_on_id NOT IN (SELECT id FROM tasks);",
    )?;
    if column_exists(&tx, "tasks", "group_id")? {
        tx.execute_batch("UPDATE tasks SET group_id=NULL WHERE group_id IS NOT NULL AND group_id NOT IN (SELECT id FROM task_groups)")?;
    }
    advance_hlc(&tx, changes)?;
    tx.execute("DELETE FROM _sync_meta WHERE k='applying'", [])?;
    tx.commit()?;
    Ok(rep)
}

fn column_exists(conn: &Connection, table: &str, col: &str) -> Result<bool> {
    Ok(columns(conn, table)?.iter().any(|c| c.name == col))
}

/// Le lapidi più vecchie di `days` giorni si possono dimenticare (i dispositivi sincronizzati prima le hanno già viste).
pub fn prune_tombstones(conn: &Connection, days: i64) -> Result<usize> {
    let limit = ms_to_iso(now_ms() - days * 86_400_000);
    conn.execute("DELETE FROM _received WHERE at < ?1", [&limit])?;
    Ok(conn.execute("DELETE FROM _tombstones WHERE deleted_at < ?1", [limit])?)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo stesso schema creato da src/lib/schema.ts (versione ridotta ai campi che servono ai test).
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE lists (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, created_at TEXT);
             CREATE TABLE task_groups (id TEXT PRIMARY KEY NOT NULL, parent_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL, name TEXT, created_at TEXT);
             CREATE TABLE tasks (id TEXT PRIMARY KEY NOT NULL, list_id TEXT REFERENCES lists(id) ON DELETE SET NULL,
                 parent_id TEXT REFERENCES tasks(id) ON DELETE CASCADE, group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
                 title TEXT NOT NULL, completed INTEGER NOT NULL DEFAULT 0, created_at TEXT, updated_at TEXT);
             CREATE TABLE notes (id TEXT PRIMARY KEY NOT NULL, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE, body TEXT, created_at TEXT);
             CREATE TABLE filters (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, created_at TEXT);
             CREATE TABLE task_deps (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
                 depends_on_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE, created_at TEXT NOT NULL, PRIMARY KEY (task_id, depends_on_id));",
        )
        .unwrap();
        ensure(&c).unwrap();
        c
    }

    fn sleep() {
        std::thread::sleep(std::time::Duration::from_millis(4));
    }

    /// Sincronizza due database in entrambe le direzioni (come farà il trasporto).
    fn sync(a: &mut Connection, b: &mut Connection) {
        let from_a = collect(a, "").unwrap();
        apply(b, &from_a).unwrap();
        let from_b = collect(b, "").unwrap();
        apply(a, &from_b).unwrap();
    }

    fn titles(c: &Connection) -> Vec<String> {
        let mut st = c.prepare("SELECT title FROM tasks ORDER BY id").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect()
    }

    #[test]
    fn iso_roundtrip() {
        for s in ["2026-11-28T08:00:00.123Z", "1970-01-01T00:00:00.000Z", "2024-02-29T23:59:59.999Z", "2000-03-01T00:00:00.000Z", "1999-12-31T12:34:56.789Z"] {
            assert_eq!(ms_to_iso(iso_to_ms(s).unwrap()), s);
        }
        assert_eq!(iso_to_ms("1970-01-02T00:00:00.000Z"), Some(86_400_000));
        assert_eq!(iso_to_ms("2026-11-28T08:00:00Z"), iso_to_ms("2026-11-28T08:00:00.000Z"));
        assert_eq!(iso_to_ms("non una data"), None);
    }

    #[test]
    fn shift_moves_ts_and_row() {
        let mut v = vec![Change { table: "tasks".into(), id: "a".into(), op: "put".into(), ts: "2026-11-28T08:00:00.000Z".into(), row: Some(serde_json::from_str(r#"{"id":"a","updated_at":"2026-11-28T08:00:00.000Z"}"#).unwrap()) }];
        shift(&mut v, 90_000);
        assert_eq!(v[0].ts, "2026-11-28T08:01:30.000Z");
        assert_eq!(v[0].row.as_ref().unwrap()["updated_at"], "2026-11-28T08:01:30.000Z");
    }

    #[test]
    fn ensure_is_idempotent_and_backfills() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE lists (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, created_at TEXT);
                         INSERT INTO lists VALUES ('l1','Casa','2026-01-01T00:00:00.000Z');").unwrap();
        ensure(&c).unwrap();
        ensure(&c).unwrap();
        let u: String = c.query_row("SELECT updated_at FROM lists", [], |r| r.get(0)).unwrap();
        assert_eq!(u, "2026-01-01T00:00:00.000Z");
        assert_eq!(store_id(&c).unwrap(), store_id(&c).unwrap());
    }

    #[test]
    fn triggers_stamp_updates_and_tombstones() {
        let c = db();
        c.execute("INSERT INTO lists(id,name) VALUES('l1','Casa')", []).unwrap();
        let t1: String = c.query_row("SELECT updated_at FROM lists WHERE id='l1'", [], |r| r.get(0)).unwrap();
        assert!(iso_to_ms(&t1).is_some());
        sleep();
        c.execute("UPDATE lists SET name='Home' WHERE id='l1'", []).unwrap();
        let t2: String = c.query_row("SELECT updated_at FROM lists WHERE id='l1'", [], |r| r.get(0)).unwrap();
        assert!(t2 > t1);
        c.execute("DELETE FROM lists WHERE id='l1'", []).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM _tombstones WHERE tbl='lists' AND row_id='l1'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        // reinserire lo stesso id cancella la lapide
        c.execute("INSERT INTO lists(id,name) VALUES('l1','Di nuovo')", []).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM _tombstones", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn app_supplied_updated_at_is_kept() {
        let c = db();
        c.execute("INSERT INTO tasks(id,title,updated_at) VALUES('t','x','2020-05-05T05:05:05.000Z')", []).unwrap();
        let u: String = c.query_row("SELECT updated_at FROM tasks", [], |r| r.get(0)).unwrap();
        assert_eq!(u, "2020-05-05T05:05:05.000Z");
    }

    fn shift_clock(c: &Connection, ms: i64) {
        c.execute("INSERT OR REPLACE INTO _sync_meta(k,v) VALUES('clock_shift_ms', ?1)", [ms.to_string()]).unwrap();
    }

    fn stamp(c: &Connection, table: &str, id: &str) -> String {
        c.query_row(&format!("SELECT updated_at FROM {table} WHERE id=?1"), [id], |r| r.get(0)).unwrap()
    }

    #[test]
    fn stamps_never_go_back_when_the_clock_does() {
        let c = db();
        c.execute("INSERT INTO lists(id,name) VALUES('l','uno')", []).unwrap();
        let t1 = stamp(&c, "lists", "l");
        shift_clock(&c, -3_600_000); // l'orologio torna indietro di un'ora
        c.execute("UPDATE lists SET name='due' WHERE id='l'", []).unwrap();
        let t2 = stamp(&c, "lists", "l");
        assert!(t2 > t1, "la modifica dopo il salto è comunque la più recente: {t1} → {t2}");
        c.execute("UPDATE lists SET name='tre' WHERE id='l'", []).unwrap();
        assert!(stamp(&c, "lists", "l") > t2, "anche due modifiche di fila restano ordinate");
        c.execute("DELETE FROM lists WHERE id='l'", []).unwrap();
        let del: String = c.query_row("SELECT deleted_at FROM _tombstones", [], |r| r.get(0)).unwrap();
        assert!(del > t2, "la cancellazione è dopo l'ultima modifica");
    }

    #[test]
    fn app_stamp_behind_the_last_one_is_lifted_and_a_newer_one_is_kept() {
        let c = db();
        c.execute("INSERT INTO tasks(id,title) VALUES('t','a')", []).unwrap();
        let t1 = stamp(&c, "tasks", "t");
        // l'app scrive un timbro più vecchio dell'ultimo (orologio indietro): viene portato avanti
        c.execute("UPDATE tasks SET title='b', updated_at='2001-01-01T00:00:00.000Z' WHERE id='t'", []).unwrap();
        assert!(stamp(&c, "tasks", "t") > t1);
        // un timbro nel futuro scelto dall'app resta com'è
        c.execute("UPDATE tasks SET title='c', updated_at='2999-01-01T00:00:00.000Z' WHERE id='t'", []).unwrap();
        assert_eq!(stamp(&c, "tasks", "t"), "2999-01-01T00:00:00.000Z");
    }

    #[test]
    fn received_stamps_advance_the_local_clock() {
        let (a, mut b) = (db(), db());
        a.execute("INSERT INTO lists(id,name) VALUES('l','da A')", []).unwrap();
        let from_a = collect(&a, "").unwrap();
        // B ha l'orologio un'ora indietro: dopo aver ricevuto i dati da A i suoi timbri ripartono da lì
        shift_clock(&b, -3_600_000);
        apply(&mut b, &from_a).unwrap();
        b.execute("UPDATE lists SET name='ritoccata da B' WHERE id='l'", []).unwrap();
        assert!(stamp(&b, "lists", "l") > stamp(&a, "lists", "l"));
        let from_b = collect(&b, &max_ts(&from_a).unwrap()).unwrap();
        assert_eq!(from_b.len(), 1, "la modifica di B si vede dal cursore preso prima");
    }

    #[test]
    fn cursor_clock_is_not_behind_the_last_stamp() {
        let c = db();
        c.execute("INSERT INTO lists(id,name) VALUES('l','x')", []).unwrap();
        let h = hlc_ms(&c);
        assert!(h > 0);
        assert_eq!(clock_ms(&c, h - 10_000_000), h, "con l'orologio indietro vale l'ultimo timbro");
        assert_eq!(clock_ms(&c, h + 5), h + 5);
    }

    #[test]
    fn first_sync_copies_everything_and_is_idempotent() {
        let (mut a, mut b) = (db(), db());
        a.execute("INSERT INTO lists(id,name) VALUES('l1','Casa')", []).unwrap();
        a.execute("INSERT INTO tasks(id,list_id,title) VALUES('t1','l1','Latte')", []).unwrap();
        a.execute("INSERT INTO tasks(id,list_id,parent_id,title) VALUES('t2','l1','t1','Sotto')", []).unwrap();
        a.execute("INSERT INTO notes(id,task_id,body) VALUES('n1','t1','nota')", []).unwrap();
        a.execute("INSERT INTO task_deps(task_id,depends_on_id,created_at) VALUES('t2','t1','x')", []).unwrap();
        sync(&mut a, &mut b);
        assert_eq!(titles(&b), ["Latte", "Sotto"]);
        let n: i64 = b.query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0)).unwrap();
        let d: i64 = b.query_row("SELECT COUNT(*) FROM task_deps", [], |r| r.get(0)).unwrap();
        assert_eq!((n, d), (1, 1));
        let again = collect(&a, "").unwrap();
        let rep = apply(&mut b, &again).unwrap();
        assert_eq!(rep.applied, 0, "riapplicare non deve cambiare nulla");
    }

    #[test]
    fn news_are_new_or_really_changed_tasks() {
        let (mut a, mut b) = (db(), db());
        for c in [&a, &b] {
            c.execute_batch("ALTER TABLE tasks ADD COLUMN sort REAL NOT NULL DEFAULT 0").unwrap();
        }
        let send = |a: &Connection, b: &mut Connection| apply(b, &collect(a, "").unwrap()).unwrap().touched;
        let is = |id: &str, what: What| Touched { kind: news::TASK, id: id.into(), what };
        a.execute("INSERT INTO lists(id,name) VALUES('l','Casa')", []).unwrap();
        a.execute("INSERT INTO tasks(id,title) VALUES('t','uno')", []).unwrap();
        a.execute("INSERT INTO notes(id,task_id,body) VALUES('n','t','x')", []).unwrap();
        assert_eq!(send(&a, &mut b), [is("t", What::New)], "il task con la sua nota è una novità sola; la lista non conta");
        assert!(send(&a, &mut b).is_empty(), "rimandare gli stessi dati non segnala nulla");
        sleep();
        a.execute("UPDATE tasks SET sort=5 WHERE id='t'", []).unwrap();
        assert!(send(&a, &mut b).is_empty(), "un riordino non è una novità");
        sleep();
        a.execute("UPDATE tasks SET completed=1 WHERE id='t'", []).unwrap();
        assert_eq!(send(&a, &mut b), [is("t", What::Changed)]);
        a.execute("INSERT INTO notes(id,task_id,body) VALUES('n2','t','altra')", []).unwrap();
        assert_eq!(send(&a, &mut b), [is("t", What::Changed)], "una nota nuova è una novità del task");
        assert!(send(&b, &mut a).is_empty(), "ciò che torna indietro non è una novità per chi l'ha scritto");
        sleep();
        a.execute("DELETE FROM tasks WHERE id='t'", []).unwrap();
        assert_eq!(send(&a, &mut b), [is("t", What::Deleted)]);
    }

    #[test]
    fn last_writer_wins() {
        let (mut a, mut b) = (db(), db());
        a.execute("INSERT INTO tasks(id,title) VALUES('t','originale')", []).unwrap();
        sync(&mut a, &mut b);
        sleep();
        a.execute("UPDATE tasks SET title='da A' WHERE id='t'", []).unwrap();
        sleep();
        b.execute("UPDATE tasks SET title='da B' WHERE id='t'", []).unwrap();
        sync(&mut a, &mut b);
        assert_eq!(titles(&a), ["da B"]);
        assert_eq!(titles(&b), ["da B"]);
    }

    #[test]
    fn tie_converges_to_same_value() {
        let (mut a, mut b) = (db(), db());
        let ts = "2026-11-28T10:00:00.000Z";
        a.execute("INSERT INTO tasks(id,title,updated_at) VALUES('t','alfa',?1)", [ts]).unwrap();
        b.execute("INSERT INTO tasks(id,title,updated_at) VALUES('t','beta',?1)", [ts]).unwrap();
        sync(&mut a, &mut b);
        assert_eq!(titles(&a), titles(&b));
    }

    #[test]
    fn delete_propagates_with_children() {
        let (mut a, mut b) = (db(), db());
        a.execute("INSERT INTO tasks(id,title) VALUES('p','padre')", []).unwrap();
        a.execute("INSERT INTO tasks(id,parent_id,title) VALUES('c','p','figlio')", []).unwrap();
        a.execute("INSERT INTO notes(id,task_id,body) VALUES('n','c','x')", []).unwrap();
        sync(&mut a, &mut b);
        sleep();
        b.execute("DELETE FROM tasks WHERE id='p'", []).unwrap(); // cascata: figlio e nota spariscono
        sync(&mut a, &mut b);
        assert!(titles(&a).is_empty());
        let n: i64 = a.query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn edit_after_delete_resurrects_edit_before_delete_does_not() {
        let (mut a, mut b) = (db(), db());
        a.execute("INSERT INTO tasks(id,title) VALUES('t','x')", []).unwrap();
        sync(&mut a, &mut b);
        sleep();
        a.execute("DELETE FROM tasks WHERE id='t'", []).unwrap(); // A cancella
        sleep();
        b.execute("UPDATE tasks SET title='modificato dopo' WHERE id='t'", []).unwrap(); // B modifica DOPO
        sync(&mut a, &mut b);
        assert_eq!(titles(&a), ["modificato dopo"]);
        assert_eq!(titles(&b), ["modificato dopo"]);

        // all'inverso: B modifica prima, A cancella dopo → resta cancellato
        let (mut a, mut b) = (db(), db());
        a.execute("INSERT INTO tasks(id,title) VALUES('t','x')", []).unwrap();
        sync(&mut a, &mut b);
        sleep();
        b.execute("UPDATE tasks SET title='modificato prima' WHERE id='t'", []).unwrap();
        sleep();
        a.execute("DELETE FROM tasks WHERE id='t'", []).unwrap();
        sync(&mut a, &mut b);
        assert!(titles(&a).is_empty() && titles(&b).is_empty());
    }

    #[test]
    fn deleted_list_unlinks_tasks_instead_of_failing() {
        let (mut a, mut b) = (db(), db());
        a.execute("INSERT INTO lists(id,name) VALUES('l','Casa')", []).unwrap();
        a.execute("INSERT INTO tasks(id,list_id,title) VALUES('t','l','x')", []).unwrap();
        sync(&mut a, &mut b);
        sleep();
        a.execute("DELETE FROM lists WHERE id='l'", []).unwrap();
        sleep();
        b.execute("UPDATE tasks SET title='y' WHERE id='t'", []).unwrap(); // B tocca il task della lista cancellata
        sync(&mut a, &mut b);
        for c in [&a, &b] {
            let l: Option<String> = c.query_row("SELECT list_id FROM tasks WHERE id='t'", [], |r| r.get(0)).unwrap();
            assert_eq!(l, None);
        }
    }

    #[test]
    fn unknown_columns_are_not_dropped_and_extra_are_ignored() {
        let (mut a, mut b) = (db(), db());
        a.execute_batch("ALTER TABLE tasks ADD COLUMN extra TEXT; INSERT INTO tasks(id,title,extra) VALUES('t','x','nuovo campo')").unwrap();
        ensure(&a).unwrap();
        sync(&mut a, &mut b); // b non ha `extra`: non deve fallire
        assert_eq!(titles(&b), ["x"]);
        // ...e se b modifica, a non perde `extra`
        sleep();
        b.execute("UPDATE tasks SET title='y' WHERE id='t'", []).unwrap();
        sync(&mut a, &mut b);
        let e: String = a.query_row("SELECT extra FROM tasks", [], |r| r.get(0)).unwrap();
        assert_eq!(e, "nuovo campo");
        assert_eq!(titles(&a), ["y"]);
    }

    #[test]
    fn three_devices_converge_and_deletion_does_not_resurrect() {
        let (mut a, mut b, mut c) = (db(), db(), db());
        a.execute("INSERT INTO tasks(id,title) VALUES('t','x')", []).unwrap();
        sync(&mut a, &mut b);
        sync(&mut b, &mut c);
        sleep();
        a.execute("DELETE FROM tasks WHERE id='t'", []).unwrap();
        sync(&mut a, &mut b);
        sync(&mut b, &mut c);
        sync(&mut c, &mut a); // c non deve riportare in vita il task
        assert!(titles(&a).is_empty() && titles(&b).is_empty() && titles(&c).is_empty());
    }

    #[test]
    fn late_row_from_a_third_device_reaches_the_first_one() {
        // `s` è il server (il PC); a e c sono due telefoni. c lavora offline con un timbro vecchio e arriva dopo che
        // a ha già preso tutto: a deve riceverla lo stesso.
        let (mut s, c) = (db(), db());
        s.execute("INSERT INTO tasks(id,title) VALUES('t1','uno')", []).unwrap();
        c.execute("INSERT INTO tasks(id,title) VALUES('t2','offline')", []).unwrap();
        sleep();
        // a si sincronizza: il suo cursore passa oltre il timbro di t2
        let cursor_a = ms_to_iso(now_ms());
        sleep();
        // c arriva solo adesso, con il timbro di prima
        let from_c = collect(&c, "").unwrap();
        apply_at(&mut s, &from_c, Some(now_ms())).unwrap();
        let by_stamp = collect(&s, &cursor_a).unwrap();
        assert!(!by_stamp.iter().any(|x| x.id == "t2"), "con il solo timbro di modifica la riga si perderebbe");
        let pull = collect_for_pull(&s, &cursor_a).unwrap();
        assert!(pull.iter().any(|x| x.id == "t2"));
        assert!(!pull.iter().any(|x| x.id == "t1"), "ciò che a ha già non torna");
        // una cancellazione tardiva funziona allo stesso modo
        s.execute("DELETE FROM tasks WHERE id='t1'", []).unwrap();
        sleep();
        let d = db();
        d.execute("INSERT INTO tasks(id,title) VALUES('t1','uno')", []).unwrap();
        d.execute("DELETE FROM tasks WHERE id='t1'", []).unwrap();
        sleep();
        let cursor_a2 = ms_to_iso(now_ms());
        sleep();
        let dels = collect(&d, "").unwrap();
        apply_at(&mut s, &dels, Some(now_ms())).unwrap();
        assert!(collect_for_pull(&s, &cursor_a2).unwrap().iter().any(|x| x.id == "t1" && x.op == "del"));
        // la tabella si pulisce con le lapidi
        s.execute("UPDATE _received SET at='2000-01-01T00:00:00.000Z'", []).unwrap();
        prune_tombstones(&s, 90).unwrap();
        let n: i64 = s.query_row("SELECT COUNT(*) FROM _received", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn cursor_collects_only_newer() {
        let a = db();
        a.execute("INSERT INTO lists(id,name) VALUES('l1','uno')", []).unwrap();
        let first = collect(&a, "").unwrap();
        let cur = max_ts(&first).unwrap();
        sleep();
        a.execute("INSERT INTO lists(id,name) VALUES('l2','due')", []).unwrap();
        let next = collect(&a, &cur).unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "l2");
    }

    #[test]
    fn skew_correction_makes_an_old_clock_lose() {
        // A ha l'orologio indietro di un'ora: la sua modifica (più recente nei fatti) sembra più vecchia
        let (a, mut b) = (db(), db());
        b.execute("INSERT INTO tasks(id,title,updated_at) VALUES('t','di B','2026-11-28T10:00:00.000Z')", []).unwrap();
        a.execute("INSERT INTO tasks(id,title,updated_at) VALUES('t','di A','2026-11-28T09:30:00.000Z')", []).unwrap(); // orologio -1h: in realtà 10:30
        let mut from_a = collect(&a, "").unwrap();
        shift(&mut from_a, 3_600_000);
        apply(&mut b, &from_a).unwrap();
        assert_eq!(titles(&b), ["di A"]);
    }

    #[test]
    fn failed_apply_rolls_back() {
        let mut b = db();
        let bad = Change { table: "tasks".into(), id: "x".into(), op: "put".into(), ts: "2026-01-01T00:00:00.000Z".into(),
            row: Some(serde_json::from_str(r#"{"id":"x","title":null,"updated_at":"2026-01-01T00:00:00.000Z"}"#).unwrap()) }; // title NOT NULL
        let ok = Change { table: "lists".into(), id: "l".into(), op: "put".into(), ts: "2026-01-01T00:00:00.000Z".into(),
            row: Some(serde_json::from_str(r#"{"id":"l","name":"ok","updated_at":"2026-01-01T00:00:00.000Z"}"#).unwrap()) };
        assert!(apply(&mut b, &[ok, bad]).is_err());
        let n: i64 = b.query_row("SELECT COUNT(*) FROM lists", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "niente a metà");
        // il flag `applying` non deve restare acceso
        let n: i64 = b.query_row("SELECT COUNT(*) FROM _sync_meta WHERE k='applying'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn prune_keeps_recent_tombstones() {
        let c = db();
        c.execute("INSERT INTO lists(id,name) VALUES('l','x')", []).unwrap();
        c.execute("DELETE FROM lists", []).unwrap();
        c.execute("INSERT INTO _tombstones VALUES('lists','vecchia','2001-01-01T00:00:00.000Z')", []).unwrap();
        assert_eq!(prune_tombstones(&c, 90).unwrap(), 1);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM _tombstones", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }
}
