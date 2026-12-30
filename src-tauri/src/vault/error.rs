//! Errori del vault. Le stringhe restituite al frontend sono codici stabili (non messaggi di sistema).

use std::fmt;

#[derive(Debug, PartialEq)]
pub enum VaultError {
    /// Il vault è bloccato: serve la master password.
    Locked,
    WrongPassword,
    /// Master password sotto la lunghezza consigliata (valore = lunghezza consigliata): serve la conferma esplicita.
    WeakPassword(usize),
    /// Master password tra le più usate (o fatta allo stesso modo): serve la conferma esplicita.
    CommonPassword,
    NotFound,
    AlreadyExists,
    Invalid(String),
    /// Dati cifrati alterati o illeggibili.
    Corrupt(String),
    Storage(String),
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VaultError::Locked => write!(f, "VAULT_LOCKED"),
            VaultError::WrongPassword => write!(f, "WRONG_PASSWORD"),
            VaultError::WeakPassword(n) => write!(f, "WEAK_PASSWORD:{n}"),
            VaultError::CommonPassword => write!(f, "COMMON_PASSWORD"),
            VaultError::NotFound => write!(f, "NOT_FOUND"),
            VaultError::AlreadyExists => write!(f, "ALREADY_EXISTS"),
            VaultError::Invalid(m) => write!(f, "INVALID:{m}"),
            VaultError::Corrupt(m) => write!(f, "CORRUPT:{m}"),
            VaultError::Storage(m) => write!(f, "STORAGE:{m}"),
        }
    }
}

impl std::error::Error for VaultError {}

impl From<rusqlite::Error> for VaultError {
    fn from(e: rusqlite::Error) -> Self {
        VaultError::Storage(e.to_string())
    }
}

impl From<VaultError> for String {
    fn from(e: VaultError) -> Self {
        e.to_string()
    }
}

pub type Result<T> = std::result::Result<T, VaultError>;
