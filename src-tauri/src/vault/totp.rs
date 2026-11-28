//! Codici TOTP (RFC 6238 / RFC 4226) calcolati in locale; nessuna rete.

use super::error::{Result, VaultError};
use super::model::Totp;
use super::util::base32_decode;
use hmac::{Hmac, Mac};

fn hmac_bytes(algo: &str, key: &[u8], msg: &[u8]) -> Result<Vec<u8>> {
    macro_rules! run {
        ($h:ty) => {{
            let mut m = <Hmac<$h> as Mac>::new_from_slice(key).map_err(|_| VaultError::Invalid("totp key".into()))?;
            m.update(msg);
            m.finalize().into_bytes().to_vec()
        }};
    }
    Ok(match algo.to_ascii_uppercase().as_str() {
        "SHA1" => run!(sha1::Sha1),
        "SHA256" => run!(sha2::Sha256),
        "SHA512" => run!(sha2::Sha512),
        other => return Err(VaultError::Invalid(format!("totp algorithm {other}"))),
    })
}

/// HOTP (RFC 4226) con troncamento dinamico.
pub fn hotp(secret: &[u8], counter: u64, digits: u32, algo: &str) -> Result<String> {
    if !(6..=8).contains(&digits) {
        return Err(VaultError::Invalid("totp digits".into()));
    }
    let h = hmac_bytes(algo, secret, &counter.to_be_bytes())?;
    let off = (h[h.len() - 1] & 0x0f) as usize;
    let bin = ((h[off] as u32 & 0x7f) << 24) | ((h[off + 1] as u32) << 16) | ((h[off + 2] as u32) << 8) | (h[off + 3] as u32);
    let code = bin % 10u32.pow(digits);
    Ok(format!("{:0width$}", code, width = digits as usize))
}

