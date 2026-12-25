//! Strict zero-metadata E2E privacy layer for Zero-VPS Serverless Rendezvous & Relay:
//! - Opaque BLAKE3-hashed circle/inbox topics (public brokers NEVER see circle names or peer IDs)
//! - ChaCha20-Poly1305 AEAD encryption with fresh 96-bit CSPRNG nonces and AAD topic/kind binding
//!   so every rendezvous announcement, UDP hole-punch frame, and tunneled L3 packet is opaque ciphertext.

use std::io::{Error, ErrorKind};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use zeroize::Zeroize;

/// Wire version for Zero-VPS AEAD frames.
pub const ZERO_VPS_FRAME_VERSION: u8 = 1;
/// Encrypted peer endpoint rendezvous announcement (`lan_v4`, `srflx_v4`, `global_v6`, `nat_type`).
pub const ZERO_VPS_KIND_RENDEZVOUS: u8 = 1;
/// Encrypted raw L3 IPv4/ICMP/TCP/UDP packet.
pub const ZERO_VPS_KIND_L3_PACKET: u8 = 2;
/// Encrypted direct UDP hole-punch Ping (`FLX_PUNCH` request).
pub const ZERO_VPS_KIND_PUNCH_PING: u8 = 3;
/// Encrypted direct UDP hole-punch Pong (`FLX_PUNCH` reply).
pub const ZERO_VPS_KIND_PUNCH_PONG: u8 = 4;

const AEAD_OVERHEAD: usize = 2 + 12 + 16; // version + kind + 96-bit nonce + 128-bit tag
const TOPIC_DOMAIN: &[u8] = b"flx-mesh-topic-v1";
const KEY_DOMAIN: &[u8] = b"flx-zero-vps-e2ee-v1:";
const NTFY_DOMAIN: &[u8] = b"flx-zero-vps-ntfy-v1:";
const AAD_PREFIX: &[u8] = b"flx-zvps-aad-v1:";

/// Derived zero-metadata topic namespace and ChaCha20-Poly1305 E2EE key for a mesh circle.
#[derive(Clone)]
pub struct ZeroVpsCircleCrypto {
    circle_secret: Vec<u8>,
    e2ee_key: [u8; 32],
    circle_topic: String,
    rv_topic: String,
}

impl std::fmt::Debug for ZeroVpsCircleCrypto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZeroVpsCircleCrypto")
            .field("circle_topic", &self.circle_topic)
            .field("rv_topic", &self.rv_topic)
            .finish()
    }
}

impl Drop for ZeroVpsCircleCrypto {
    fn drop(&mut self) {
        self.circle_secret.zeroize();
        self.e2ee_key.zeroize();
    }
}

