//! E2E test for pure-Rust `SshOutbound` / `SshDialer` (`curve25519-sha256` + `ssh-ed25519` +
//! `aes256-gcm@openssh.com` + `direct-tcpip`) against a real loopback SSH-2.0 server and TCP echo target.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use flx_core::{OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::ssh_wire::{
    SSH_MSG_CHANNEL_DATA, SSH_MSG_CHANNEL_EOF, SSH_MSG_CHANNEL_OPEN,
    SSH_MSG_CHANNEL_OPEN_CONFIRMATION, SSH_MSG_KEX_ECDH_INIT, SSH_MSG_KEX_ECDH_REPLY,
    SSH_MSG_KEXINIT, SSH_MSG_NEWKEYS, SSH_MSG_SERVICE_ACCEPT, SSH_MSG_SERVICE_REQUEST,
    SSH_MSG_USERAUTH_FAILURE, SSH_MSG_USERAUTH_REQUEST, SSH_MSG_USERAUTH_SUCCESS, SshGcmCipher,
    WireReader, build_kexinit_payload, compute_curve25519_exchange_hash, derive_ssh_key,
    exchange_banners, put_bytes, put_str, put_u32, read_ssh_packet, write_ssh_packet,
};
use flx_proto::{build_proto_outbound, default_dialer_registry, protocol_capabilities};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use x25519_dalek::{PublicKey, StaticSecret};

const TEST_SERVER_BANNER: &str = "SSH-2.0-flx_test_sshd";

async fn spawn_echo_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

async fn spawn_test_ssh_server(
    expected_user: &'static str,
    expected_pass: &'static str,
) -> (SocketAddr, String) {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let mut host_key_blob = Vec::new();
    put_str(&mut host_key_blob, "ssh-ed25519");
    put_bytes(&mut host_key_blob, keypair.public_key().as_ref());
    let fp = format!(
        "SHA256:{}",
        STANDARD_NO_PAD.encode(Sha256::digest(&host_key_blob))
    );

    let pkcs8_bytes = pkcs8.as_ref().to_vec();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let pkcs8_clone = pkcs8_bytes.clone();
            let hk_blob = host_key_blob.clone();
            tokio::spawn(async move {
                let _ = handle_ssh_conn(
                    &mut stream,
                    &pkcs8_clone,
                    &hk_blob,
                    expected_user,
                    expected_pass,
                )
                .await;
            });
        }
    });
    (addr, fp)
}

async fn handle_ssh_conn(
    stream: &mut TcpStream,
    pkcs8_bytes: &[u8],
    host_key_blob: &[u8],
    expected_user: &str,
    expected_pass: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8_bytes)?;
    let client_banner = exchange_banners(stream, TEST_SERVER_BANNER).await?;

    let mut plain_tx = None;
    let mut plain_rx = None;
    let client_kexinit = read_ssh_packet(stream, &mut plain_rx).await?;
    assert_eq!(client_kexinit[0], SSH_MSG_KEXINIT);
    let server_kexinit = build_kexinit_payload()?;
    write_ssh_packet(stream, &server_kexinit, &mut plain_tx).await?;

    let ecdh_init = read_ssh_packet(stream, &mut plain_rx).await?;
    let mut rd = WireReader::new(&ecdh_init);
    assert_eq!(rd.read_u8()?, SSH_MSG_KEX_ECDH_INIT);
    let client_pub: [u8; 32] = rd.read_bytes()?.try_into()?;

    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).unwrap();
    let server_secret = StaticSecret::from(seed);
    let server_pub = PublicKey::from(&server_secret).to_bytes();
    let shared = *server_secret
        .diffie_hellman(&PublicKey::from(client_pub))
        .as_bytes();

    let h = compute_curve25519_exchange_hash(
        &client_banner,
        TEST_SERVER_BANNER,
        &client_kexinit,
        &server_kexinit,
        host_key_blob,
        &client_pub,
        &server_pub,
        &shared,
    );
    let sig = keypair.sign(&h);
    let mut sig_blob = Vec::new();
    put_str(&mut sig_blob, "ssh-ed25519");
    put_bytes(&mut sig_blob, sig.as_ref());

    let mut reply = Vec::new();
    reply.push(SSH_MSG_KEX_ECDH_REPLY);
    put_bytes(&mut reply, host_key_blob);
    put_bytes(&mut reply, &server_pub);
    put_bytes(&mut reply, &sig_blob);
    write_ssh_packet(stream, &reply, &mut plain_tx).await?;

    write_ssh_packet(stream, &[SSH_MSG_NEWKEYS], &mut plain_tx).await?;
    let client_nk = read_ssh_packet(stream, &mut plain_rx).await?;
    assert_eq!(client_nk[0], SSH_MSG_NEWKEYS);

    let iv_c2s = derive_ssh_key(&shared, &h, b'A', &h, 12);
    let iv_s2c = derive_ssh_key(&shared, &h, b'B', &h, 12);
    let key_c2s = derive_ssh_key(&shared, &h, b'C', &h, 32);
    let key_s2c = derive_ssh_key(&shared, &h, b'D', &h, 32);
    let mut rx_cipher = Some(SshGcmCipher::new(&key_c2s, &iv_c2s)?);
    let mut tx_cipher = Some(SshGcmCipher::new(&key_s2c, &iv_s2c)?);

    let svc = read_ssh_packet(stream, &mut rx_cipher).await?;
    assert_eq!(svc[0], SSH_MSG_SERVICE_REQUEST);
    let mut acc = vec![SSH_MSG_SERVICE_ACCEPT];
    put_str(&mut acc, "ssh-userauth");
    write_ssh_packet(stream, &acc, &mut tx_cipher).await?;

    let auth = read_ssh_packet(stream, &mut rx_cipher).await?;
    let mut ard = WireReader::new(&auth);
    assert_eq!(ard.read_u8()?, SSH_MSG_USERAUTH_REQUEST);
    let user = std::str::from_utf8(ard.read_bytes()?)?;
    let _service = ard.read_bytes()?;
    let method = std::str::from_utf8(ard.read_bytes()?)?;
    let authed = if method == "password" {
        let _change = ard.read_u8()?;
        let pass = std::str::from_utf8(ard.read_bytes()?)?;
        user == expected_user && pass == expected_pass
    } else {
        false
    };
    if !authed {
        let mut fail = vec![SSH_MSG_USERAUTH_FAILURE];
        put_str(&mut fail, "password");
        fail.push(0);
        write_ssh_packet(stream, &fail, &mut tx_cipher).await?;
        return Ok(());
    }
    write_ssh_packet(stream, &[SSH_MSG_USERAUTH_SUCCESS], &mut tx_cipher).await?;

    let open = read_ssh_packet(stream, &mut rx_cipher).await?;
    let mut ord = WireReader::new(&open);
    assert_eq!(ord.read_u8()?, SSH_MSG_CHANNEL_OPEN);
    let _ctype = ord.read_bytes()?;
    let client_chan = ord.read_u32()?;
    let _win = ord.read_u32()?;
    let _maxp = ord.read_u32()?;
    let dst_host = std::str::from_utf8(ord.read_bytes()?)?.to_string();
    let dst_port = ord.read_u32()? as u16;

    let mut target_stream = TcpStream::connect((dst_host.as_str(), dst_port)).await?;
    let mut confirm = vec![SSH_MSG_CHANNEL_OPEN_CONFIRMATION];
    put_u32(&mut confirm, client_chan);
    put_u32(&mut confirm, 7);
    put_u32(&mut confirm, 1024 * 1024);
    put_u32(&mut confirm, 32 * 1024);
    write_ssh_packet(stream, &confirm, &mut tx_cipher).await?;

    loop {
        let pkt = read_ssh_packet(stream, &mut rx_cipher).await?;
        match pkt.first().copied() {
            Some(SSH_MSG_CHANNEL_DATA) => {
                let mut r = WireReader::new(&pkt[1..]);
                let _chan = r.read_u32()?;
                let data = r.read_bytes()?;
                target_stream.write_all(data).await?;
                let mut resp = vec![0u8; data.len()];
                target_stream.read_exact(&mut resp).await?;
                let mut out = vec![SSH_MSG_CHANNEL_DATA];
                put_u32(&mut out, client_chan);
                put_bytes(&mut out, &resp);
                write_ssh_packet(stream, &out, &mut tx_cipher).await?;
            }
            Some(SSH_MSG_CHANNEL_EOF) => break,
            _ => break,
        }
    }
    Ok(())
}

