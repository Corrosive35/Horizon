//! Authentificateur logiciel pour les tests : il produit les mêmes octets qu'une vraie passkey ES256.
#![allow(dead_code)]

use ciborium::Value;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use sha2::{Digest, Sha256};

pub struct SoftKey {
    pub id: Vec<u8>,
    key: EcdsaKeyPair,
    pub count: u32,
}

pub fn cbor(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).unwrap();
    out
}

impl SoftKey {
    pub fn new(id: &[u8]) -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        Self {
            id: id.to_vec(),
            key,
            count: 0,
        }
    }

    pub fn cose(&self) -> Vec<u8> {
        let point = self.key.public_key().as_ref();
        cbor(&Value::Map(vec![
            (Value::from(1), Value::from(2)),
            (Value::from(3), Value::from(-7)),
            (Value::from(-1), Value::from(1)),
            (Value::from(-2), Value::Bytes(point[1..33].to_vec())),
            (Value::from(-3), Value::Bytes(point[33..65].to_vec())),
        ]))
    }

    fn auth_data(&self, rp_id: &str, flags: u8, attested: bool) -> Vec<u8> {
        let mut data = Sha256::digest(rp_id.as_bytes()).to_vec();
        data.push(flags | if attested { 0x40 } else { 0 });
        data.extend_from_slice(&self.count.to_be_bytes());
        if attested {
            data.extend_from_slice(&[0u8; 16]);
            data.extend_from_slice(&u16::try_from(self.id.len()).unwrap().to_be_bytes());
            data.extend_from_slice(&self.id);
            data.extend_from_slice(&self.cose());
        }
        data
    }

    pub fn client_data(kind: &str, challenge: &str, origin: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "type": kind, "challenge": challenge, "origin": origin })).unwrap()
    }

    /// (clientDataJSON, attestationObject)
    pub fn register(&self, challenge: &str, origin: &str, rp_id: &str) -> (Vec<u8>, Vec<u8>) {
        let object = Value::Map(vec![
            (Value::from("fmt"), Value::from("none")),
            (Value::from("attStmt"), Value::Map(vec![])),
            (Value::from("authData"), Value::Bytes(self.auth_data(rp_id, 0x05, true))),
        ]);
        (Self::client_data("webauthn.create", challenge, origin), cbor(&object))
    }

    /// (clientDataJSON, authenticatorData, signature)
    pub fn sign(&mut self, challenge: &str, origin: &str, rp_id: &str, flags: u8) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        self.count += 1;
        let client = Self::client_data("webauthn.get", challenge, origin);
        let auth = self.auth_data(rp_id, flags, false);
        let mut message = auth.clone();
        message.extend_from_slice(&Sha256::digest(&client));
        let sig = self.key.sign(&SystemRandom::new(), &message).unwrap();
        (client, auth, sig.as_ref().to_vec())
    }
}
