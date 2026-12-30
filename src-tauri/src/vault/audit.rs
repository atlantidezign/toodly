//! Controllo delle password: deboli, riusate, con il nome del sito dentro, con uno schema ripetuto.
//!
//! Gira tutto in Rust sul dispositivo: all'interfaccia arrivano solo gli id e il tipo di problema,
//! mai le password né le parti che hanno in comune. Sono segnalazioni: nulla obbliga a cambiarle.

use serde::Serialize;
use std::collections::HashMap;

/// Dati di una voce necessari al controllo.
pub struct Subject<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub url: &'a str,
    pub password: &'a str,
    /// Da quando è in uso questa password (ultimo cambio, altrimenti creazione).
    pub since: &'a str,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Finding {
    pub id: String,
    pub weak: bool,
    /// Altre voci con la stessa identica password.
    pub reused: Vec<String>,
    /// La password contiene il nome del sito o della voce.
    pub site: bool,
    /// Altre voci con una password diversa ma costruita allo stesso modo.
    pub similar: Vec<String>,
    /// Non cambiata da prima della data richiesta.
    pub old: bool,
    /// Serve all'interfaccia per ricordare una segnalazione ignorata finché la password non cambia.
    pub since: String,
}

/// Parole troppo generiche per essere considerate il nome di un sito.
const GENERIC: &[&str] = &[
    "account", "admin", "bank", "banca", "cloud", "email", "home", "http", "https", "login", "mail", "online",
    "pass", "password", "portal", "portale", "secure", "shop", "site", "sito", "user", "utente", "web", "webmail", "www",
    "accounts", "signin", "info", "test", "mobile", "personal", "personale",
];

/// Basi molto comuni: seguite o precedute da numeri e simboli restano facili da indovinare.
pub(crate) const COMMON: &[&str] = &[
    "password", "passw0rd", "p@ssword", "p@ssw0rd", "qwerty", "qwertyuiop", "asdfgh", "admin", "administrator", "welcome",
    "benvenuto", "letmein", "iloveyou", "ciao", "ciaociao", "amore", "juventus", "andrea", "francesco", "changeme", "segreta",
    "abc", "abcd", "abcdef", "test", "prova",
];

fn is_weak(pw: &str) -> bool {
    let n = pw.chars().count();
    if n < 8 {
        return true;
    }
    let mut distinct: Vec<char> = pw.chars().collect();
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.len() <= 3 {
        return true;
    }
    let mut pool = 0u32;
    if pw.chars().any(|c| c.is_lowercase()) {
        pool += 26;
    }
    if pw.chars().any(|c| c.is_uppercase()) {
        pool += 26;
    }
    if pw.chars().any(|c| c.is_numeric()) {
        pool += 10;
    }
    if pw.chars().any(|c| !c.is_alphanumeric()) {
        pool += 32;
    }
    if (n as f64) * f64::from(pool.max(2)).log2() < 45.0 {
        return true;
    }
    let lower = pw.to_lowercase();
    let base = lower.trim_matches(|c: char| !c.is_alphabetic());
    n < 14 && (base.is_empty() || COMMON.contains(&base))
}

