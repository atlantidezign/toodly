//! Generatore di password con il CSPRNG del sistema operativo (mai `Math.random`).

use super::error::{Result, VaultError};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?/";
const AMBIGUOUS: &str = "O0oIl1|";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct GenOptions {
    pub length: usize,
    pub lower: bool,
    pub upper: bool,
    pub digits: bool,
    pub symbols: bool,
    pub exclude_ambiguous: bool,
}

impl Default for GenOptions {
    fn default() -> Self {
        GenOptions { length: 20, lower: true, upper: true, digits: true, symbols: true, exclude_ambiguous: false }
    }
}

/// Numero casuale uniforme in `0..n` (rifiuto per evitare il "modulo bias").
fn rand_below(n: usize) -> usize {
    assert!(n > 0 && n <= u32::MAX as usize);
    let n = n as u32;
    let zone = u32::MAX - (u32::MAX % n);
    loop {
        let v = OsRng.next_u32();
        if v < zone {
            return (v % n) as usize;
        }
    }
}

fn pool(set: &str, exclude_ambiguous: bool) -> Vec<char> {
    set.chars().filter(|c| !(exclude_ambiguous && AMBIGUOUS.contains(*c))).collect()
}

pub fn generate(o: &GenOptions) -> Result<String> {
    let mut classes: Vec<Vec<char>> = Vec::new();
    if o.lower {
        classes.push(pool(LOWER, o.exclude_ambiguous));
    }
    if o.upper {
        classes.push(pool(UPPER, o.exclude_ambiguous));
    }
    if o.digits {
        classes.push(pool(DIGITS, o.exclude_ambiguous));
    }
    if o.symbols {
        classes.push(pool(SYMBOLS, o.exclude_ambiguous));
    }
    if classes.is_empty() {
        return Err(VaultError::Invalid("generator: select at least one character class".into()));
    }
    if o.length < classes.len() || o.length > 256 {
        return Err(VaultError::Invalid("generator: length out of range".into()));
    }
    let all: Vec<char> = classes.iter().flatten().copied().collect();
    // almeno un carattere per ogni classe scelta, poi il resto dall'insieme completo
    let mut out: Vec<char> = classes.iter().map(|c| c[rand_below(c.len())]).collect();
    while out.len() < o.length {
        out.push(all[rand_below(all.len())]);
    }
    // Fisher–Yates
    for i in (1..out.len()).rev() {
        out.swap(i, rand_below(i + 1));
    }
    Ok(out.into_iter().collect())
}

// ---------- frasi ----------

const WORDS_EN: &str = include_str!("words/en.txt");
const WORDS_IT: &str = include_str!("words/it.txt");

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct PhraseOptions {
    pub words: usize,
    /// `it` o `en`
    pub lang: String,
    pub separator: String,
    pub capitalize: bool,
    /// aggiunge due cifre in coda a una parola a caso (per i siti che pretendono un numero)
    pub number: bool,
}

impl Default for PhraseOptions {
    fn default() -> Self {
        PhraseOptions { words: 6, lang: "it".into(), separator: "-".into(), capitalize: false, number: false }
    }
}

/// Frase di parole estratte a caso (con reimmissione) da un elenco di 2048: 11 bit per parola.
pub fn passphrase(o: &PhraseOptions) -> Result<String> {
    if !(4..=10).contains(&o.words) || o.separator.chars().count() > 3 {
        return Err(VaultError::Invalid("generator: phrase options out of range".into()));
    }
    let list: Vec<&str> = if o.lang == "en" { WORDS_EN } else { WORDS_IT }.lines().collect();
    let mut words: Vec<String> = (0..o.words)
        .map(|_| {
            let w = list[rand_below(list.len())];
            let mut c = w.chars();
            match c.next() {
                Some(first) if o.capitalize => first.to_uppercase().chain(c).collect(),
                _ => w.to_string(),
            }
        })
        .collect();
    if o.number {
        let at = rand_below(words.len());
        words[at].push_str(&format!("{:02}", rand_below(100)));
    }
    Ok(words.join(&o.separator))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_and_classes() {
        for _ in 0..200 {
            let p = generate(&GenOptions { length: 12, ..Default::default() }).unwrap();
            assert_eq!(p.chars().count(), 12);
            assert!(p.chars().any(|c| c.is_ascii_lowercase()));
            assert!(p.chars().any(|c| c.is_ascii_uppercase()));
            assert!(p.chars().any(|c| c.is_ascii_digit()));
            assert!(p.chars().any(|c| SYMBOLS.contains(c)));
        }
    }

    #[test]
    fn respects_selection_and_ambiguous() {
        let o = GenOptions { length: 64, lower: true, upper: false, digits: true, symbols: false, exclude_ambiguous: true };
        for _ in 0..100 {
            let p = generate(&o).unwrap();
            assert!(p.chars().all(|c| (c.is_ascii_lowercase() || c.is_ascii_digit()) && !AMBIGUOUS.contains(c)), "{p}");
        }
    }

    #[test]
    fn invalid_options() {
        assert!(generate(&GenOptions { lower: false, upper: false, digits: false, symbols: false, ..Default::default() }).is_err());
        assert!(generate(&GenOptions { length: 2, ..Default::default() }).is_err());
        assert!(generate(&GenOptions { length: 1000, ..Default::default() }).is_err());
    }

    #[test]
    fn phrases_come_from_the_lists() {
        for (lang, list) in [("it", WORDS_IT), ("en", WORDS_EN)] {
            let words: Vec<&str> = list.lines().collect();
            assert_eq!(words.len(), 2048);
            let p = passphrase(&PhraseOptions { lang: lang.into(), ..Default::default() }).unwrap();
            assert_eq!(p.split('-').count(), 6);
            assert!(p.split('-').all(|w| words.contains(&w)), "{p}");
        }
        let o = PhraseOptions { words: 4, separator: " ".into(), capitalize: true, number: true, ..Default::default() };
        let p = passphrase(&o).unwrap();
        assert_eq!(p.split(' ').count(), 4);
        assert!(p.split(' ').all(|w| w.starts_with(|c: char| c.is_uppercase())), "{p}");
        assert_eq!(p.chars().filter(char::is_ascii_digit).count(), 2);
        assert!(passphrase(&PhraseOptions { words: 2, ..Default::default() }).is_err());
    }

    #[test]
    fn output_varies_and_is_roughly_uniform() {
        let a = generate(&GenOptions::default()).unwrap();
        let b = generate(&GenOptions::default()).unwrap();
        assert_ne!(a, b);
        // sanità statistica grossolana su rand_below
        let mut counts = [0usize; 7];
        for _ in 0..70_000 {
            counts[rand_below(7)] += 1;
        }
        for c in counts {
            assert!((9_000..11_000).contains(&c), "{counts:?}");
        }
    }
}
