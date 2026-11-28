//! Primitive crittografiche (solo crate RustCrypto, nessuna crittografia "fatta in casa").
//!
//! - KEK = Argon2id(password, salt)  → chiave che cifra (wrap) la chiave del vault
//! - VK  = 32 byte casuali (chiave del vault), conservata solo cifrata
//! - enc_key = HKDF-SHA256(VK, "toodly-vault/items/v1")
//! - voci: XChaCha20-Poly1305, nonce casuale da 24 byte, AAD = vault_id | item_id | fmt

use super::error::{Result, VaultError};
use super::util::{hex_decode, hex_encode, random_bytes};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 24;
pub const SALT_LEN: usize = 16;

pub type Key32 = Zeroizing<[u8; KEY_LEN]>;

/// Parametri Argon2id, salvati nel vault (uguali su ogni dispositivo).
#[derive(Clone, Debug, PartialEq)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    pub salt: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct KdfJson {
    alg: String,
    m_kib: u32,
    t: u32,
    p: u32,
    salt: String,
}

impl KdfParams {
    /// Parametri di partenza per l'uso reale: 64 MiB, 3 passate, 1 thread.
    /// DA RIVEDERE dopo una misura sul telefono (docs/DEVELOPER.md §9, decisioni).
    pub fn production() -> Self {
        Self::new(64 * 1024, 3, 1)
    }

    /// Parametri arbitrari con un salt nuovo (i test usano valori piccoli).
    pub fn new(m_kib: u32, t: u32, p: u32) -> Self {
        let salt: [u8; SALT_LEN] = random_bytes();
        KdfParams { m_kib, t, p, salt: salt.to_vec() }
    }

    pub fn with_new_salt(&self) -> Self {
        Self::new(self.m_kib, self.t, self.p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&KdfJson { alg: "argon2id".into(), m_kib: self.m_kib, t: self.t, p: self.p, salt: hex_encode(&self.salt) })
            .expect("kdf json")
    }

    pub fn from_json(s: &str) -> Result<Self> {
        let j: KdfJson = serde_json::from_str(s).map_err(|e| VaultError::Corrupt(format!("kdf: {e}")))?;
        if j.alg != "argon2id" {
            return Err(VaultError::Corrupt("kdf: unsupported algorithm".into()));
        }
        let salt = hex_decode(&j.salt).ok_or_else(|| VaultError::Corrupt("kdf: salt".into()))?;
        Ok(KdfParams { m_kib: j.m_kib, t: j.t, p: j.p, salt })
    }
}

pub fn derive_kek(password: &[u8], kdf: &KdfParams) -> Result<Key32> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(KEY_LEN)).map_err(|e| VaultError::Invalid(format!("kdf params: {e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    argon.hash_password_into(password, &kdf.salt, out.as_mut()).map_err(|e| VaultError::Invalid(format!("kdf: {e}")))?;
    Ok(out)
}

pub fn new_key() -> Key32 {
    Zeroizing::new(random_bytes::<KEY_LEN>())
}

fn seal(key: &[u8; KEY_LEN], plaintext: &[u8], aad: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let nonce: [u8; NONCE_LEN] = random_bytes();
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: plaintext, aad })
        .map_err(|_| VaultError::Invalid("encryption failed".into()))?;
    Ok((nonce.to_vec(), ct))
}

fn open(key: &[u8; KEY_LEN], nonce: &[u8], ct: &[u8], aad: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, ()> {
    if nonce.len() != NONCE_LEN {
        return Err(());
    }
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    cipher.decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad }).map(Zeroizing::new).map_err(|_| ())
}

fn aad_wrap(vault_id: &str, meta_version: u64) -> Vec<u8> {
    let mut a = b"toodly-vault/wrap/v1\0".to_vec();
    a.extend_from_slice(vault_id.as_bytes());
    a.push(0);
    a.extend_from_slice(&meta_version.to_le_bytes());
    a
}

fn aad_recovery(vault_id: &str) -> Vec<u8> {
    let mut a = b"toodly-vault/recovery/v1\0".to_vec();
    a.extend_from_slice(vault_id.as_bytes());
    a
}

fn aad_item(vault_id: &str, item_id: &str, fmt: u32) -> Vec<u8> {
    let mut a = b"toodly-vault/item/v1\0".to_vec();
    a.extend_from_slice(vault_id.as_bytes());
    a.push(0);
    a.extend_from_slice(item_id.as_bytes());
    a.push(0);
    a.extend_from_slice(&fmt.to_le_bytes());
    a
}

/// Cifra la chiave del vault con la KEK (derivata dalla password). Ritorna (nonce, ciphertext).
pub fn wrap_vault_key(kek: &Key32, vk: &Key32, vault_id: &str, meta_version: u64) -> Result<(Vec<u8>, Vec<u8>)> {
    seal(kek, vk.as_ref(), &aad_wrap(vault_id, meta_version))
}

/// `None` = password sbagliata (o dati alterati).
pub fn unwrap_vault_key(kek: &Key32, nonce: &[u8], wrapped: &[u8], vault_id: &str, meta_version: u64) -> Option<Key32> {
    let pt = open(kek, nonce, wrapped, &aad_wrap(vault_id, meta_version)).ok()?;
    let arr: [u8; KEY_LEN] = pt.as_slice().try_into().ok()?;
    Some(Zeroizing::new(arr))
}

pub fn wrap_with_recovery(recovery: &Key32, vk: &Key32, vault_id: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    seal(recovery, vk.as_ref(), &aad_recovery(vault_id))
}