/// Codice valido all'istante `unix_time` e secondi mancanti al prossimo cambio.
pub fn code_at(t: &Totp, unix_time: u64) -> Result<(String, u32)> {
    if t.period == 0 {
        return Err(VaultError::Invalid("totp period".into()));
    }
    let secret = base32_decode(&t.secret_b32).filter(|s| !s.is_empty()).ok_or_else(|| VaultError::Invalid("totp secret".into()))?;
    let code = hotp(&secret, unix_time / t.period as u64, t.digits, &t.algo)?;
    let left = t.period - (unix_time % t.period as u64) as u32;
    Ok((code, left))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Legge un URI `otpauth://totp/Etichetta?secret=…&issuer=…&algorithm=…&digits=…&period=…`.
pub fn parse_otpauth(uri: &str) -> Result<Totp> {
    let rest = uri.trim().strip_prefix("otpauth://").ok_or_else(|| VaultError::Invalid("not an otpauth URI".into()))?;
    let (kind, rest) = rest.split_once('/').ok_or_else(|| VaultError::Invalid("otpauth: missing label".into()))?;
    if !kind.eq_ignore_ascii_case("totp") {
        return Err(VaultError::Invalid("otpauth: only totp is supported".into()));
    }
    let (label, query) = rest.split_once('?').ok_or_else(|| VaultError::Invalid("otpauth: missing parameters".into()))?;
    let mut t = Totp { secret_b32: String::new(), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() };
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        let v = percent_decode(v);
        match k.to_ascii_lowercase().as_str() {
            "secret" => t.secret_b32 = v.replace(' ', "").to_ascii_uppercase(),
            "issuer" => t.issuer = v,
            "algorithm" => t.algo = v.to_ascii_uppercase(),
            "digits" => t.digits = v.parse().map_err(|_| VaultError::Invalid("otpauth: digits".into()))?,
            "period" => t.period = v.parse().map_err(|_| VaultError::Invalid("otpauth: period".into()))?,
            _ => {}
        }
    }
    if t.issuer.is_empty() {
        if let Some((iss, _)) = percent_decode(label).split_once(':') {
            t.issuer = iss.to_string();
        }
    }
    if base32_decode(&t.secret_b32).filter(|s| !s.is_empty()).is_none() {
        return Err(VaultError::Invalid("otpauth: missing or invalid secret".into()));
    }
    code_at(&t, 0)?; // valida algoritmo, cifre e periodo
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::util::base32_encode;

    // Vettori di prova di RFC 6238, appendice B (codici a 8 cifre).
    fn vec_for(algo: &str, secret: &str, time: u64) -> String {
        hotp(secret.as_bytes(), time / 30, 8, algo).unwrap()
    }

    const S1: &str = "12345678901234567890";
    const S256: &str = "12345678901234567890123456789012";
    const S512: &str = "1234567890123456789012345678901234567890123456789012345678901234";

    #[test]
    fn rfc6238_sha1() {
        assert_eq!(vec_for("SHA1", S1, 59), "94287082");
        assert_eq!(vec_for("SHA1", S1, 1_111_111_109), "07081804");
        assert_eq!(vec_for("SHA1", S1, 1_234_567_890), "89005924");
        assert_eq!(vec_for("SHA1", S1, 20_000_000_000), "65353130");
    }

    #[test]
    fn rfc6238_sha256() {
        assert_eq!(vec_for("SHA256", S256, 59), "46119246");
        assert_eq!(vec_for("SHA256", S256, 1_111_111_109), "68084774");
        assert_eq!(vec_for("SHA256", S256, 20_000_000_000), "77737706");
    }

    #[test]
    fn rfc6238_sha512() {
        assert_eq!(vec_for("SHA512", S512, 59), "90693936");
        assert_eq!(vec_for("SHA512", S512, 1_111_111_109), "25091201");
        assert_eq!(vec_for("SHA512", S512, 20_000_000_000), "47863826");
    }

    #[test]
    fn rfc4226_hotp_counters() {
        // RFC 4226, appendice D (6 cifre)
        let expected = ["755224", "287082", "359152", "969429", "338314", "254676"];
        for (c, e) in expected.iter().enumerate() {
            assert_eq!(hotp(S1.as_bytes(), c as u64, 6, "SHA1").unwrap(), *e);
        }
    }

    #[test]
    fn code_at_and_seconds_left() {
        let t = Totp { secret_b32: base32_encode(S1.as_bytes()), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() };
        let (code, left) = code_at(&t, 59).unwrap();
        assert_eq!(code, "287082"); // ultime 6 cifre di 94287082
        assert_eq!(left, 1);
        assert_eq!(code_at(&t, 60).unwrap().1, 30);
    }

    #[test]
    fn parse_otpauth_uri() {
        let t = parse_otpauth("otpauth://totp/Example:alice%40example.com?secret=jbsw y3dp&issuer=Example&algorithm=SHA256&digits=8&period=60").unwrap();
        assert_eq!((t.secret_b32.as_str(), t.issuer.as_str(), t.algo.as_str(), t.digits, t.period), ("JBSWY3DP", "Example", "SHA256", 8, 60));
        // issuer dall'etichetta se manca il parametro
        let t = parse_otpauth("otpauth://totp/Acme:bob?secret=JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(t.issuer, "Acme");
        assert!(parse_otpauth("https://example.com").is_err());
        assert!(parse_otpauth("otpauth://hotp/x?secret=JBSWY3DP").is_err());
        assert!(parse_otpauth("otpauth://totp/x?issuer=a").is_err());
        assert!(parse_otpauth("otpauth://totp/x?secret=JBSWY3DP&digits=12").is_err());
    }

    #[test]
    fn bad_input_is_rejected() {
        let t = Totp { secret_b32: "not base32!".into(), algo: "SHA1".into(), digits: 6, period: 30, issuer: String::new() };
        assert!(code_at(&t, 0).is_err());
        let t = Totp { secret_b32: "JBSWY3DP".into(), algo: "MD5".into(), digits: 6, period: 30, issuer: String::new() };
        assert!(code_at(&t, 0).is_err());
    }
}