#[tokio::test]
async fn ssh_dialer_real_direct_tcpip_roundtrip_and_security_rejections() {
    let reg = default_dialer_registry();
    assert!(reg.is_protocol_dialable("ssh"));
    assert!(OutboundProtocol::Ssh.is_dialable());
    assert!(
        protocol_capabilities()
            .dialable_protocols
            .iter()
            .any(|p| p == "ssh")
    );

    let echo_addr = spawn_echo_server().await;
    let (ssh_addr, host_fp) = spawn_test_ssh_server("alice", "s3cr3t-pass").await;

    let mut opts = BTreeMap::new();
    opts.insert("username".into(), "alice".into());
    opts.insert("host_key_fingerprint".into(), host_fp.clone());
    let node = OutboundNode::new(
        "ssh-hop",
        OutboundProtocol::Ssh,
        ssh_addr.ip().to_string(),
        ssh_addr.port(),
        Some("s3cr3t-pass".into()),
        opts.clone(),
    );

    let outbound = build_proto_outbound(&node);
    let mut stream = outbound
        .connect(&TargetAddr::Socket(echo_addr))
        .await
        .expect("SSH direct-tcpip connect");
    stream.write_all(b"hello-over-ssh-gcm").await.unwrap();
    stream.flush().await.unwrap();
    let mut echoed = [0u8; 18];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"hello-over-ssh-gcm");

    // Wrong host key fingerprint must fail closed before auth.
    let mut bad_fp_opts = opts.clone();
    bad_fp_opts.insert(
        "host_key_fingerprint".into(),
        "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
    );
    let bad_fp_node = OutboundNode::new(
        "ssh-bad-fp",
        OutboundProtocol::Ssh,
        ssh_addr.ip().to_string(),
        ssh_addr.port(),
        Some("s3cr3t-pass".into()),
        bad_fp_opts,
    );
    assert!(
        build_proto_outbound(&bad_fp_node)
            .connect(&TargetAddr::Socket(echo_addr))
            .await
            .is_err()
    );

    // Wrong password must fail authentication.
    let bad_pw_node = OutboundNode::new(
        "ssh-bad-pw",
        OutboundProtocol::Ssh,
        ssh_addr.ip().to_string(),
        ssh_addr.port(),
        Some("wrong-pass".into()),
        opts,
    );
    assert!(
        build_proto_outbound(&bad_pw_node)
            .connect(&TargetAddr::Socket(echo_addr))
            .await
            .is_err()
    );
}
