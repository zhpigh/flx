pub mod bootstrap_dns;
mod bootstrap_dns_tcp;
mod bootstrap_dns_wire;
pub mod cert_pin;
pub mod ech;
pub mod egress;
pub mod grpc;
pub mod http_upgrade;
pub mod reality;
mod reality_config;
mod reality_server;
pub mod tls_fragment;
pub mod ws;
mod ws_early;
pub mod ws_stream;
pub mod xhttp;

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, ServerConfig, SignatureScheme};
use serde::{Deserialize, Serialize};
use tokio_rustls::TlsConnector;

pub use bootstrap_dns::{
    BootstrapResolver, DNS_TYPE_A, DNS_TYPE_AAAA, DNS_TYPE_CNAME, MAX_BOOTSTRAP_CANDIDATES,
    encode_dns_query, is_public_domain, is_safe_bootstrap_ip, parse_dns_response, query_udp_dns,
};
pub use cert_pin::{PinnedCertVerifier, parse_sha256_fingerprint, sha256_cert_fingerprint_hex};
pub use egress::{
    connect_tcp_direct, detect_physical_egress_v4, invalidate_physical_egress_cache,
    is_fake_ip_tun_default_route, query_doh_dns,
};
pub use grpc::{
    GrpcStream, GrpcTransport, MAX_GRPC_MESSAGE_BYTES, accept_grpc_server, decode_grpc_hunk,
    encode_grpc_hunk,
};
pub use http_upgrade::{
    HttpUpgradeTransport, MAX_XHTTP_FRAME_PAYLOAD, XhttpFrame, XhttpStream, XhttpTransport,
    accept_http_upgrade, accept_http_upgrade_with_headers, accept_xhttp_server,
};
pub use reality::{
    ClientHelloProfile, RealityAcceptedMeta, RealityServerConfig, RealityServerStats,
    RealityTransport, TlsFingerprint, ValidatedRealityConfig, accept_reality_server,
    build_reality_session_id, decode_reality_pubkey, decode_reality_short_id,
    generate_reality_keypair, open_reality_session_id,
};
pub use tls_fragment::{
    ECH_VERSION_DRAFT13_RFC, EchCipherSuite, EchConfig, MAX_ECH_CONFIG_LIST_BYTES, MAX_ECH_CONFIGS,
    TlsFragmentConfig, TlsFragmentStream, TlsFragmentTransport, encode_ech_config_list,
    parse_ech_config_list, parse_ech_config_list_base64,
};
pub use ws::{
    DEFAULT_WS_EARLY_DATA_HEADER, MAX_WS_EARLY_DATA_BYTES, MAX_WS_FRAME_PAYLOAD,
    WebSocketTransport, WsStream, accept_ws_server, accept_ws_server_with_headers,
    parse_ws_path_and_ed,
};

/// Reality TLS camouflage parameters carried orthogonally in `TlsConfig`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealityParams {
    pub public_key: String,
    pub short_id: String,
    pub server_name: String,
    pub fingerprint: String,
}

/// TLS client configuration supporting SNI, ALPN, Reality, ECHConfigList, custom CA roots,
/// and strict leaf-certificate SHA-256 pinning (`cert_sha256_pin`).
#[derive(Debug, Clone)]
pub struct TlsConfig {
    pub sni: String,
    pub alpn: Vec<Vec<u8>>,
    pub reality: Option<RealityParams>,
    pub ech_config_list: Option<Vec<EchConfig>>,
    pub root_certs_der: Vec<Vec<u8>>,
    pub cert_sha256_pin: Option<String>,
    pub insecure_skip_verify: bool,
}

impl TlsConfig {
    pub fn new(sni: impl Into<String>) -> Self {
        Self {
            sni: sni.into(),
            alpn: Vec::new(),
            reality: None,
            ech_config_list: None,
            root_certs_der: Vec::new(),
            cert_sha256_pin: None,
            insecure_skip_verify: false,
        }
    }

