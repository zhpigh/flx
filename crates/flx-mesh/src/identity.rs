use std::net::{IpAddr, Ipv4Addr};

use flx_proto::cgnat_ipv4;
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Interoperable mesh overlay ecosystem descriptors supported alongside native `flx-mesh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UniversalMeshProvider {
    #[default]
    FlxNative,
    Tailscale,
    Headscale,
    ZeroTier,
    EasyTier,
    NetBird,
    Nebula,
}

impl UniversalMeshProvider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FlxNative => "flx_native",
            Self::Tailscale => "tailscale",
            Self::Headscale => "headscale",
            Self::ZeroTier => "zerotier",
            Self::EasyTier => "easytier",
            Self::NetBird => "netbird",
            Self::Nebula => "nebula",
        }
    }
}

/// Decentralized zero-account network configuration (network name + shared secret -> CGNAT 100.64.0.0/10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshNetworkConfig {
    pub network_name: String,
    /// Secret is never serialized out in status views; used to derive AEAD session keys and virtual IPs.
    #[serde(skip_serializing)]
    pub shared_secret: String,
    pub magic_dns_suffix: String,
    pub provider: UniversalMeshProvider,
}

impl MeshNetworkConfig {
    pub fn zero_account(network_name: impl Into<String>, shared_secret: impl Into<String>) -> Self {
        let name = network_name.into();
        let dns = format!(
            "{}.flx.mesh",
            name.trim()
                .to_ascii_lowercase()
                .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-")
        );
        Self {
            network_name: name,
            shared_secret: shared_secret.into(),
            magic_dns_suffix: dns,
            provider: UniversalMeshProvider::FlxNative,
        }
    }

    /// Derive a 32-byte network symmetric key via BLAKE3 domain separation.
    pub fn derive_network_key(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"flx-mesh-net-v1:");
        hasher.update(self.network_name.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(self.shared_secret.as_bytes());
        *hasher.finalize().as_bytes()
    }

    /// Deterministically derive a collision-resistant CGNAT virtual IPv4 (`100.64.0.0/10`)
    /// from `(network_name, peer_pubkey)` with zero central DHCP/account server!
    pub fn derive_virtual_ip(&self, pubkey_bytes: &[u8]) -> IpAddr {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"flx-mesh-cgnat-v1:");
        hasher.update(self.network_name.as_bytes());
        hasher.update(pubkey_bytes);
        let digest = hasher.finalize();
        let b = digest.as_bytes()[0] & 0x3F;
        let c = digest.as_bytes()[1];
        let d = digest.as_bytes()[2].clamp(2, 253);
        cgnat_ipv4(b, c, d)
    }

    /// Check if an IP falls inside the zero-account RFC 6598 CGNAT range `100.64.0.0/10`.
    pub const fn is_cgnat_v4(ip: Ipv4Addr) -> bool {
        let o = ip.octets();
        o[0] == 100 && (o[1] & 0xC0) == 64
    }
}

/// Cryptographic sovereign identity for a `flx-mesh` node (`flx://peer/<ed25519_pubkey_hex>`).
pub struct PeerIdentity {
    keypair: Ed25519KeyPair,
    pubkey_hex: String,
    fingerprint: String,
    node_id: String,
}

impl std::fmt::Debug for PeerIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PeerIdentity")
            .field("node_id", &self.node_id)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

/// Public, serializable summary of a sovereign peer identity (safe to share over the wire).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicPeerIdentity {
    pub node_id: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub hostname: String,
    pub virtual_ip: IpAddr,
    pub provider: UniversalMeshProvider,
}

impl PeerIdentity {
    /// Generate a fresh sovereign Ed25519 identity backed by OS CSPRNG.
    pub fn generate() -> Result<Self, std::io::Error> {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| {
            std::io::Error::other("failed to generate Ed25519 PKCS#8 sovereign identity")
        })?;
        Self::from_pkcs8(pkcs8.as_ref())
    }

    /// Construct a deterministic Ed25519 sovereign identity from a 32-byte seed (useful for tests/vaults).
    pub fn from_seed(seed: &[u8; 32]) -> Result<Self, std::io::Error> {
        let keypair = Ed25519KeyPair::from_seed_unchecked(seed)
            .map_err(|_| std::io::Error::other("invalid Ed25519 seed"))?;
        Ok(Self::from_keypair(keypair))
    }

    /// Load a sovereign Ed25519 identity from PKCS#8 bytes.
    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, std::io::Error> {
        let keypair = Ed25519KeyPair::from_pkcs8(pkcs8)
            .map_err(|_| std::io::Error::other("invalid Ed25519 PKCS#8 document"))?;
        Ok(Self::from_keypair(keypair))
    }

    fn from_keypair(keypair: Ed25519KeyPair) -> Self {
        let pub_bytes = keypair.public_key().as_ref();
        let pubkey_hex = encode_hex(pub_bytes);
        let fingerprint = compute_pubkey_fingerprint(pub_bytes);
        let node_id = format!("flx://peer/{pubkey_hex}");
        Self {
            keypair,
            pubkey_hex,
            fingerprint,
            node_id,
        }
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn pubkey_hex(&self) -> &str {
        &self.pubkey_hex
    }

    pub fn pubkey_bytes(&self) -> &[u8] {
        self.keypair.public_key().as_ref()
    }

    pub fn pubkey_fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Sign an arbitrary challenge/message with this node's Ed25519 private key.
    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.keypair.sign(message).as_ref().to_vec()
    }

    /// Export a safe public descriptor bound to a mesh network's virtual IP.
    pub fn public_descriptor(
        &self,
        hostname: impl Into<String>,
        net: &MeshNetworkConfig,
    ) -> PublicPeerIdentity {
        PublicPeerIdentity {
            node_id: self.node_id.clone(),
            pubkey_hex: self.pubkey_hex.clone(),
            pubkey_fingerprint: self.fingerprint.clone(),
            hostname: hostname.into(),
            virtual_ip: net.derive_virtual_ip(self.pubkey_bytes()),
            provider: net.provider,
        }
    }
}

/// Verify an Ed25519 signature for a peer URI `flx://peer/<pubkey_hex>` and return `(node_id, fingerprint)`.
pub fn verify_peer_signature(
    node_id: &str,
    message: &[u8],
    signature: &[u8],
) -> Result<(String, String), std::io::Error> {
    let hex_part = node_id.strip_prefix("flx://peer/").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "peer node_id must start with flx://peer/",
        )
    })?;
    let pub_bytes = decode_hex(hex_part).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid hex in peer node_id",
        )
    })?;
    if pub_bytes.len() != 32 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Ed25519 public key must be 32 bytes",
        ));
    }
    let verifier = UnparsedPublicKey::new(&ED25519, &pub_bytes);
    verifier.verify(message, signature).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Ed25519 peer signature verification failed",
        )
    })?;
    let fp = compute_pubkey_fingerprint(&pub_bytes);
    Ok((node_id.to_string(), fp))
}

/// Compute a canonical `sha256:<hex>` fingerprint for a peer public key.
pub fn compute_pubkey_fingerprint(pub_bytes: &[u8]) -> String {
    let digest = Sha256::digest(pub_bytes);
    format!("sha256:{}", encode_hex(&digest[..16]))
}

pub fn encode_hex(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(LUT[(b >> 4) as usize] as char);
        out.push(LUT[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 || hex.len() > 256 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_val(bytes[i])?;
        let lo = hex_val(bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

pub(crate) const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
