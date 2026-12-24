use super::*;

struct Dev(Store, std::path::PathBuf, &'static str);
impl Drop for Dev {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.1);
    }
}
fn dev(name: &'static str) -> Dev {
    let p = std::env::temp_dir().join(format!("toodly-memos-{name}-{}.db", new_id()));
    Dev(Store::open(&p).unwrap(), p, name)
}

/// Lo stesso giro di `sync/memos.rs`, senza rete.
fn sync(phone: &Dev, pc: &Dev) -> (Merged, Merged) {
    let have = phone.0.index().unwrap();
    let theirs: Vec<String> = pc.0.index().unwrap().into_iter().filter(|x| !have.contains(x)).map(|x| x.id).collect();
    let server: Vec<IndexEntry> = pc.0.index().unwrap();
    let incoming = pc.0.outgoing(&theirs).unwrap();
    let a = phone.0.merge(&incoming, pc.2).unwrap();
    let send: Vec<String> = phone.0.index().unwrap().into_iter().filter(|x| !server.contains(x)).map(|x| x.id).collect();
    let out = phone.0.outgoing(&send).unwrap();
    let b = pc.0.merge(&out, phone.2).unwrap();
    (a, b)
}

fn draft(id: &str, text: &str) -> Draft {
    Draft { id: id.into(), title: "t".into(), body: text.into(), text: text.into(), ..Default::default() }
}
fn body(d: &Dev, id: &str) -> String {
    d.0.get(id).unwrap().unwrap().memo.body
}
fn conflicted(d: &Dev, id: &str) -> bool {
    d.0.get(id).unwrap().unwrap().conflict.is_some()
}

#[test]
fn saving_the_same_content_changes_nothing() {
    let a = dev("a");
    assert!(a.0.save(draft("n", "uno")).unwrap().changed);
    let before = a.0.get("n").unwrap().unwrap().memo;
    assert!(!a.0.save(draft("n", "uno")).unwrap().changed);
    assert_eq!(a.0.get("n").unwrap().unwrap().memo, before);
}

#[test]
fn edits_travel_both_ways_without_conflicts() {
    let (ph, pc) = (dev("phone"), dev("pc"));
    ph.0.save(draft("n", "uno")).unwrap();
    let (_, b) = sync(&ph, &pc);
    assert_eq!(b.touched.len(), 1);
    assert_eq!(body(&pc, "n"), "uno");
    for i in 0..100 {
        pc.0.save(draft("n", &format!("pc {i}"))).unwrap();
    }
    sync(&ph, &pc);
    assert_eq!(body(&ph, "n"), "pc 99");
    assert!(!conflicted(&ph, "n") && !conflicted(&pc, "n"));
    ph.0.save(draft("n", "tel")).unwrap();
    sync(&ph, &pc);
    assert_eq!(body(&pc, "n"), "tel");
    assert!(!conflicted(&pc, "n"));
    let (a, b) = sync(&ph, &pc);
    assert_eq!((a.applied, b.applied, a.touched.len() + b.touched.len()), (0, 0, 0), "un secondo giro non fa nulla");
}

fn make_conflict() -> (Dev, Dev) {
    let (ph, pc) = (dev("phone"), dev("pc"));
    ph.0.save(draft("n", "base")).unwrap();
    sync(&ph, &pc);
    ph.0.save(draft("n", "dal telefono")).unwrap();
    pc.0.save(draft("n", "dal pc")).unwrap();
    sync(&ph, &pc);
    (ph, pc)
}

#[test]
fn concurrent_edits_wait_for_the_user_and_each_keeps_its_own() {
    let (ph, pc) = make_conflict();
    assert!(conflicted(&ph, "n") && conflicted(&pc, "n"));
    assert_eq!((body(&ph, "n").as_str(), body(&pc, "n").as_str()), ("dal telefono", "dal pc"));
    assert_eq!(ph.0.get("n").unwrap().unwrap().conflict.unwrap().memo.body, "dal pc");
    let (a, b) = sync(&ph, &pc);
    assert_eq!(a.conflicts + b.conflicts, 0, "lo stesso conflitto non si segnala due volte");
}

#[test]
fn choosing_on_one_side_aligns_the_other() {
    for keep_theirs in [false, true] {
        let (ph, pc) = make_conflict();
        ph.0.resolve("n", keep_theirs).unwrap();
        sync(&ph, &pc);
        let want = if keep_theirs { "dal pc" } else { "dal telefono" };
        assert_eq!(body(&ph, "n"), want);
        assert_eq!(body(&pc, "n"), want);
        assert!(!conflicted(&ph, "n") && !conflicted(&pc, "n"));
    }
}

