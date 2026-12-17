use std::io::Write;
use std::path::Path;

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};

const KEY_FILE: &str = "secret.key";
const NONCE_LEN: usize = 12;

/// Chiffre les identifiants des apps. La clé vit dans un fichier à part de la base : une copie de la base seule
/// (sauvegarde, partage pour un diagnostic) ne livre aucun secret.
pub struct Secrets {
    cipher: ChaCha20Poly1305,
}

impl Secrets {
    pub fn load_or_create(data_dir: &Path) -> Result<Self, String> {
        let path = data_dir.join(KEY_FILE);
        match std::fs::read(&path) {
            Ok(key) => {
                Self::from_key(&key).ok_or_else(|| format!("{} : clé invalide (32 octets attendus)", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = random::<32>()?;
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                options
                    .open(&path)
                    .and_then(|mut f| f.write_all(&key).and_then(|()| f.sync_all()))
                    .map_err(|e| format!("{} : création impossible ({e})", path.display()))?;
                Ok(Self::from_key(&key).expect("clé de 32 octets"))
            }
            Err(e) => Err(format!("{} : lecture impossible ({e})", path.display())),
        }
    }

    pub fn generate() -> Self {
        Self::from_key(&random::<32>().expect("générateur aléatoire")).expect("clé de 32 octets")
    }

    fn from_key(key: &[u8]) -> Option<Self> {
        Some(Self {
            cipher: ChaCha20Poly1305::new_from_slice(key).ok()?,
        })
    }

    /// `context` lie le chiffré à son emplacement : recopié sur une autre tuile, il ne se déchiffre plus.
    pub fn seal(&self, context: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = random::<NONCE_LEN>()?;
        let sealed = self
            .cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| "chiffrement impossible".to_owned())?;
        let mut out = nonce.to_vec();
        out.extend(sealed);
        Ok(out)
    }

    pub fn open(&self, context: &str, blob: &[u8]) -> Option<Vec<u8>> {
        let (nonce, sealed) = blob.split_at_checked(NONCE_LEN)?;
        let nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
        self.cipher
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: sealed,
                    aad: context.as_bytes(),
                },
            )
            .ok()
    }
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| format!("générateur aléatoire indisponible : {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_values_open_only_in_their_context() {
        let secrets = Secrets::generate();
        let blob = secrets.seal("tile:1", b"cle-api").unwrap();
        assert!(!blob.windows(7).any(|w| w == b"cle-api"));
        assert_eq!(secrets.open("tile:1", &blob).as_deref(), Some(&b"cle-api"[..]));
        assert_eq!(secrets.open("tile:2", &blob), None);
        assert_eq!(Secrets::generate().open("tile:1", &blob), None);
        assert_eq!(secrets.open("tile:1", &blob[..5]), None);
    }

    #[test]
    fn key_file_is_created_once_and_reused() {
        let dir = std::env::temp_dir().join(format!("horizon-secrets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join(KEY_FILE));
        let blob = Secrets::load_or_create(&dir).unwrap().seal("x", b"valeur").unwrap();
        let again = Secrets::load_or_create(&dir).unwrap();
        assert_eq!(again.open("x", &blob).as_deref(), Some(&b"valeur"[..]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(KEY_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
