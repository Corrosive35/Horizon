use qrcode::QrCode;
use qrcode::render::svg;
use ring::hmac;
use sha2::{Digest, Sha256};

use crate::secrets::random;

pub const SECRET_LEN: usize = 20;
pub const RECOVERY_CODES: usize = 10;
pub const STEP_MS: i64 = 30_000;
const CODE_LEN: usize = 6;
const RECOVERY_LEN: usize = 10;
// Base 32 de Crockford : ni i, l, o, u, que l'on confond à la lecture.
const RECOVERY_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

pub fn new_secret() -> Result<[u8; SECRET_LEN], String> {
    random::<SECRET_LEN>()
}

pub fn code_at(secret: &[u8], step: i64) -> u32 {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let h = tag.as_ref();
    let offset = usize::from(h[h.len() - 1] & 0x0f);
    let bin = u32::from_be_bytes([h[offset] & 0x7f, h[offset + 1], h[offset + 2], h[offset + 3]]);
    bin % 1_000_000
}

pub fn looks_like_code(input: &str) -> bool {
    let digits: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    digits.len() == CODE_LEN && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Étape de 30 s du code, avec une étape de tolérance d'horloge de chaque côté. Une étape déjà acceptée est refusée :
/// un code intercepté ne resert pas.
pub fn verify(secret: &[u8], input: &str, now_ms: i64, last_step: Option<i64>) -> Option<i64> {
    if !looks_like_code(input) {
        return None;
    }
    let value: u32 = input
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .parse()
        .ok()?;
    let now = now_ms.div_euclid(STEP_MS);
    (now - 1..=now + 1)
        .filter(|step| last_step.is_none_or(|last| *step > last))
        .find(|&step| code_at(secret, step) == value)
}

pub fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &b in bytes {
        buffer = (buffer << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((buffer >> bits) & 31) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[((buffer << (5 - bits)) & 31) as usize]));
    }
    out
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub fn otpauth_uri(secret: &[u8], account: &str) -> String {
    format!(
        "otpauth://totp/Horizon:{}?secret={}&issuer=Horizon&algorithm=SHA1&digits=6&period=30",
        percent_encode(account),
        base32(secret)
    )
}

pub fn qr_svg(text: &str) -> Result<String, String> {
    let code = QrCode::new(text.as_bytes()).map_err(|e| format!("QR code impossible : {e}"))?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(200, 200)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

pub fn new_recovery_codes() -> Result<Vec<String>, String> {
    (0..RECOVERY_CODES)
        .map(|_| {
            let raw = random::<RECOVERY_LEN>()?;
            let chars: String = raw
                .iter()
                .map(|b| char::from(RECOVERY_ALPHABET[usize::from(b & 31)]))
                .collect();
            Ok(format!("{}-{}", &chars[..5], &chars[5..]))
        })
        .collect()
}

/// Empreinte d'un code de secours tel que saisi : tirets, espaces et majuscules ignorés, lettres confondues
/// ramenées au chiffre.
pub fn recovery_hash(input: &str) -> Option<[u8; 32]> {
    let normalized: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_lowercase() {
            'i' | 'l' => '1',
            'o' => '0',
            other => other,
        })
        .collect();
    if normalized.len() != RECOVERY_LEN || !normalized.bytes().all(|b| RECOVERY_ALPHABET.contains(&b)) {
        return None;
    }
    Some(Sha256::digest(normalized.as_bytes()).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC_SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn codes_match_rfc_6238() {
        assert_eq!(code_at(RFC_SECRET, 59 / 30), 287_082);
        assert_eq!(code_at(RFC_SECRET, 1_111_111_109 / 30), 81_804);
        assert_eq!(code_at(RFC_SECRET, 2_000_000_000 / 30), 279_037);
    }

    #[test]
    fn codes_are_accepted_once_with_clock_tolerance() {
        let now = 1_111_111_109_000;
        let step = now / STEP_MS;
        assert_eq!(verify(RFC_SECRET, "081804", now, None), Some(step));
        assert_eq!(verify(RFC_SECRET, "081 804", now + STEP_MS, None), Some(step));
        assert_eq!(verify(RFC_SECRET, "081804", now + 2 * STEP_MS, None), None);
        assert_eq!(verify(RFC_SECRET, "081804", now, Some(step)), None);
        assert_eq!(verify(RFC_SECRET, "81804", now, None), None);
        assert_eq!(verify(RFC_SECRET, "abcdef", now, None), None);
    }

    #[test]
    fn base32_and_uri() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32(RFC_SECRET), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        let uri = otpauth_uri(RFC_SECRET, "léa d'or");
        assert!(uri.starts_with("otpauth://totp/Horizon:l%C3%A9a%20d%27or?secret=GEZD"));
        assert!(qr_svg(&uri).unwrap().starts_with("<?xml"));
    }

    #[test]
    fn recovery_codes_are_random_and_forgiving() {
        let codes = new_recovery_codes().unwrap();
        assert_eq!(codes.len(), RECOVERY_CODES);
        assert_ne!(codes[0], codes[1]);
        let code = &codes[0];
        assert_eq!(code.len(), 11);
        let hash = recovery_hash(code).unwrap();
        assert_eq!(recovery_hash(&code.to_uppercase().replace('-', " ")), Some(hash));
        assert_eq!(recovery_hash("abcde-fghjk"), recovery_hash("ABCDEFGHJK"));
        assert_eq!(recovery_hash("0oooo-11lli"), recovery_hash("00000-11111"));
        assert_eq!(recovery_hash("abcde-fghj"), None);
        assert_eq!(recovery_hash("abcde-fghju"), None);
    }
}
