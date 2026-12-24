//! Pure-Rust SSH-2.0 `direct-tcpip` outbound dialer (`SshOutbound` + `SshDialer`).
//!
//! Performs RFC 4253 banner + `curve25519-sha256` KEX + `ssh-ed25519` host key verification +
//! `aes256-gcm@openssh.com` AEAD transport + RFC 4252 `ssh-userauth` + RFC 4254 `direct-tcpip`
//! channel forwarding with zero external SSH crate dependencies and zero GPL code.

use std::sync::Arc;

use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{
    CryptoSuiteId, Outbound, OutboundDialer, OutboundError, OutboundNode, OutboundProtocol,
    TargetAddr, Transport, TransportPolymorph,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::builder::build_stream_transport;
use crate::ssh_wire::{
    SSH_CLIENT_BANNER, SSH_MSG_CHANNEL_CLOSE, SSH_MSG_CHANNEL_DATA, SSH_MSG_CHANNEL_EOF,
    SSH_MSG_CHANNEL_OPEN, SSH_MSG_CHANNEL_OPEN_CONFIRMATION, SSH_MSG_CHANNEL_OPEN_FAILURE,
    SSH_MSG_CHANNEL_WINDOW_ADJUST, SSH_MSG_DEBUG, SSH_MSG_DISCONNECT, SSH_MSG_GLOBAL_REQUEST,
    SSH_MSG_IGNORE, SSH_MSG_KEX_ECDH_INIT, SSH_MSG_KEX_ECDH_REPLY, SSH_MSG_KEXINIT,
    SSH_MSG_NEWKEYS, SSH_MSG_REQUEST_FAILURE, SSH_MSG_SERVICE_ACCEPT, SSH_MSG_SERVICE_REQUEST,
    SSH_MSG_USERAUTH_FAILURE, SSH_MSG_USERAUTH_REQUEST, SSH_MSG_USERAUTH_SUCCESS, SshGcmCipher,
    WireReader, build_kexinit_payload, compute_curve25519_exchange_hash, derive_ssh_key,
    exchange_banners, put_bytes, put_str, put_u32, read_ssh_packet,
    verify_ed25519_host_key_and_sig, write_ssh_packet,
};

const CHANNEL_INITIAL_WINDOW: u32 = 2 * 1024 * 1024;
const CHANNEL_MAX_PACKET: u32 = 32 * 1024;

/// Pure-Rust SSH-2.0 `direct-tcpip` tunnel outbound adapter.
pub struct SshOutbound {
    name: String,
    server: TargetAddr,
    username: String,
    password: Option<String>,
    host_key_fingerprint: Option<String>,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for SshOutbound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshOutbound")
            .field("name", &self.name)
            .field("server", &self.server)
            .field("username", &self.username)
            .field("has_password", &self.password.is_some())
            .finish()
    }
}

impl SshOutbound {
    pub fn with_transport(
        name: impl Into<String>,
        server: TargetAddr,
        username: impl Into<String>,
        password: Option<String>,
        host_key_fingerprint: Option<String>,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self {
            name: name.into(),
            server,
            username: username.into(),
            password,
            host_key_fingerprint,
            transport,
        }
    }
}

impl Outbound for SshOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Ssh
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        let server = self.server.clone();
        let username = self.username.clone();
        let password = self.password.clone();
        let host_key_fp = self.host_key_fingerprint.clone();
        let transport = Arc::clone(&self.transport);
        let dst_host = target.host();
        let dst_port = target.port();

        Box::pin(async move {
            let mut conn = transport.dial(&server).await?;
            let (tx_cipher, rx_cipher, remote_channel) = ssh_handshake_and_open_direct_tcpip(
                &mut conn,
                &username,
                password.as_deref(),
                host_key_fp.as_deref(),
                &dst_host,
                dst_port,
            )
            .await?;

            let (app_end, pump_end) = tokio::io::duplex(64 * 1024);
            flx_core::spawn_boxed(async move {
                let _ = run_ssh_channel_pump(conn, tx_cipher, rx_cipher, remote_channel, pump_end)
                    .await;
            });
            Ok(Box::new(app_end) as BoxedStream)
        })
    }
}

