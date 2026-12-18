use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::{Client, ClientBuilder};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};

/// Comment vérifier le certificat d'un serveur HTTPS.
pub enum Trust {
    /// Autorités publiques embarquées (l'image n'a pas de magasin système).
    Public,
    /// N'importe quel certificat : réservé aux sondes de statut, qui n'envoient aucun secret.
    Any,
    /// Certificat auto-signé mémorisé au premier contact, puis exigé à l'identique.
    Pinned(Arc<Pin>),
}

#[derive(Debug, Default)]
pub struct Pin {
    expected: Option<[u8; 32]>,
    seen: Mutex<Option<[u8; 32]>>,
}

impl Pin {
    pub fn new(expected: Option<&str>) -> Self {
        let expected = expected.and_then(|hex| hex::decode(hex).ok()?.try_into().ok());
        Self {
            expected,
            seen: Mutex::default(),
        }
    }

    /// Empreinte SHA-256 du certificat présenté lors du dernier échange.
    pub fn seen(&self) -> Option<String> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .map(hex::encode)
    }

    pub fn changed(&self) -> bool {
        let seen = *self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        matches!((self.expected, seen), (Some(e), Some(s)) if e != s)
    }

    pub fn is_new(&self) -> bool {
        self.expected.is_none()
    }
}

// `ring` plutôt qu'aws-lc-rs : compilation croisée musl sans cmake.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn builder(trust: Trust) -> Result<ClientBuilder, String> {
    Ok(Client::builder()
        .tls_backend_preconfigured(tls(trust)?)
        .connect_timeout(Duration::from_secs(4))
        .user_agent(concat!("Horizon/", env!("CARGO_PKG_VERSION"))))
}

pub fn tls(trust: Trust) -> Result<rustls::ClientConfig, String> {
    let provider = provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    Ok(match trust {
        Trust::Public => {
            let mut roots = rustls::RootCertStore::empty();
            roots.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
            config.with_root_certificates(roots).with_no_client_auth()
        }
        Trust::Any => config
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Verifier { provider, pin: None }))
            .with_no_client_auth(),
        Trust::Pinned(pin) => config
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Verifier {
                provider,
                pin: Some(pin),
            }))
            .with_no_client_auth(),
    })
}

/// Les apps ne suivent aucune redirection : les en-têtes de clé (`X-Api-Key`…) seraient renvoyés à l'hôte cible.
pub fn app_client(trust: Trust, timeout: Duration) -> Result<Client, String> {
    builder(trust)?
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())
}

/// Code d'erreur d'une requête qui n'a pas abouti, traduit par l'interface.
pub fn failure(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "timeout"
    } else if format!("{e:?}").contains("InvalidCertificate") {
        "certificate"
    } else {
        "unreachable"
    }
}

/// La chaîne n'est pas vérifiée (certificat auto-signé), mais la signature de l'échange l'est toujours : seul le
/// détenteur de la clé privée du certificat accepté peut répondre.
#[derive(Debug)]
struct Verifier {
    provider: Arc<CryptoProvider>,
    pin: Option<Arc<Pin>>,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if let Some(pin) = &self.pin {
            let fingerprint: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
            *pin.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(fingerprint);
            if pin.expected.is_some_and(|e| e != fingerprint) {
                return Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::ApplicationVerificationFailure,
                ));
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}