    pub fn with_alpn(mut self, alpn: Vec<Vec<u8>>) -> Self {
        self.alpn = alpn;
        self
    }

    pub fn with_root_cert_der(mut self, cert_der: Vec<u8>) -> Self {
        self.root_certs_der.push(cert_der);
        self
    }

    pub fn with_cert_sha256_pin(mut self, pin: impl Into<String>) -> Self {
        self.cert_sha256_pin = Some(pin.into());
        self
    }

    pub fn with_reality(mut self, reality: RealityParams) -> Self {
        self.reality = Some(reality);
        self
    }

    pub fn with_ech_config_list(mut self, configs: Vec<EchConfig>) -> Self {
        self.ech_config_list = Some(configs);
        self
    }

    pub fn with_insecure_skip_verify(mut self, skip: bool) -> Self {
        self.insecure_skip_verify = skip;
        self
    }
}

#[derive(Debug)]
struct NoCertVerifier;

impl ServerCertVerifier for NoCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ring_crypto_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[allow(deprecated)]
fn ring_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    // Intentionally use rustls's `ring` provider (Apache-2.0 AND ISC, compact binary, zero CMake).
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Build a `rustls::ClientConfig` backed by the `ring` crypto provider.
///
/// Verification priority (fail-closed):
/// 1. If `cert_sha256_pin` is configured, strictly validate 64-hex format and enforce
///    `PinnedCertVerifier` (constant-time SHA-256 leaf match + TLS 1.2/1.3 signature check).
/// 2. Else if `insecure_skip_verify` is explicitly true, use `NoCertVerifier`.
/// 3. Else use strict WebPKI verification against explicit `root_certs_der` or OS root CAs.
pub fn build_tls_client_config(cfg: &TlsConfig) -> Result<ClientConfig, OutboundError> {
    let provider = ring_crypto_provider();
    let mut client_cfg = if let Some(ref raw_pin) = cfg.cert_sha256_pin {
        let expected = parse_sha256_fingerprint(raw_pin)?;
        let algs = provider.signature_verification_algorithms;
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedCertVerifier::new(expected, algs)))
            .with_no_client_auth()
    } else if cfg.insecure_skip_verify {
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoCertVerifier))
            .with_no_client_auth()
    } else {
        let mut roots = RootCertStore::empty();
        if cfg.root_certs_der.is_empty() {
            load_os_pem_root_certs(&mut roots);
        } else {
            for der in &cfg.root_certs_der {
                roots.add(CertificateDer::from(der.clone())).map_err(|e| {
                    OutboundError::HandshakeFailed(format!("invalid root cert: {e}"))
                })?;
            }
        }
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth()
    };
    client_cfg.alpn_protocols = cfg.alpn.clone();
    Ok(client_cfg)
}

/// Build a `rustls::ServerConfig` backed by the `ring` crypto provider.
pub fn build_tls_server_config(
    cert_chain_der: Vec<Vec<u8>>,
    private_key_der: Vec<u8>,
    alpn: Vec<Vec<u8>>,
) -> Result<ServerConfig, OutboundError> {
    let provider = ring_crypto_provider();
    let certs: Vec<CertificateDer<'static>> = cert_chain_der
        .into_iter()
        .map(CertificateDer::from)
        .collect();
    let key = PrivateKeyDer::try_from(private_key_der)
        .map_err(|e| OutboundError::HandshakeFailed(format!("invalid private key: {e}")))?;
    let mut server_cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| OutboundError::HandshakeFailed(format!("invalid server cert: {e}")))?;
    server_cfg.alpn_protocols = alpn;
    Ok(server_cfg)
}

/// Orthogonal TLS transport composable over any inner `Transport` (TCP, chained outbound, etc.).
pub struct TlsTransport {
    inner: Arc<dyn Transport>,
    config: TlsConfig,
    bootstrap: Option<Arc<BootstrapResolver>>,
}