async fn ssh_handshake_and_open_direct_tcpip(
    conn: &mut BoxedStream,
    username: &str,
    password: Option<&str>,
    host_key_fp: Option<&str>,
    dst_host: &str,
    dst_port: u16,
) -> Result<(SshGcmCipher, SshGcmCipher, u32), OutboundError> {
    let server_banner = exchange_banners(conn, SSH_CLIENT_BANNER).await?;

    let mut plain_tx = None;
    let mut plain_rx = None;

    let client_kexinit = build_kexinit_payload()?;
    write_ssh_packet(conn, &client_kexinit, &mut plain_tx).await?;
    let server_kexinit = read_next_meaningful_packet(conn, &mut plain_rx).await?;
    if server_kexinit.first() != Some(&SSH_MSG_KEXINIT) {
        return Err(OutboundError::HandshakeFailed(
            "expected SSH_MSG_KEXINIT from server".into(),
        ));
    }

    let mut rng_bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *rng_bytes)
        .map_err(|_| OutboundError::HandshakeFailed("csprng ecdh seed failed".into()))?;
    let client_secret = StaticSecret::from(*rng_bytes);
    let client_pub = PublicKey::from(&client_secret).to_bytes();

    let mut kex_init_msg = Vec::with_capacity(37);
    kex_init_msg.push(SSH_MSG_KEX_ECDH_INIT);
    put_bytes(&mut kex_init_msg, &client_pub);
    write_ssh_packet(conn, &kex_init_msg, &mut plain_tx).await?;

    let reply = read_next_meaningful_packet(conn, &mut plain_rx).await?;
    let mut rd = WireReader::new(&reply);
    if rd.read_u8()? != SSH_MSG_KEX_ECDH_REPLY {
        return Err(OutboundError::HandshakeFailed(
            "expected SSH_MSG_KEX_ECDH_REPLY".into(),
        ));
    }
    let host_key_blob = rd.read_bytes()?;
    let server_pub_slice = rd.read_bytes()?;
    let sig_blob = rd.read_bytes()?;
    let server_pub_arr: [u8; 32] = server_pub_slice
        .try_into()
        .map_err(|_| OutboundError::HandshakeFailed("invalid curve25519 server pubkey".into()))?;

    let shared = client_secret.diffie_hellman(&PublicKey::from(server_pub_arr));
    let shared_bytes = *shared.as_bytes();
    let exchange_hash = compute_curve25519_exchange_hash(
        SSH_CLIENT_BANNER,
        &server_banner,
        &client_kexinit,
        &server_kexinit,
        host_key_blob,
        &client_pub,
        &server_pub_arr,
        &shared_bytes,
    );
    verify_ed25519_host_key_and_sig(host_key_blob, sig_blob, &exchange_hash, host_key_fp)?;

    write_ssh_packet(conn, &[SSH_MSG_NEWKEYS], &mut plain_tx).await?;
    let server_newkeys = read_next_meaningful_packet(conn, &mut plain_rx).await?;
    if server_newkeys.first() != Some(&SSH_MSG_NEWKEYS) {
        return Err(OutboundError::HandshakeFailed(
            "expected SSH_MSG_NEWKEYS".into(),
        ));
    }

    let iv_c2s = derive_ssh_key(&shared_bytes, &exchange_hash, b'A', &exchange_hash, 12);
    let iv_s2c = derive_ssh_key(&shared_bytes, &exchange_hash, b'B', &exchange_hash, 12);
    let key_c2s = derive_ssh_key(&shared_bytes, &exchange_hash, b'C', &exchange_hash, 32);
    let key_s2c = derive_ssh_key(&shared_bytes, &exchange_hash, b'D', &exchange_hash, 32);
    let mut tx_cipher = Some(SshGcmCipher::new(&key_c2s, &iv_c2s)?);
    let mut rx_cipher = Some(SshGcmCipher::new(&key_s2c, &iv_s2c)?);

    let mut svc_req = Vec::with_capacity(24);
    svc_req.push(SSH_MSG_SERVICE_REQUEST);
    put_str(&mut svc_req, "ssh-userauth");
    write_ssh_packet(conn, &svc_req, &mut tx_cipher).await?;
    let svc_acc = read_next_meaningful_packet(conn, &mut rx_cipher).await?;
    if svc_acc.first() != Some(&SSH_MSG_SERVICE_ACCEPT) {
        return Err(OutboundError::HandshakeFailed(
            "SSH server rejected ssh-userauth service".into(),
        ));
    }

    let mut auth_req = Vec::with_capacity(96);
    auth_req.push(SSH_MSG_USERAUTH_REQUEST);
    put_str(&mut auth_req, username);
    put_str(&mut auth_req, "ssh-connection");
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        put_str(&mut auth_req, "password");
        auth_req.push(0);
        put_str(&mut auth_req, pw);
    } else {
        put_str(&mut auth_req, "none");
    }
    write_ssh_packet(conn, &auth_req, &mut tx_cipher).await?;
    let auth_resp = read_next_meaningful_packet(conn, &mut rx_cipher).await?;
    match auth_resp.first().copied() {
        Some(SSH_MSG_USERAUTH_SUCCESS) => {}
        Some(SSH_MSG_USERAUTH_FAILURE) => {
            return Err(OutboundError::HandshakeFailed(
                "SSH authentication failed".into(),
            ));
        }
        _ => {
            return Err(OutboundError::HandshakeFailed(
                "unexpected SSH userauth response".into(),
            ));
        }
    }

    let mut open_req = Vec::with_capacity(64 + dst_host.len());
    open_req.push(SSH_MSG_CHANNEL_OPEN);
    put_str(&mut open_req, "direct-tcpip");
    put_u32(&mut open_req, 0); // sender_channel
    put_u32(&mut open_req, CHANNEL_INITIAL_WINDOW);
    put_u32(&mut open_req, CHANNEL_MAX_PACKET);
    put_str(&mut open_req, dst_host);
    put_u32(&mut open_req, u32::from(dst_port));
    put_str(&mut open_req, "127.0.0.1");
    put_u32(&mut open_req, 0);
    write_ssh_packet(conn, &open_req, &mut tx_cipher).await?;

    let remote_channel = loop {
        let pkt = read_next_meaningful_packet(conn, &mut rx_cipher).await?;
        match pkt.first().copied() {
            Some(SSH_MSG_CHANNEL_OPEN_CONFIRMATION) => {
                let mut r = WireReader::new(&pkt[1..]);
                let _recipient = r.read_u32()?;
                let sender = r.read_u32()?;
                break sender;
            }
            Some(SSH_MSG_CHANNEL_OPEN_FAILURE) => {
                return Err(OutboundError::HandshakeFailed(
                    "SSH direct-tcpip channel open rejected".into(),
                ));
            }
            Some(SSH_MSG_GLOBAL_REQUEST) => {
                write_ssh_packet(conn, &[SSH_MSG_REQUEST_FAILURE], &mut tx_cipher).await?;
            }
            _ => {}
        }
    };

    Ok((tx_cipher.unwrap(), rx_cipher.unwrap(), remote_channel))
}

