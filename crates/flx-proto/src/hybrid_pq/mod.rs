//! Hybrid Post-Quantum X25519 + ML-KEM-768 (FIPS 203) handshake & pure-Rust KEM module.

pub mod handshake;
pub mod keccak;
pub mod mlkem768;
mod mlkem768_poly;
pub mod types;

pub use handshake::{HybridClientState, HybridPqHandshake, HybridServerPending};
pub use keccak::{sha3_256, sha3_512_parts, shake256_parts};
pub use mlkem768::{
    MLKEM768_CT_LEN, MLKEM768_DK_LEN, MLKEM768_EK_LEN, MLKEM768_SS_LEN, MlKem768Ciphertext,
    MlKem768DecapKey, MlKem768EncapKey, MlKem768Provider, MlKem768SharedSecret, PureRustMlKem768,
};
pub use mlkem768_poly::{compress_d, reduce_q_u32};
pub use types::{
    HYBRID_PQ_CLIENT_SIG_DOMAIN, HYBRID_PQ_SERVER_SIG_DOMAIN, HYBRID_PQ_TRANSCRIPT_DOMAIN,
    HYBRID_PQ_VERSION, HybridClientFinish, HybridClientHello, HybridPqError, HybridPqPolicy,
    HybridServerHello, HybridSessionKeys, HybridStaticIdentity,
};
