//! Sincronizzazione delle note: niente cursori. Il telefono manda l'elenco delle versioni che ha; il PC risponde
//! con le note diverse e con il proprio elenco; il telefono unisce e rimanda ciò che il PC non ha.
//! Un PC che non conosce le note risponde «operazione sconosciuta» e non si perde nulla.

use serde_json::{json, Value};

use crate::memos::{IndexEntry, Memo, Merged, Store};

/// Lato server: note che il telefono non ha (o ha diverse) e il proprio elenco.
pub fn offer(store: &Store, have: &Value) -> Result<Value, String> {
    let have: Vec<IndexEntry> = serde_json::from_value(have.clone()).map_err(|e| e.to_string())?;
    let index = store.index()?;
    let ids: Vec<String> = index.iter().filter(|x| !have.contains(x)).map(|x| x.id.clone()).collect();
    Ok(json!({ "state": "ok", "memos": store.outgoing(&ids)?, "index": index }))
}

/// Lato server: unisce quello che il telefono rimanda.
pub fn accept(store: &Store, memos: &Value, device: &str) -> Result<Merged, String> {
    let memos: Vec<Memo> = serde_json::from_value(memos.clone()).map_err(|e| e.to_string())?;
    store.merge(&memos, device)
}

/// Lato client: unisce la risposta e prepara ciò che va rimandato.
pub fn answer(store: &Store, reply: &Value, device: &str) -> Result<(Merged, Vec<Memo>, usize), String> {
    let theirs: Vec<Memo> = serde_json::from_value(reply["memos"].clone()).map_err(|e| e.to_string())?;
    let index: Vec<IndexEntry> = serde_json::from_value(reply["index"].clone()).map_err(|e| e.to_string())?;
    let rep = store.merge(&theirs, device)?;
    let ids: Vec<String> = store.index()?.into_iter().filter(|x| !index.contains(x)).map(|x| x.id).collect();
    Ok((rep, store.outgoing(&ids)?, theirs.len()))
}
