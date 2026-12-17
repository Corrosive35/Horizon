//! Vérification WebAuthn sans attestation : Horizon fait confiance à la clé publique que l'utilisateur connecté
//! enregistre, pas au modèle de son authentificateur.

use ciborium::Value;
use ring::signature::{self, RsaPublicKeyComponents, UnparsedPublicKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const ALGORITHMS: [i64; 3] = [ES256, EDDSA, RS256];
const ES256: i64 = -7;
const EDDSA: i64 = -8;
const RS256: i64 = -257;

const USER_PRESENT: u8 = 0x01;
const USER_VERIFIED: u8 = 0x04;
const ATTESTED: u8 = 0x40;
const CREDENTIAL_ID_MAX: usize = 1023;

/// Ce que le serveur attend de la cérémonie : son défi, l'origine de la page et le domaine des passkeys.
pub struct Expected<'a> {
    pub challenge: &'a str,
    pub origin: &'a str,
    pub rp_id: &'a str,
}

#[derive(Debug, Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
    #[serde(rename = "crossOrigin", default)]
    cross_origin: bool,
}

/// Domaine des passkeys d'après l'origine de la page. Les navigateurs exigent HTTPS (ou localhost) et un nom de
/// domaine : une adresse IP ne convient pas.
pub fn relying_party(origin: &str) -> Option<String> {
    let (scheme, rest) = origin.split_once("://")?;
    if rest.contains(['/', '[', '@']) {
        return None;
    }
    let host = match rest.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return None,
        None => rest,
    }
    .to_ascii_lowercase();
    if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    let local = host == "localhost" || host.ends_with(".localhost");
    (scheme == "https" || (scheme == "http" && local)).then_some(host)
}

/// Défi d'une réponse, pour retrouver la cérémonie avant de la vérifier.
pub fn challenge_of(client_data: &[u8]) -> Option<String> {
    serde_json::from_slice::<ClientData>(client_data)
        .ok()
        .map(|c| c.challenge)
}

fn check_client_data(json: &[u8], kind: &str, expected: &Expected) -> Result<(), &'static str> {
    let data: ClientData = serde_json::from_slice(json).map_err(|_| "clientDataJSON illisible")?;
    if data.kind != kind {
        return Err("type de cérémonie inattendu");
    }
    if data.challenge != expected.challenge {
        return Err("défi inattendu");
    }
    if data.origin != expected.origin || data.cross_origin {
        return Err("origine inattendue");
    }
    Ok(())
}

struct AuthData<'a> {
    sign_count: u32,
    credential: Option<(&'a [u8], &'a [u8])>,
}

fn parse_auth_data<'a>(data: &'a [u8], rp_id: &str) -> Result<AuthData<'a>, &'static str> {
    if data.len() < 37 {
        return Err("authenticatorData trop court");
    }
    if data[..32] != Sha256::digest(rp_id.as_bytes())[..] {
        return Err("domaine inattendu");
    }
    let flags = data[32];
    if flags & USER_PRESENT == 0 || flags & USER_VERIFIED == 0 {
        return Err("utilisateur non vérifié par l'authentificateur");
    }
    let sign_count = u32::from_be_bytes([data[33], data[34], data[35], data[36]]);
    let credential = if flags & ATTESTED == 0 {
        None
    } else {
        let rest = &data[37..];
        let len = rest.get(16..18).ok_or("identifiant absent")?;
        let len = usize::from(u16::from_be_bytes([len[0], len[1]]));
        let id = rest.get(18..18 + len).ok_or("identifiant tronqué")?;
        let key_start = &rest[18 + len..];
        let mut reader = key_start;
        ciborium::from_reader::<Value, _>(&mut reader).map_err(|_| "clé publique illisible")?;
        Some((id, &key_start[..key_start.len() - reader.len()]))
    };
    Ok(AuthData { sign_count, credential })
}

pub struct NewCredential {
    pub id: Vec<u8>,
    pub public_key: Vec<u8>,
    pub sign_count: u32,
}

