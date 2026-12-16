use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::http::{HeaderMap, HeaderValue, header};
use sha2::{Digest, Sha256};

pub const SESSION_COOKIE: &str = "horizon_session";
pub const SESSION_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
pub const PASSWORD_MIN_CHARS: usize = 8;
/// Au-delà, Argon2 reste correct mais un client pourrait faire travailler le serveur pour rien.
pub const PASSWORD_MAX_BYTES: usize = 1024;

const FREE_ATTEMPTS: u32 = 5;
const MAX_DELAY_S: u64 = 300;
const MAX_TRACKED: usize = 10_000;

struct Failures {
    count: u32,
    last: Instant,
    blocked_until: Option<Instant>,
}

/// Attente croissante par compte après plusieurs échecs. Par compte et non par IP : derrière un reverse proxy,
/// toutes les requêtes arrivent de la même adresse. Les sessions déjà ouvertes ne sont jamais touchées.
#[derive(Default)]
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, Failures>>,
}

impl LoginLimiter {
    /// Temps d'attente restant avant un nouvel essai, s'il y en a un.
    pub fn wait(&self, username: &str) -> Option<Duration> {
        let map = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        let until = map.get(&key(username))?.blocked_until?;
        until.checked_duration_since(Instant::now())
    }

    pub fn failed(&self, username: &str) {
        let mut map = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if map.len() >= MAX_TRACKED {
            map.retain(|_, f| f.last.elapsed() < Duration::from_secs(3600));
        }
        let now = Instant::now();
        let entry = map.entry(key(username)).or_insert(Failures {
            count: 0,
            last: now,
            blocked_until: None,
        });
        entry.count += 1;
        entry.last = now;
        if entry.count >= FREE_ATTEMPTS {
            let delay = 30u64
                .saturating_mul(1 << (entry.count - FREE_ATTEMPTS).min(8))
                .min(MAX_DELAY_S);
            entry.blocked_until = Some(now + Duration::from_secs(delay));
        }
    }

    pub fn succeeded(&self, username: &str) {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key(username));
    }
}

fn key(username: &str) -> String {
    username.trim().to_lowercase()
}

pub fn hash_password(password: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|e| format!("hachage du mot de passe impossible : {e}"))
}

/// Sans hachage stocké, un hachage factice est quand même vérifié : le temps de réponse ne révèle pas si le compte
/// existe.
pub fn verify_password(stored: Option<&str>, password: &str) -> bool {
    let Some(stored) = stored else {
        let _ = check(dummy_hash(), password);
        return false;
    };
    check(stored, password)
}

fn check(stored: &str, password: &str) -> bool {
    PasswordHash::new(stored)
        .is_ok_and(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
}

fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash_password("horizon-dummy-password").unwrap_or_default())
}

pub struct SessionToken {
    pub cookie_value: String,
    pub hash: [u8; 32],
}

pub fn new_session_token() -> Result<SessionToken, String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| format!("générateur aléatoire indisponible : {e}"))?;
    let cookie_value = hex::encode(raw);
    let hash = hash_token(&cookie_value).expect("jeton fraîchement encodé");
    Ok(SessionToken { cookie_value, hash })
}

pub fn hash_token(cookie_value: &str) -> Option<[u8; 32]> {
    if cookie_value.len() != 64 || !cookie_value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Sha256::digest(cookie_value.as_bytes()).into())
}

pub fn session_cookie_from(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == SESSION_COOKIE)
        .map(|(_, value)| value)
}

/// Seul l'en-tête du proxy indique HTTPS : Horizon lui-même ne sert que du HTTP. Un client qui le falsifie ne fait
/// que marquer son propre cookie `Secure`.
pub fn is_https(headers: &HeaderMap) -> bool {
    let forwarded_proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .is_some_and(|proto| proto.trim().eq_ignore_ascii_case("https"));
    let forwarded = headers
        .get(header::FORWARDED)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .is_some_and(|first| {
            first.split(';').any(|kv| {
                kv.trim().split_once('=').is_some_and(|(k, v)| {
                    k.trim().eq_ignore_ascii_case("proto") && v.trim().trim_matches('"').eq_ignore_ascii_case("https")
                })
            })
        });
    forwarded_proto || forwarded
}

pub fn set_session_cookie(value: &str, base_path: &str, secure: bool) -> HeaderValue {
    build_cookie(value, base_path, secure, SESSION_TTL_MS / 1000)
}

pub fn clear_session_cookie(base_path: &str, secure: bool) -> HeaderValue {
    build_cookie("", base_path, secure, 0)
}

fn build_cookie(value: &str, base_path: &str, secure: bool, max_age_s: i64) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={value}; Path={base_path}; Max-Age={max_age_s}; HttpOnly; SameSite=Lax{secure}"
    ))
    .expect("cookie composé de caractères ASCII validés")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_round_trip() {
        let hash = hash_password("correct horse").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password(Some(&hash), "correct horse"));
        assert!(!verify_password(Some(&hash), "Correct horse"));
        assert!(!verify_password(None, "correct horse"));
        assert!(!verify_password(Some("pas un hachage"), "correct horse"));
    }

    #[test]
    fn tokens_are_random_and_validated() {
        let a = new_session_token().unwrap();
        let b = new_session_token().unwrap();
        assert_ne!(a.cookie_value, b.cookie_value);
        assert_eq!(hash_token(&a.cookie_value), Some(a.hash));
        assert_eq!(hash_token("trop court"), None);
        assert_eq!(hash_token(&"z".repeat(64)), None);
    }

    #[test]
    fn session_cookie_is_found_among_others() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; horizon_session=abc; b=2"),
        );
        assert_eq!(session_cookie_from(&headers), Some("abc"));
    }

    #[test]
    fn https_is_detected_from_proxy_headers() {
        let mut headers = HeaderMap::new();
        assert!(!is_https(&headers));
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(is_https(&headers));

        let mut headers = HeaderMap::new();
        headers.insert(
            header::FORWARDED,
            HeaderValue::from_static("for=1.2.3.4;proto=https;host=x"),
        );
        assert!(is_https(&headers));
    }

    #[test]
    fn cookie_is_scoped_to_base_path() {
        let cookie = set_session_cookie("abc", "/horizon/", true);
        let cookie = cookie.to_str().unwrap();
        assert!(cookie.contains("Path=/horizon/"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.ends_with("; Secure"));
    }
}