#[test]
fn the_same_text_written_twice_is_not_a_conflict() {
    let (ph, pc) = (dev("phone"), dev("pc"));
    ph.0.save(draft("n", "base")).unwrap();
    sync(&ph, &pc);
    ph.0.save(draft("n", "uguale")).unwrap();
    pc.0.save(draft("n", "uguale")).unwrap();
    sync(&ph, &pc);
    assert!(!conflicted(&ph, "n") && !conflicted(&pc, "n"));
    assert_eq!(ph.0.index().unwrap(), pc.0.index().unwrap());
}

#[test]
fn an_edit_beats_a_deletion_and_deletions_travel() {
    for edit_on_phone in [true, false] {
        let (ph, pc) = (dev("phone"), dev("pc"));
        ph.0.save(draft("n", "base")).unwrap();
        sync(&ph, &pc);
        let (editor, deleter) = if edit_on_phone { (&ph, &pc) } else { (&pc, &ph) };
        editor.0.save(draft("n", "modificata")).unwrap();
        deleter.0.trash("n").unwrap();
        sync(&ph, &pc);
        sync(&ph, &pc);
        for d in [&ph, &pc] {
            assert_eq!(d.0.list(false).unwrap().len(), 1);
            assert_eq!(body(d, "n"), "modificata");
        }
        deleter.0.trash("n").unwrap();
        sync(&ph, &pc);
        assert_eq!(editor.0.list(false).unwrap().len(), 0);
        assert_eq!(editor.0.list(true).unwrap().len(), 1);
    }
}

#[test]
fn trash_expires_and_does_not_come_back() {
    let (ph, pc) = (dev("phone"), dev("pc"));
    ph.0.save(draft("n", "x")).unwrap();
    sync(&ph, &pc);
    ph.0.trash("n").unwrap();
    assert_eq!(ph.0.gc(now_ms() + 31 * 86_400_000).unwrap(), 1);
    assert!(ph.0.get("n").unwrap().is_none());
    sync(&ph, &pc);
    assert!(pc.0.get("n").unwrap().is_none());
    ph.0.gc(now_ms() + 91 * 86_400_000).unwrap();
    assert!(ph.0.index().unwrap().is_empty());
}

#[test]
fn backup_roundtrip() {
    let a = dev("a");
    a.0.save(draft("n", "uno")).unwrap();
    let dump = a.0.dump().unwrap();
    let b = dev("b");
    assert_eq!(b.0.load(&dump, false).unwrap(), 1);
    assert_eq!(b.0.load(&dump, false).unwrap(), 0);
    assert_eq!(body(&b, "n"), "uno");
    b.0.save(draft("altra", "due")).unwrap();
    assert_eq!(b.0.load(&dump, true).unwrap(), 1);
    assert_eq!(b.0.list(false).unwrap().len(), 1);
}

#[test]
fn a_sync_arriving_while_typing_is_not_overwritten() {
    let (ph, pc) = (dev("phone"), dev("pc"));
    ph.0.save(draft("n", "base")).unwrap();
    sync(&ph, &pc);
    let base = ph.0.get("n").unwrap().unwrap().memo.ver;
    pc.0.save(draft("n", "dal pc")).unwrap();
    sync(&ph, &pc);
    let r = ph.0.save(Draft { base, ..draft("n", "scritto intanto") }).unwrap();
    assert!(r.conflict && conflicted(&ph, "n"));
    assert_eq!(body(&ph, "n"), "scritto intanto");
    sync(&ph, &pc);
    assert!(conflicted(&pc, "n"));
    assert_eq!(body(&pc, "n"), "dal pc");
}

#[test]
fn wipe_removes_everything() {
    let dir = std::env::temp_dir().join(format!("toodly-memo-wipe-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let s = Store::open(&dir.join(FILE)).unwrap();
    s.save(Draft { id: "a".into(), title: "x".into(), ..Default::default() }).unwrap();
    s.save(Draft { id: "b".into(), title: "y".into(), ..Default::default() }).unwrap();
    s.trash("b").unwrap();
    s.wipe().unwrap();
    assert!(s.list(false).unwrap().is_empty() && s.list(true).unwrap().is_empty() && s.index().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