pub fn verify_registration(
    client_data: &[u8],
    attestation_object: &[u8],
    expected: &Expected,
) -> Result<NewCredential, &'static str> {
    check_client_data(client_data, "webauthn.create", expected)?;
    let object: Value = ciborium::from_reader(attestation_object).map_err(|_| "attestationObject illisible")?;
    let auth_data = object
        .as_map()
        .and_then(|m| m.iter().find(|(k, _)| k.as_text() == Some("authData")))
        .and_then(|(_, v)| v.as_bytes())
        .ok_or("authData absent")?;
    let parsed = parse_auth_data(auth_data, expected.rp_id)?;
    let (id, key) = parsed.credential.ok_or("aucune passkey créée")?;
    if id.is_empty() || id.len() > CREDENTIAL_ID_MAX {
        return Err("identifiant de passkey invalide");
    }
    PublicKey::from_cose(key)?;
    Ok(NewCredential {
        id: id.to_vec(),
        public_key: key.to_vec(),
        sign_count: parsed.sign_count,
    })
}

/// Nouveau compteur de signatures. Un compteur qui ne progresse pas trahit une passkey copiée ; les passkeys
/// synchronisées gardent 0, toléré.
pub fn verify_assertion(
    client_data: &[u8],
    authenticator_data: &[u8],
    sig: &[u8],
    expected: &Expected,
    public_key: &[u8],
    stored_count: u32,
) -> Result<u32, &'static str> {
    check_client_data(client_data, "webauthn.get", expected)?;
    let parsed = parse_auth_data(authenticator_data, expected.rp_id)?;
    let mut message = authenticator_data.to_vec();
    message.extend_from_slice(&Sha256::digest(client_data));
    PublicKey::from_cose(public_key)?.verify(&message, sig)?;
    if (parsed.sign_count != 0 || stored_count != 0) && parsed.sign_count <= stored_count {
        return Err("compteur de signatures en recul");
    }
    Ok(parsed.sign_count)
}

enum PublicKey {
    P256(Vec<u8>),
    Ed25519(Vec<u8>),
    Rsa { n: Vec<u8>, e: Vec<u8> },
}

impl PublicKey {
    fn from_cose(cose: &[u8]) -> Result<Self, &'static str> {
        let value: Value = ciborium::from_reader(cose).map_err(|_| "clé COSE illisible")?;
        let map = value.as_map().ok_or("clé COSE invalide")?;
        let get = |label: i64| {
            map.iter()
                .find(|(k, _)| k.as_integer().and_then(|i| i64::try_from(i).ok()) == Some(label))
                .map(|(_, v)| v)
        };
        let int = |label| {
            get(label)
                .and_then(Value::as_integer)
                .and_then(|i| i64::try_from(i).ok())
        };
        let bytes = |label| get(label).and_then(Value::as_bytes).filter(|b| !b.is_empty());
        match (int(1), int(3), int(-1)) {
            (Some(2), Some(ES256), Some(1)) => {
                let (x, y) = (bytes(-2).ok_or("x absent")?, bytes(-3).ok_or("y absent")?);
                if x.len() != 32 || y.len() != 32 {
                    return Err("point P-256 invalide");
                }
                Ok(Self::P256([&[4u8][..], x, y].concat()))
            }
            (Some(1), Some(EDDSA), Some(6)) => {
                let x = bytes(-2).filter(|x| x.len() == 32).ok_or("clé Ed25519 invalide")?;
                Ok(Self::Ed25519(x.clone()))
            }
            (Some(3), Some(RS256), _) => Ok(Self::Rsa {
                n: bytes(-1).ok_or("module RSA absent")?.clone(),
                e: bytes(-2).ok_or("exposant RSA absent")?.clone(),
            }),
            _ => Err("algorithme de passkey non pris en charge"),
        }
    }

    fn verify(&self, message: &[u8], sig: &[u8]) -> Result<(), &'static str> {
        match self {
            Self::P256(point) => UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, point).verify(message, sig),
            Self::Ed25519(key) => UnparsedPublicKey::new(&signature::ED25519, key).verify(message, sig),
            Self::Rsa { n, e } => {
                RsaPublicKeyComponents { n, e }.verify(&signature::RSA_PKCS1_2048_8192_SHA256, message, sig)
            }
        }
        .map_err(|_| "signature invalide")
    }
}