async fn read_next_meaningful_packet(
    conn: &mut BoxedStream,
    cipher: &mut Option<SshGcmCipher>,
) -> Result<Vec<u8>, OutboundError> {
    for _ in 0..32 {
        let pkt = read_ssh_packet(conn, cipher).await?;
        match pkt.first().copied() {
            Some(SSH_MSG_IGNORE | SSH_MSG_DEBUG) => continue,
            Some(SSH_MSG_DISCONNECT) => {
                return Err(OutboundError::HandshakeFailed(
                    "SSH peer disconnected during handshake".into(),
                ));
            }
            _ => return Ok(pkt),
        }
    }
    Err(OutboundError::HandshakeFailed(
        "too many SSH ignore/debug frames".into(),
    ))
}

async fn run_ssh_channel_pump(
    conn: BoxedStream,
    tx_cipher: SshGcmCipher,
    rx_cipher: SshGcmCipher,
    remote_channel: u32,
    pump_end: tokio::io::DuplexStream,
) -> Result<(), OutboundError> {
    let (mut ssh_rd, mut ssh_wr) = tokio::io::split(conn);
    let (mut app_rd, mut app_wr) = tokio::io::split(pump_end);
    let mut tx = Some(tx_cipher);
    let mut rx = Some(rx_cipher);

    let send_task = async move {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let n = app_rd.read(&mut buf).await?;
            if n == 0 {
                let mut eof = Vec::with_capacity(5);
                eof.push(SSH_MSG_CHANNEL_EOF);
                put_u32(&mut eof, remote_channel);
                let _ = write_ssh_packet(&mut ssh_wr, &eof, &mut tx).await;
                break;
            }
            let mut frame = Vec::with_capacity(9 + n);
            frame.push(SSH_MSG_CHANNEL_DATA);
            put_u32(&mut frame, remote_channel);
            put_bytes(&mut frame, &buf[..n]);
            write_ssh_packet(&mut ssh_wr, &frame, &mut tx).await?;
        }
        Ok::<(), OutboundError>(())
    };

    let recv_task = async move {
        loop {
            let pkt = read_ssh_packet(&mut ssh_rd, &mut rx).await?;
            match pkt.first().copied() {
                Some(SSH_MSG_CHANNEL_DATA) => {
                    let mut r = WireReader::new(&pkt[1..]);
                    let _chan = r.read_u32()?;
                    let data = r.read_bytes()?;
                    app_wr.write_all(data).await?;
                    app_wr.flush().await?;
                }
                Some(SSH_MSG_CHANNEL_EOF | SSH_MSG_CHANNEL_CLOSE | SSH_MSG_DISCONNECT) => {
                    let _ = app_wr.shutdown().await;
                    break;
                }
                Some(SSH_MSG_CHANNEL_WINDOW_ADJUST | SSH_MSG_IGNORE | SSH_MSG_DEBUG) => {}
                _ => {}
            }
        }
        Ok::<(), OutboundError>(())
    };

    let _ = tokio::try_join!(send_task, recv_task);
    Ok(())
}

/// Registered `OutboundDialer` for `OutboundProtocol::Ssh` (`ssh://` / `direct-tcpip`).
#[derive(Debug, Default)]
pub struct SshDialer;

impl OutboundDialer for SshDialer {
    fn protocol_id(&self) -> &str {
        "ssh"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("ssh", CryptoSuiteId::StreamAead);
        d.tags = vec!["direct_tcpip".into(), "curve25519_sha256".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        if node.server.trim().is_empty() || node.port == 0 {
            return Err(OutboundError::HandshakeFailed(
                "missing SSH server host or port".into(),
            ));
        }
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let username = node
            .transport_options
            .get("username")
            .or_else(|| node.transport_options.get("user"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "root".to_string());
        let password = node
            .credential_ref
            .clone()
            .or_else(|| node.transport_options.get("password").cloned());
        let host_key_fp = node
            .transport_options
            .get("host_key_fingerprint")
            .or_else(|| node.transport_options.get("fp"))
            .cloned();
        let transport = build_stream_transport(node, false);
        Ok(Arc::new(SshOutbound::with_transport(
            node.name.clone(),
            target,
            username,
            password,
            host_key_fp,
            transport,
        )))
    }
}
