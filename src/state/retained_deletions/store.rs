//! Account-bound, authenticated storage for deleted-message display copies.
use super::{RetainedDeletions, next_revision};
use crate::platform::DatabaseKey;
use crate::settings::AccountPaths;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand::Rng;
use sha2::Sha256;
use std::io::{self, Read};
use std::path::PathBuf;

mod writer;
pub use writer::RetainedPersistence;
pub use writer::forget;
use zeroize::Zeroizing;

pub const RETAINED_FILE: &str = "retained-deletions.bin";
const MAGIC: &[u8; 4] = b"QR01";
const CONTEXT: &[u8] = b"quill-retained-deletions-v1";
const NONCE_LEN: usize = 24;
const MAX_FILE: u64 = 16 << 20;

/// A store can only be opened with the confirmed Telegram owner and database key.
pub struct RetainedStore {
    path: PathBuf,
    key: Zeroizing<[u8; 32]>,
    owner: i64,
    saved_revision: u64,
}

impl RetainedStore {
    pub fn new(paths: &AccountPaths, database_key: &DatabaseKey, owner: i64) -> Self {
        let mut key = Zeroizing::new([0; 32]);
        let _ =
            Hkdf::<Sha256>::new(None, database_key.as_bytes()).expand(CONTEXT, key.as_mut_slice());
        Self {
            path: paths.root.join(RETAINED_FILE),
            key,
            owner,
            saved_revision: 0,
        }
    }

    fn aad(&self) -> Vec<u8> {
        [CONTEXT, &self.owner.to_be_bytes()].concat()
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(<&Key>::from(&*self.key))
    }

    /// Missing files are empty. Invalid or unreadable files are errors, so callers
    /// never overwrite data they could not authenticate.
    pub fn read(&mut self) -> io::Result<RetainedDeletions> {
        let file = match std::fs::File::open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(RetainedDeletions::default());
            }
            Err(err) => return Err(err),
        };
        let mut sealed = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut sealed)?;
        if sealed.len() as u64 > MAX_FILE {
            return Err(invalid());
        }
        let rest = sealed.strip_prefix(MAGIC).ok_or_else(invalid)?;
        let (nonce, body) = rest.split_at_checked(NONCE_LEN).ok_or_else(invalid)?;
        let nonce = <&XNonce>::try_from(nonce).map_err(|_| invalid())?;
        let plain = Zeroizing::new(
            self.cipher()
                .decrypt(
                    nonce,
                    Payload {
                        msg: body,
                        aad: &self.aad(),
                    },
                )
                .map_err(|_| invalid())?,
        );
        let mut data: RetainedDeletions = serde_json::from_slice(&plain).map_err(|_| invalid())?;
        data.validate_loaded()?;
        data.revision = next_revision();
        self.saved_revision = data.revision;
        Ok(data)
    }

    /// Write only changed snapshots, using an atomic, synced replacement.
    pub fn save(&mut self, data: &RetainedDeletions) -> io::Result<()> {
        if self.saved_revision == data.revision() {
            return Ok(());
        }
        let plain = Zeroizing::new(serde_json::to_vec(data).map_err(|_| invalid())?);
        if plain.len() as u64 > MAX_FILE - 64 {
            return Err(invalid());
        }
        let mut nonce = [0; NONCE_LEN];
        rand::rng().fill_bytes(&mut nonce);
        let body = self
            .cipher()
            .encrypt(
                <&XNonce>::from(&nonce),
                Payload {
                    msg: &plain,
                    aad: &self.aad(),
                },
            )
            .map_err(|_| invalid())?;
        let mut sealed = Vec::with_capacity(MAGIC.len() + NONCE_LEN + body.len());
        sealed.extend_from_slice(MAGIC);
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&body);
        crate::settings::write_bytes_atomic(&self.path, &sealed)?;
        self.saved_revision = data.revision();
        Ok(())
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid retained message store")
}

#[cfg(test)]
mod tests;
