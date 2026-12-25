//! Async split TLS/443 DERP relay client (`TlsDerpReader` / `TlsDerpWriter`, 0 `unsafe`).

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::{TlsConnector, client::TlsStream};
use zeroize::Zeroize;

use crate::derp_client::build_derp_auth_payload;
use crate::derp_state::{DerpFrame, open_derp_payload, seal_derp_payload};

use super::tls_relay::{read_frame_async, ring_crypto_provider};

/// Async split reader half of an authenticated TLS/443 DERP relay connection.
pub struct TlsDerpReader {
    local_peer: [u8; 32],
    rd: ReadHalf<TlsStream<TcpStream>>,
}

impl std::fmt::Debug for TlsDerpReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsDerpReader").finish()
    }
}

impl TlsDerpReader {
    pub async fn recv_encrypted(
        &mut self,
        e2ee_key: &[u8; 32],
        wait: Duration,
    ) -> Result<([u8; 32], Vec<u8>), Error> {
        loop {
            match read_frame_async(&mut self.rd, wait).await? {
                DerpFrame::RecvPacket {
                    src_peer,
                    ciphertext,
                } => {
                    let plain =
                        open_derp_payload(&src_peer, &self.local_peer, e2ee_key, &ciphertext)?;
                    return Ok((src_peer, plain));
                }
                DerpFrame::KeepAliveAck { .. } => continue,
                other => {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!("unexpected TLS DERP frame {other:?}"),
                    ));
                }
            }
        }
    }
}

/// Async split writer half of an authenticated TLS/443 DERP relay connection.
pub struct TlsDerpWriter {
    local_peer: [u8; 32],
    wr: WriteHalf<TlsStream<TcpStream>>,
}

impl std::fmt::Debug for TlsDerpWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsDerpWriter").finish()
    }
}

impl TlsDerpWriter {
    pub async fn send_encrypted(
        &mut self,
        dst_peer: [u8; 32],
        e2ee_key: &[u8; 32],
        plaintext: &[u8],
    ) -> Result<(), Error> {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        let ct = seal_derp_payload(&self.local_peer, &dst_peer, e2ee_key, nonce, plaintext)?;
        let wire = DerpFrame::SendPacket {
            dst_peer,
            ciphertext: ct,
        }
        .encode()?;
        self.wr.write_all(&wire).await
    }
}

/// Connect to a `TlsMeshRelayServer` with pinned root/self-signed CA certificate DER and return
/// split async `(TlsDerpReader, TlsDerpWriter)` halves ready for concurrent Mesh I/O.
pub async fn connect_tls_derp_relay(
    server_addr: SocketAddr,
    sni: &str,
    trusted_ca_der: CertificateDer<'static>,
    local_peer: [u8; 32],
    region_id: u16,
    wait: Duration,
) -> Result<(TlsDerpReader, TlsDerpWriter), Error> {
    let mut roots = RootCertStore::empty();
    roots
        .add(trusted_ca_der)
        .map_err(|e| Error::new(ErrorKind::InvalidInput, format!("invalid CA cert: {e}")))?;
    let cfg = ClientConfig::builder_with_provider(ring_crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::other(format!("rustls client versions: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();

    let server_name = ServerName::try_from(sni.to_string())
        .map_err(|e| Error::new(ErrorKind::InvalidInput, format!("invalid SNI '{sni}': {e}")))?;
    let tcp = timeout(wait, TcpStream::connect(server_addr))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "TLS DERP TCP connect timed out"))??;
    let _ = tcp.set_nodelay(true);
    let tls = timeout(
        wait,
        TlsConnector::from(Arc::new(cfg)).connect(server_name, tcp),
    )
    .await
    .map_err(|_| Error::new(ErrorKind::TimedOut, "TLS DERP handshake timed out"))??;

    let (mut rd, mut wr) = tokio::io::split(tls);
    let challenge = match read_frame_async(&mut rd, wait).await? {
        DerpFrame::AuthChallenge { challenge, .. } => challenge,
        _ => return Err(Error::new(ErrorKind::InvalidData, "missing auth challenge")),
    };
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|_| Error::other("csprng failure"))?;
    let kp = Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|_| Error::other("ed25519 keygen failed"))?;
    seed.zeroize();
    let mut signer_pub = [0u8; 32];
    signer_pub.copy_from_slice(kp.public_key().as_ref());
    let auth_msg = build_derp_auth_payload(region_id, &challenge, &local_peer);
    let mut sig = [0u8; 64];
    sig.copy_from_slice(kp.sign(&auth_msg).as_ref());

    let reg = DerpFrame::RegisterAuth {
        peer_key: local_peer,
        region_id,
        signer_pubkey: signer_pub,
        signature: sig,
    }
    .encode()?;
    wr.write_all(&reg).await?;
    match read_frame_async(&mut rd, wait).await? {
        DerpFrame::RegisterAck { accepted: true, .. } => Ok((
            TlsDerpReader { local_peer, rd },
            TlsDerpWriter { local_peer, wr },
        )),
        _ => Err(Error::new(
            ErrorKind::PermissionDenied,
            "TLS DERP registration rejected",
        )),
    }
}
