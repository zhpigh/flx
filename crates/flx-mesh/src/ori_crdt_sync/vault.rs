//! Mandatory E2EE vault envelope and zeroize-on-drop secret buffer for `ori` `sovereign_vault`.

use std::fmt;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use super::OriSyncError;

/// Domain separation prefix for `sovereign_vault` inner payload AEAD AAD.
const VAULT_AAD_PREFIX: &[u8] = b"ori.crdt.sync.v1:vault_item:";

/// Zeroize-on-drop buffer for decrypted `sovereign_vault` secret bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct VaultSecretBytes(Vec<u8>);

impl VaultSecretBytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Scrub memory via `zeroize::Zeroize` and confirm every byte is zeroed.
    pub fn scrub(&mut self) -> bool {
        self.0.zeroize();
        self.0.iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for VaultSecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VaultSecretBytes([REDACTED])")
    }
}

impl Drop for VaultSecretBytes {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Encrypted item payload mandatory for `OriNamespace::SovereignVault`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultCiphertext {
    pub key_epoch: u64,
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

impl VaultCiphertext {
    /// Seal sensitive vault bytes with ChaCha20-Poly1305 bound to `(owner_actor, key, key_epoch)`.
    pub fn seal(
        vault_key: &[u8; 32],
        owner_actor: &str,
        entry_key: &str,
        key_epoch: u64,
        nonce: [u8; 12],
        plaintext: &mut VaultSecretBytes,
    ) -> Result<Self, OriSyncError> {
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, vault_key)
            .map_err(|_| OriSyncError::AeadEncryptionFailed)?;
        let aead = LessSafeKey::new(unbound);
        let aad = build_vault_aad(owner_actor, entry_key, key_epoch);
        let mut buf = plaintext.as_bytes().to_vec();
        aead.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut buf,
        )
        .map_err(|_| OriSyncError::AeadEncryptionFailed)?;
        plaintext.scrub();
        Ok(Self {
            key_epoch,
            nonce,
            ciphertext: buf,
        })
    }

    /// Decrypt vault ciphertext into a zeroize-on-drop `VaultSecretBytes`.
    pub fn open(
        &self,
        vault_key: &[u8; 32],
        owner_actor: &str,
        entry_key: &str,
    ) -> Result<VaultSecretBytes, OriSyncError> {
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, vault_key)
            .map_err(|_| OriSyncError::AeadDecryptionFailed)?;
        let aead = LessSafeKey::new(unbound);
        let aad = build_vault_aad(owner_actor, entry_key, self.key_epoch);
        let mut buf = self.ciphertext.clone();
        let plain_len = aead
            .open_in_place(
                Nonce::assume_unique_for_key(self.nonce),
                Aad::from(&aad),
                &mut buf,
            )
            .map_err(|_| OriSyncError::AeadDecryptionFailed)?
            .len();
        buf.truncate(plain_len);
        Ok(VaultSecretBytes::new(buf))
    }
}

fn build_vault_aad(owner_actor: &str, entry_key: &str, key_epoch: u64) -> Vec<u8> {
    let mut aad =
        Vec::with_capacity(VAULT_AAD_PREFIX.len() + owner_actor.len() + entry_key.len() + 12);
    aad.extend_from_slice(VAULT_AAD_PREFIX);
    aad.extend_from_slice(owner_actor.as_bytes());
    aad.push(b'|');
    aad.extend_from_slice(entry_key.as_bytes());
    aad.push(b'|');
    aad.extend_from_slice(&key_epoch.to_be_bytes());
    aad
}
