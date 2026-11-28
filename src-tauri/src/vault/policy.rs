//! Politica della master password.
//!
//! Il controllo c'è **sempre**, in ogni build: la master password deve avere almeno `MIN_LEN`
//! caratteri. Chi vuole comunque una password più corta (una prova, una scelta consapevole) deve
//! confermarlo esplicitamente: il backend la accetta solo con `allow_weak = true`, che
//! l'interfaccia imposta dopo l'avviso «password non sicura, sei sicuro?». Una password vuota non
//! è mai accettata.

use super::error::{Result, VaultError};

/// Lunghezza minima consigliata (in caratteri) della master password.
pub const MIN_LEN: usize = 12;

/// Controlla la password. Con `allow_weak` basta che non sia vuota.
pub fn check_password(password: &str, allow_weak: bool) -> Result<()> {
    let min = if allow_weak { 1 } else { MIN_LEN };
    if password.chars().count() < min {
        Err(VaultError::WeakPassword(MIN_LEN))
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
    fn short_passwords_are_refused_unless_confirmed() {
        assert!(MIN_LEN >= 12);
        assert_eq!(check_password("a", false), Err(VaultError::WeakPassword(MIN_LEN)));
        assert_eq!(check_password("12345678901", false), Err(VaultError::WeakPassword(MIN_LEN)));
        assert!(check_password("123456789012", false).is_ok());
        // conta i caratteri, non i byte
        assert!(check_password("àèìòùàèìòùàè", false).is_ok());
        // con la conferma una password corta passa, una vuota mai
        assert!(check_password("a", true).is_ok());
        assert_eq!(check_password("", true), Err(VaultError::WeakPassword(MIN_LEN)));
    }
}
