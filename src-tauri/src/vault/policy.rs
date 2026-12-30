//! Politica della master password.
//!
//! Il controllo c'è **sempre**, in ogni build: la master password deve avere almeno `MIN_LEN`
//! caratteri. Chi vuole comunque una password più corta (una prova, una scelta consapevole) deve
//! confermarlo esplicitamente: il backend la accetta solo con `allow_weak = true`, che
//! l'interfaccia imposta dopo l'avviso «password non sicura, sei sicuro?». Una password vuota non
//! è mai accettata.

use std::collections::HashSet;
use std::sync::OnceLock;

use super::audit::COMMON;
use super::error::{Result, VaultError};

/// Lunghezza minima consigliata (in caratteri) della master password.
pub const MIN_LEN: usize = 12;

/// Le password più usate (vedi `words/README.md`).
const LIST: &str = include_str!("words/common.txt");

fn known(word: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| LIST.lines().map(str::trim).chain(COMMON.iter().copied()).collect()).contains(word)
}

/// Caratteri in fila: `123456789012`, `abcdefghijkl`, una riga della tastiera.
fn is_sequence(chars: &[char]) -> bool {
    const ROWS: [&str; 5] = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm", "abcdefghijklmnopqrstuvwxyz"];
    let joined: String = chars.iter().collect();
    let run = |order: &str| order.repeat(chars.len() / order.len() + 2).contains(&joined);
    ROWS.iter().any(|r| run(r) || run(&r.chars().rev().collect::<String>()))
}

/// Tra le password più usate, anche con numeri e simboli attorno, ripetuta due o più volte, o una sequenza.
pub fn is_common(password: &str) -> bool {
    let lower = password.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    if chars.is_empty() {
        return false;
    }
    let base = lower.trim_matches(|c: char| !c.is_alphabetic());
    if known(&lower) || (base.chars().count() >= 4 && known(base)) || is_sequence(&chars) {
        return true;
    }
    // `passwordpassword`, `abcabcabcabc`
    (1..=chars.len() / 2).filter(|n| chars.len() % n == 0).any(|n| {
        let unit = &chars[..n];
        chars.chunks(n).all(|c| c == unit) && (n <= 4 || known(&unit.iter().collect::<String>()))
    })
}

/// Controlla la password. Con `allow_weak` basta che non sia vuota.
pub fn check_password(password: &str, allow_weak: bool) -> Result<()> {
    let min = if allow_weak { 1 } else { MIN_LEN };
    if password.chars().count() < min {
        Err(VaultError::WeakPassword(MIN_LEN))
    } else if !allow_weak && is_common(password) {
        Err(VaultError::CommonPassword)
    } else {
        Ok(())
    }
}

pub fn vault_file_name() -> &'static str {
    "vault.db"
}

/// Nome usato dalle vecchie build di sviluppo: se c'è solo quel file lo si adotta (vedi `commands::vault_path`).
pub const LEGACY_DEV_FILE: &str = "vault-dev.db";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_passwords_need_the_confirmation_too() {
        for pw in ["123456789012", "Password123!", "passwordpassword", "qwertyuiop12", "abcabcabcabc", "aaaaaaaaaaaa", "2024Benvenuto!", "zyxwvutsrqpo"] {
            assert_eq!(check_password(pw, false), Err(VaultError::CommonPassword), "{pw}");
            assert!(check_password(pw, true).is_ok(), "{pw}");
        }
        for pw in ["cavallo-batteria-graffetta", "vT9#qLm2!xZr8Wd", "Il gatto dorme sul divano", "pizza e fichi a colazione"] {
            assert!(check_password(pw, false).is_ok(), "{pw}");
        }
    }

    #[test]
    fn short_passwords_are_refused_unless_confirmed() {
        assert!(MIN_LEN >= 12);
        assert_eq!(check_password("a", false), Err(VaultError::WeakPassword(MIN_LEN)));
        assert_eq!(check_password("12345678901", false), Err(VaultError::WeakPassword(MIN_LEN)));
        assert!(check_password("cavallo-batteria", false).is_ok());
        // conta i caratteri, non i byte
        assert!(check_password("àèìòùàèìòùàè", false).is_ok());
        // con la conferma una password corta passa, una vuota mai
        assert!(check_password("a", true).is_ok());
        assert_eq!(check_password("", true), Err(VaultError::WeakPassword(MIN_LEN)));
    }
}