impl ZeroVpsCircleCrypto {
    /// Derive circle topic hash and E2EE AEAD key from an arbitrary non-empty `circle_secret`.
    pub fn from_secret(circle_secret: &[u8]) -> Result<Self, Error> {
        if circle_secret.is_empty() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "circle_secret must not be empty",
            ));
        }
        let mut topic_hasher = blake3::Hasher::new();
        topic_hasher.update(circle_secret);
        topic_hasher.update(TOPIC_DOMAIN);
        let topic_hex = topic_hasher.finalize().to_hex();
        let circle_topic = format!("flx/v1/{}", &topic_hex[..24]);
        let rv_topic = format!("{circle_topic}/rv");

        let mut key_hasher = blake3::Hasher::new();
        key_hasher.update(KEY_DOMAIN);
        key_hasher.update(circle_secret);
        let e2ee_key = *key_hasher.finalize().as_bytes();

        Ok(Self {
            circle_secret: circle_secret.to_vec(),
            e2ee_key,
            circle_topic,
            rv_topic,
        })
    }

    /// Opaque circle topic root: `flx/v1/<hex(BLAKE3(circle_secret || "flx-mesh-topic-v1"))[0..24]>`.
    pub fn circle_topic(&self) -> &str {
        &self.circle_topic
    }

    /// Opaque rendezvous topic: `<circle_topic>/rv`.
    pub fn rendezvous_topic(&self) -> &str {
        &self.rv_topic
    }

    /// Opaque directed peer inbox topic:
    /// `<circle_topic>/p/<hex(BLAKE3(circle_secret || dst_node_id))[0..16]>`.
    pub fn peer_inbox_topic(&self, dst_node_id: &str) -> String {
        let mut h = blake3::Hasher::new();
        h.update(&self.circle_secret);
        h.update(dst_node_id.as_bytes());
        let hex = h.finalize().to_hex();
        format!("{}/p/{}", self.circle_topic, &hex[..16])
    }

    /// Flat opaque topic slug for HTTPS/WSS port-443 pubsub providers (`ntfy.sh`) that disallow `/`.
    pub fn flat_topic_slug(&self, mqtt_topic: &str) -> String {
        let mut h = blake3::Hasher::new();
        h.update(NTFY_DOMAIN);
        h.update(&self.circle_secret);
        h.update(mqtt_topic.as_bytes());
        let hex = h.finalize().to_hex();
        format!("flx1_{}", &hex[..24])
    }

    /// ChaCha20-Poly1305 encrypt `plaintext` bound to `aad_context` (topic/direction) and `kind`.
    pub fn seal(&self, aad_context: &str, kind: u8, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        self.seal_with_nonce(aad_context, kind, nonce, plaintext)
    }

    /// Deterministic-nonce seal helper (for unit vectors; production callers use `seal`).
    pub(crate) fn seal_with_nonce(
        &self,
        aad_context: &str,
        kind: u8,
        nonce: [u8; 12],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let aad = build_aad(aad_context, kind);
        let ub = UnboundKey::new(&CHACHA20_POLY1305, &self.e2ee_key)
            .map_err(|_| Error::other("invalid e2ee key"))?;
        let key = LessSafeKey::new(ub);
        let mut buf = plaintext.to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut buf,
        )
        .map_err(|_| Error::other("zero-vps AEAD seal failed"))?;

        let mut out = Vec::with_capacity(2 + 12 + buf.len());
        out.push(ZERO_VPS_FRAME_VERSION);
        out.push(kind);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&buf);
        Ok(out)
    }

    /// Authenticate and decrypt an AEAD frame bound to `aad_context`, returning `(kind, plaintext)`.
    pub fn open(&self, aad_context: &str, wire: &[u8]) -> Result<(u8, Vec<u8>), Error> {
        if wire.len() < AEAD_OVERHEAD || wire[0] != ZERO_VPS_FRAME_VERSION {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid zero-vps AEAD frame",
            ));
        }
        let kind = wire[1];
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&wire[2..14]);
        let aad = build_aad(aad_context, kind);
        let ub = UnboundKey::new(&CHACHA20_POLY1305, &self.e2ee_key)
            .map_err(|_| Error::other("invalid e2ee key"))?;
        let key = LessSafeKey::new(ub);
        let mut ct = wire[14..].to_vec();
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&aad),
                &mut ct,
            )
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "zero-vps AEAD auth failed"))?;
        Ok((kind, plain.to_vec()))
    }

    /// Seal a direct UDP frame (`FLX_PUNCH` ping/pong or tunneled L3 packet) bound to the circle.
    pub fn seal_udp(&self, kind: u8, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        self.seal(&self.circle_topic, kind, plaintext)
    }

    /// Open a direct UDP frame bound to the circle.
    pub fn open_udp(&self, wire: &[u8]) -> Result<(u8, Vec<u8>), Error> {
        self.open(&self.circle_topic, wire)
    }
}

fn build_aad(context: &str, kind: u8) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_PREFIX.len() + context.len() + 2);
    aad.extend_from_slice(AAD_PREFIX);
    aad.extend_from_slice(context.as_bytes());
    aad.push(ZERO_VPS_FRAME_VERSION);
    aad.push(kind);
    aad
}
