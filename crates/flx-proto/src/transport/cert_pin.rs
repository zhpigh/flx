//! Strict TLS leaf-certificate SHA-256 pinning verifier (`PinnedCertVerifier`).
//!
//! Used by production AnyTLS (and other TLS-based) nodes that combine a camouflaged SNI
//! with a 64-hex SHA-256 leaf certificate `fingerprint` instead of `skip-cert-verify: true`.
//! Verifies both constant-time SHA-256 leaf cert equality AND the TLS 1.2 / 1.3 handshake
//! signature proving possession of the corresponding private key.

use std::fmt;
use std::sync::Arc;

use flx_core::OutboundError;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, DigitallySignedStruct, Error as RustlsError, OtherError, SignatureScheme,
};
use sha2::{Digest, Sha256};

use crate::anytls_wire::constant_time_eq_32;

/// Parse and normalize a 64-hex SHA-256 certificate fingerprint (optional `sha256:` prefix,
/// optional `:` separators, uppercase/lowercase hex). Rejects any malformed input fail-closed.
pub fn parse_sha256_fingerprint(raw: &str) -> Result<[u8; 32], OutboundError> {
    let trimmed = raw.trim();
    let without_prefix = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .or_else(|| trimmed.strip_prefix("sha-256:"))
        .or_else(|| trimmed.strip_prefix("SHA-256:"))
        .unwrap_or(trimmed)
        .trim();

    let mut hex_bytes = Vec::with_capacity(64);
    for b in without_prefix.bytes() {
        if b == b':' {
            continue;
        }
        if !b.is_ascii_hexdigit() {
            return Err(OutboundError::HandshakeFailed(
                "invalid TLS certificate SHA-256 fingerprint: non-hex character".to_string(),
            ));
        }
        hex_bytes.push(b);
    }

    if hex_bytes.len() != 64 {
        return Err(OutboundError::HandshakeFailed(format!(
            "invalid TLS certificate SHA-256 fingerprint length: expected 64 hex chars, got {}",
            hex_bytes.len()
        )));
    }

    let mut out = [0u8; 32];
    for (i, pair) in hex_bytes.chunks_exact(2).enumerate() {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

/// Format a 32-byte certificate SHA-256 digest as 64 lowercase hex characters.
pub fn sha256_cert_fingerprint_hex(cert_der: &[u8]) -> String {
    let digest = Sha256::digest(cert_der);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hex_nibble(b: u8) -> Result<u8, OutboundError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(OutboundError::HandshakeFailed(
            "invalid hex digit in TLS fingerprint".to_string(),
        )),
    }
}

#[derive(Debug)]
struct PinMismatchError;

impl fmt::Display for PinMismatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TLS server leaf certificate SHA-256 fingerprint mismatch")
    }
}

impl std::error::Error for PinMismatchError {}

/// Strict leaf-certificate SHA-256 verifier skipping CA/SNI chain validation while
/// enforcing constant-time SHA-256 leaf cert pinning and real TLS 1.2/1.3 signature checks.
#[derive(Debug)]
pub struct PinnedCertVerifier {
    expected_sha256: [u8; 32],
    algs: WebPkiSupportedAlgorithms,
}

impl PinnedCertVerifier {
    pub fn new(expected_sha256: [u8; 32], algs: WebPkiSupportedAlgorithms) -> Self {
        Self {
            expected_sha256,
            algs,
        }
    }
}

impl ServerCertVerifier for PinnedCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let digest = Sha256::digest(end_entity.as_ref());
        let mut actual = [0u8; 32];
        actual.copy_from_slice(&digest);
        if constant_time_eq_32(&actual, &self.expected_sha256) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::InvalidCertificate(CertificateError::Other(
                OtherError(Arc::new(PinMismatchError)),
            )))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}