impl TlsTransport {
    /// Direct TCP + TLS transport with clean Bootstrap DNS failover enabled for public domains.
    pub fn over_tcp(config: TlsConfig) -> Self {
        Self {
            inner: Arc::new(TcpTransport),
            config,
            bootstrap: Some(BootstrapResolver::global()),
        }
    }

    /// Compose TLS over a custom inner transport (Bootstrap DNS disabled by default to preserve chains).
    pub fn new(inner: Arc<dyn Transport>, config: TlsConfig) -> Self {
        Self {
            inner,
            config,
            bootstrap: None,
        }
    }

    pub fn with_global_bootstrap_dns(mut self) -> Self {
        self.bootstrap = Some(BootstrapResolver::global());
        self
    }

    pub fn with_bootstrap_resolver(mut self, resolver: Arc<BootstrapResolver>) -> Self {
        self.bootstrap = Some(resolver);
        self
    }
}

impl Transport for TlsTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let client_cfg = build_tls_client_config(&self.config)?;
            let connector = TlsConnector::from(Arc::new(client_cfg));
            let sni_str = self
                .config
                .reality
                .as_ref()
                .map(|r| r.server_name.as_str())
                .unwrap_or(self.config.sni.as_str());
            let server_name = ServerName::try_from(sni_str.to_string()).map_err(|e| {
                OutboundError::HandshakeFailed(format!("invalid SNI '{sni_str}': {e}"))
            })?;
            if let (Some(resolver), TargetAddr::Domain(host, port)) = (&self.bootstrap, addr)
                && is_public_domain(host)
            {
                return resolver
                    .dial_tls(self.inner.as_ref(), host, *port, &connector, server_name)
                    .await;
            }
            let stream = self.inner.dial(addr).await?;
            let tls_stream = connector.connect(server_name, stream).await.map_err(|e| {
                OutboundError::HandshakeFailed(format!("TLS handshake failed: {e}"))
            })?;
            Ok(Box::new(tls_stream) as BoxedStream)
        })
    }
}

/// Adapts any `Outbound` into a `Transport` so downstream protocols can chain over upstream hops.
pub struct OutboundTransport {
    outbound: Arc<dyn Outbound>,
}

impl OutboundTransport {
    pub fn new(outbound: Arc<dyn Outbound>) -> Self {
        Self { outbound }
    }
}

impl Transport for OutboundTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        self.outbound.connect(addr)
    }
}

pub fn load_os_pem_root_certs(store: &mut RootCertStore) {
    if let Ok(file) = std::env::var("SSL_CERT_FILE") {
        load_pem_file_into(std::path::Path::new(&file), store);
    }
    if let Ok(dir) = std::env::var("SSL_CERT_DIR") {
        load_pem_dir_into(std::path::Path::new(&dir), store);
    }
    const CANDIDATE_PATHS: &[&str] = &[
        "/etc/ssl/cert.pem",
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
    ];
    for path in CANDIDATE_PATHS {
        if !store.is_empty() {
            return;
        }
        load_pem_file_into(std::path::Path::new(path), store);
    }
    for dir in [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ] {
        if !store.is_empty() {
            return;
        }
        load_pem_dir_into(std::path::Path::new(dir), store);
    }
}

fn load_pem_dir_into(dir: &std::path::Path, store: &mut RootCertStore) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                load_pem_file_into(&p, store);
            }
        }
    }
}

fn load_pem_file_into(path: &std::path::Path, store: &mut RootCertStore) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    let mut in_cert = false;
    let mut b64 = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "-----BEGIN CERTIFICATE-----" {
            in_cert = true;
            b64.clear();
        } else if trimmed == "-----END CERTIFICATE-----" && in_cert {
            in_cert = false;
            if let Ok(der) = STANDARD.decode(&b64) {
                let _ = store.add(CertificateDer::from(der));
            }
            b64.clear();
        } else if in_cert {
            b64.push_str(trimmed);
        }
    }
}