fn lower_chars(s: &str) -> Vec<char> {
    s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

/// Sostituzioni tipiche (`p1pp0` → `pippo`): stesso numero di caratteri, così le posizioni coincidono.
fn unleet(c: char) -> char {
    match c {
        '0' => 'o',
        '1' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        c => c,
    }
}

/// Nomi che identificano la voce: parti del dominio e parole del titolo, dal più lungo.
fn site_tokens(title: &str, url: &str) -> Vec<Vec<char>> {
    let mut words: Vec<String> = Vec::new();
    let url = url.trim().to_lowercase();
    let rest = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
    let mut labels: Vec<&str> = host.split('.').collect();
    if labels.len() > 1 {
        labels.pop(); // il dominio di primo livello non identifica il sito
    }
    for label in labels {
        words.push(label.to_string());
        words.extend(label.split('-').map(String::from));
    }
    let title = title.to_lowercase();
    let parts: Vec<&str> = title.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
    words.extend(parts.iter().map(|p| p.to_string()));
    words.push(parts.concat());
    let mut out: Vec<Vec<char>> = words
        .iter()
        .filter(|w| w.chars().count() >= 4 && !GENERIC.contains(&w.as_str()) && !w.chars().all(|c| c.is_numeric()))
        .map(|w| w.chars().collect())
        .collect();
    out.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    out.dedup();
    out
}

fn find(hay: &[char], needle: &[char]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// La password senza il nome del sito, se lo contiene.
fn strip_site(pw: &[char], tokens: &[Vec<char>]) -> Option<Vec<char>> {
    let plain: Vec<char> = pw.iter().copied().map(unleet).collect();
    tokens.iter().find_map(|t| {
        let at = find(pw, t).or_else(|| find(&plain, t))?;
        Some(pw[..at].iter().chain(&pw[at + t.len()..]).copied().collect())
    })
}

/// `true` se bastano al più `k` inserimenti, cancellazioni o sostituzioni per passare da `a` a `b`.
fn within(a: &[char], b: &[char], k: usize) -> bool {
    if a.len().abs_diff(b.len()) > k {
        return false;
    }
    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[same..], &b[same..]);
    if a.is_empty() || b.is_empty() {
        return a.len().max(b.len()) <= k;
    }
    k > 0 && (within(&a[1..], &b[1..], k - 1) || within(&a[1..], b, k - 1) || within(a, &b[1..], k - 1))
}

struct Shape {
    full: Vec<char>,
    /// La password senza il nome del sito (`None` se non lo contiene).
    rest: Option<Vec<char>>,
}

/// Due password diverse costruite allo stesso modo.
fn same_pattern(a: &Shape, b: &Shape) -> bool {
    // nome del sito + stessa coda (o quasi): pippo123bc / pluto123abc
    if let (Some(x), Some(y)) = (&a.rest, &b.rest) {
        let short = x.len().min(y.len());
        if short >= 3 && (x == y || (short >= 4 && within(x, y, 1))) {
            return true;
        }
    }
    // lungo inizio o lunga fine in comune, tolto il nome del sito
    let x = a.rest.as_deref().unwrap_or(&a.full);
    let y = b.rest.as_deref().unwrap_or(&b.full);
    let prefix = x.iter().zip(y).take_while(|(p, q)| p == q).count();
    let suffix = x.iter().rev().zip(y.iter().rev()).take_while(|(p, q)| p == q).count();
    let shared = prefix.max(suffix);
    if shared >= 5 && shared * 5 >= x.len().max(y.len()) * 2 {
        return true;
    }
    // quasi identiche: cambia un numero o poco più
    a.full.len().min(b.full.len()) >= 8 && within(&a.full, &b.full, 2)
}

/// Esamina le voci con una password e restituisce solo quelle con almeno una segnalazione.
/// `old_before` (`AAAA-MM-GG`): le password in uso da prima di quel giorno sono «vecchie»; `None` = non si controlla.
pub fn audit(subjects: &[Subject], old_before: Option<&str>) -> Vec<Finding> {
    let list: Vec<&Subject> = subjects.iter().filter(|s| !s.password.is_empty()).collect();
    let shapes: Vec<Shape> = list
        .iter()
        .map(|s| {
            let full = lower_chars(s.password);
            let rest = strip_site(&full, &site_tokens(s.title, s.url));
            Shape { full, rest }
        })
        .collect();
    let mut by_password: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, s) in list.iter().enumerate() {
        by_password.entry(s.password).or_default().push(i);
    }
    let mut similar: Vec<Vec<String>> = vec![Vec::new(); list.len()];
    for i in 0..list.len() {
        for j in i + 1..list.len() {
            if list[i].password != list[j].password && same_pattern(&shapes[i], &shapes[j]) {
                similar[i].push(list[j].id.to_string());
                similar[j].push(list[i].id.to_string());
            }
        }
    }
    list.iter()
        .enumerate()
        .zip(similar)
        .filter_map(|((i, s), similar)| {
            let reused: Vec<String> = by_password[s.password].iter().filter(|&&j| j != i).map(|&j| list[j].id.to_string()).collect();
            // le date sono ISO: i primi dieci caratteri si confrontano come testo
            let old = old_before.is_some_and(|limit| s.since.get(..10).is_some_and(|day| day < limit));
            let f = Finding { id: s.id.to_string(), weak: is_weak(s.password), reused, site: shapes[i].rest.is_some(), similar, old, since: s.since.to_string() };
            (f.old || f.weak || f.site || !f.reused.is_empty() || !f.similar.is_empty()).then_some(f)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rows: &[(&str, &str, &str, &str)]) -> HashMap<String, Finding> {
        let subjects: Vec<Subject> = rows.iter().map(|(id, title, url, pw)| Subject { id, title, url, password: pw, since: "2026-01-01" }).collect();
        audit(&subjects, None).into_iter().map(|f| (f.id.clone(), f)).collect()
    }

    #[test]
    fn strong_unrelated_passwords_are_not_reported() {
        let r = run(&[
            ("a", "Pippo", "https://pippo.example", "vT9#qLm2!xZr8Wd"),
            ("b", "Pluto", "https://pluto.example", "Hs4&nBe7@kQy1Ju"),
            ("c", "Vuota", "", ""),
        ]);
        assert!(r.is_empty(), "{r:?}");
    }

    #[test]
    fn weak_passwords() {
        for pw in ["abc", "12345678", "aaaaaaaaaaaa", "password123!", "Qwerty2024", "ciaociao99", "390212345678"] {
            assert!(is_weak(pw), "{pw}");
        }
        for pw in ["vT9#qLm2!xZr", "correct horse battery staple", "Zq8mVx2LpR4t"] {
            assert!(!is_weak(pw), "{pw}");
        }
    }

    #[test]
    fn reused_passwords_list_the_other_entries() {
        let r = run(&[("a", "Uno", "", "vT9#qLm2!xZr8Wd"), ("b", "Due", "", "vT9#qLm2!xZr8Wd"), ("c", "Tre", "", "Hs4&nBe7@kQy1Ju")]);
        assert_eq!(r["a"].reused, ["b"]);
        assert_eq!(r["b"].reused, ["a"]);
        assert!(r["a"].similar.is_empty() && !r.contains_key("c"));
    }

    #[test]
    fn site_name_plus_the_same_tail_is_a_pattern() {
        let r = run(&[("a", "Primo", "https://www.pippo.it/login", "pippo123bc"), ("b", "Secondo", "pluto.com", "pluto123abc")]);
        assert!(r["a"].site && r["b"].site);
        assert_eq!(r["a"].similar, ["b"]);
        assert_eq!(r["b"].similar, ["a"]);
    }

    #[test]
    fn site_name_is_found_in_the_title_and_with_substitutions() {
        let r = run(&[("a", "ALI EXPRESS", "", "Al1Express!77xq"), ("b", "Adobe", "", "ADOBE!77xq-Zk")]);
        assert!(r["a"].site && r["b"].site);
        // generico: "mail" non è il nome di un sito
        assert!(!run(&[("m", "Mail", "https://mail.example.org", "Xmail#82kdLqPz")]).contains_key("m"));
    }

    #[test]
    fn shared_head_or_tail_without_the_site_name() {
        let r = run(&[("a", "Uno", "", "Gatto#Rosso91"), ("b", "Due", "", "Verde#Rosso91"), ("c", "Tre", "", "Estate2025!x"), ("d", "Quattro", "", "Estate2026!x")]);
        assert_eq!(r["a"].similar, ["b"]);
        assert_eq!(r["c"].similar, ["d"]);
    }

    #[test]
    fn passwords_unchanged_for_a_long_time() {
        let strong = "vT9#qLm2!xZr8Wd";
        let subjects = [
            Subject { id: "vecchia", title: "Uno", url: "", password: strong, since: "2023-05-01T10:00:00.000Z" },
            Subject { id: "recente", title: "Due", url: "", password: "Hs4&nBe7@kQy1Ju", since: "2026-05-01T10:00:00.000Z" },
            Subject { id: "senza-data", title: "Tre", url: "", password: "Zq8mVx2LpR4t!e", since: "" },
        ];
        let found = audit(&subjects, Some("2024-01-01"));
        assert_eq!(found.iter().map(|f| (f.id.as_str(), f.old)).collect::<Vec<_>>(), [("vecchia", true)]);
        assert!(audit(&subjects, None).is_empty());
    }

    #[test]
    fn edit_distance_bound() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        assert!(within(&c("123bc"), &c("123abc"), 1));
        assert!(!within(&c("123bc"), &c("124abc"), 1));
        assert!(within(&c("abc"), &c("abc"), 0));
        assert!(within(&c(""), &c("ab"), 2) && !within(&c(""), &c("abc"), 2));
    }
}