pub fn unwrap_with_recovery(recovery: &Key32, nonce: &[u8], wrapped: &[u8], vault_id: &str) -> Option<Key32> {
    let pt = open(recovery, nonce, wrapped, &aad_recovery(vault_id)).ok()?;
    let arr: [u8; KEY_LEN] = pt.as_slice().try_into().ok()?;
    Some(Zeroizing::new(arr))
}

/// Chiave di cifratura delle voci, derivata dalla chiave del vault (la VK non è mai usata "nuda").
pub fn items_key(vk: &Key32) -> Key32 {
    let hk = Hkdf::<Sha256>::new(None, vk.as_ref());
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    hk.expand(b"toodly-vault/items/v1", out.as_mut()).expect("hkdf length");
    out
}

pub fn encrypt_item(enc_key: &Key32, vault_id: &str, item_id: &str, fmt: u32, plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    seal(enc_key, plaintext, &aad_item(vault_id, item_id, fmt))
}

pub fn decrypt_item(enc_key: &Key32, vault_id: &str, item_id: &str, fmt: u32, nonce: &[u8], ct: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    open(enc_key, nonce, ct, &aad_item(vault_id, item_id, fmt)).map_err(|_| VaultError::Corrupt(format!("item {item_id}: authentication failed")))
}

/// Chiave di recupero in forma leggibile: 32 byte in base32, a gruppi di 4 ("ABCD-EFGH-…").
pub fn recovery_to_string(k: &Key32) -> String {
    let b = super::util::base32_encode(k.as_ref());
    b.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
}

pub fn recovery_from_string(s: &str) -> Option<Key32> {
    let v = super::util::base32_decode(s)?;
    let arr: [u8; KEY_LEN] = v.try_into().ok()?;
    Some(Zeroizing::new(arr))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast() -> KdfParams {
        KdfParams::new(256, 1, 1)
    }

    #[test]
    fn kdf_is_deterministic_and_salt_dependent() {
        let k = fast();
        let a = derive_kek(b"password", &k).unwrap();
        let b = derive_kek(b"password", &k).unwrap();
        assert_eq!(a.as_ref(), b.as_ref());
        assert_ne!(a.as_ref(), derive_kek(b"passwore", &k).unwrap().as_ref());
        assert_ne!(a.as_ref(), derive_kek(b"password", &k.with_new_salt()).unwrap().as_ref());
    }

    #[test]
    fn kdf_json_roundtrip() {
        let k = fast();
        assert_eq!(KdfParams::from_json(&k.to_json()).unwrap(), k);
        assert!(KdfParams::from_json("{").is_err());
        assert!(KdfParams::from_json(r#"{"alg":"pbkdf2","m_kib":1,"t":1,"p":1,"salt":"00"}"#).is_err());
    }

    #[test]
    fn wrap_unwrap_and_binding() {
        let kek = derive_kek(b"pw", &fast()).unwrap();
        let vk = new_key();
        let (n, w) = wrap_vault_key(&kek, &vk, "vault-1", 1).unwrap();
        assert_eq!(unwrap_vault_key(&kek, &n, &w, "vault-1", 1).unwrap().as_ref(), vk.as_ref());
        // legata a vault_id e meta_version
        assert!(unwrap_vault_key(&kek, &n, &w, "vault-2", 1).is_none());
        assert!(unwrap_vault_key(&kek, &n, &w, "vault-1", 2).is_none());
        // password sbagliata
        let bad = derive_kek(b"other", &fast()).unwrap();
        assert!(unwrap_vault_key(&bad, &n, &w, "vault-1", 1).is_none());
    }

    #[test]
    fn item_encryption_is_bound_to_row() {
        let ek = items_key(&new_key());
        let (n, ct) = encrypt_item(&ek, "v", "item-a", 1, b"secret").unwrap();
        assert_eq!(decrypt_item(&ek, "v", "item-a", 1, &n, &ct).unwrap().as_slice(), b"secret");
        assert!(decrypt_item(&ek, "v", "item-b", 1, &n, &ct).is_err(), "swapped row must fail");
        assert!(decrypt_item(&ek, "w", "item-a", 1, &n, &ct).is_err(), "other vault must fail");
        assert!(decrypt_item(&ek, "v", "item-a", 2, &n, &ct).is_err(), "other format must fail");
        let mut bad = ct.clone();
        bad[0] ^= 1;
        assert!(decrypt_item(&ek, "v", "item-a", 1, &n, &bad).is_err(), "tampered ciphertext must fail");
    }

    #[test]
    fn nonces_are_fresh_for_every_encryption() {
        let ek = items_key(&new_key());
        let (n1, c1) = encrypt_item(&ek, "v", "i", 1, b"same").unwrap();
        let (n2, c2) = encrypt_item(&ek, "v", "i", 1, b"same").unwrap();
        assert_ne!(n1, n2);
        assert_ne!(c1, c2);
    }

    #[test]
    fn recovery_key_string_roundtrip() {
        let k = new_key();
        let s = recovery_to_string(&k);
        assert_eq!(s.matches('-').count(), 12); // 52 caratteri in gruppi da 4 → 13 gruppi
        assert_eq!(recovery_from_string(&s).unwrap().as_ref(), k.as_ref());
        assert_eq!(recovery_from_string(&s.to_lowercase().replace('-', " ")).unwrap().as_ref(), k.as_ref());
        assert!(recovery_from_string("ABCD").is_none());
    }
}