#[cfg(test)]
#[path = "../tests/support/softkey.rs"]
pub mod testing;

#[cfg(test)]
mod tests {
    use super::testing::SoftKey;
    use super::*;

    const ORIGIN: &str = "https://horizon.example.com";
    const RP: &str = "horizon.example.com";

    fn expected(challenge: &str) -> Expected<'_> {
        Expected {
            challenge,
            origin: ORIGIN,
            rp_id: RP,
        }
    }

    #[test]
    fn relying_party_needs_https_and_a_domain() {
        assert_eq!(relying_party("https://Horizon.Example.com").as_deref(), Some(RP));
        assert_eq!(relying_party("https://horizon.example.com:8443").as_deref(), Some(RP));
        assert_eq!(relying_party("http://localhost:7480").as_deref(), Some("localhost"));
        assert_eq!(relying_party("http://horizon.example.com"), None);
        assert_eq!(relying_party("https://192.168.1.10:7480"), None);
        assert_eq!(relying_party("https://[::1]:7480"), None);
        assert_eq!(relying_party("null"), None);
        assert_eq!(relying_party("https://a.com/x"), None);
    }

    #[test]
    fn registration_then_assertion() {
        let mut key = SoftKey::new(b"cle-1");
        let (client, attestation) = key.register("defi-1", ORIGIN, RP);
        let cred = verify_registration(&client, &attestation, &expected("defi-1")).unwrap();
        assert_eq!(cred.id, b"cle-1");
        assert_eq!(cred.public_key, key.cose());

        let (client, auth, sig) = key.sign("defi-2", ORIGIN, RP, 0x05);
        assert_eq!(
            verify_assertion(&client, &auth, &sig, &expected("defi-2"), &cred.public_key, 0),
            Ok(1)
        );
        assert!(verify_assertion(&client, &auth, &sig, &expected("defi-2"), &cred.public_key, 1).is_err());
        assert!(verify_assertion(&client, &auth, &sig, &expected("autre"), &cred.public_key, 0).is_err());
        let mut tampered = sig.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(verify_assertion(&client, &auth, &tampered, &expected("defi-2"), &cred.public_key, 0).is_err());
        let other = SoftKey::new(b"cle-2");
        assert!(verify_assertion(&client, &auth, &sig, &expected("defi-2"), &other.cose(), 0).is_err());
    }

    #[test]
    fn wrong_origin_domain_or_unverified_user_is_refused() {
        let mut key = SoftKey::new(b"cle");
        let (client, attestation) = key.register("d", "https://evil.example", RP);
        assert!(verify_registration(&client, &attestation, &expected("d")).is_err());
        let (client, attestation) = key.register("d", ORIGIN, "evil.example");
        assert!(verify_registration(&client, &attestation, &expected("d")).is_err());
        let public_key = key.cose();
        let (client, auth, sig) = key.sign("d", ORIGIN, RP, 0x01);
        assert_eq!(
            verify_assertion(&client, &auth, &sig, &expected("d"), &public_key, 0),
            Err("utilisateur non vérifié par l'authentificateur")
        );
        let (client, auth, sig) = key.sign("d", ORIGIN, RP, 0x05);
        let mut wrong_kind = client.clone();
        wrong_kind = String::from_utf8(wrong_kind)
            .unwrap()
            .replace("webauthn.get", "webauthn.create")
            .into_bytes();
        assert!(verify_assertion(&wrong_kind, &auth, &sig, &expected("d"), &public_key, 0).is_err());
    }

    #[test]
    fn cose_key_end_is_found_before_extensions() {
        let key = SoftKey::new(b"k");
        let mut data = Sha256::digest(RP.as_bytes()).to_vec();
        data.push(0x05 | 0x40 | 0x80);
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&[0u8; 16]);
        data.extend_from_slice(&1u16.to_be_bytes());
        data.push(b'k');
        data.extend_from_slice(&key.cose());
        data.extend_from_slice(&super::testing::cbor(&Value::Map(vec![(
            Value::from("credProtect"),
            Value::from(2),
        )])));
        let parsed = parse_auth_data(&data, RP).unwrap();
        assert_eq!(parsed.credential.unwrap().1, key.cose());
    }
}
