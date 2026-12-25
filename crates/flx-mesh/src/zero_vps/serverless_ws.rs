//! Shared raw/WebSocket MQTT transport helpers and port-443 HTTPS/WSS (`https://ntfy.sh:443`)
//! serverless relay driver reusing `flx_core::outbound::BoxedStream` (0 `unsafe`).

use std::io::{Error, ErrorKind};
use std::time::{Duration, Instant};

use rustls::pki_types::CertificateDer;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::crypto::ZeroVpsCircleCrypto;
use super::mqtt_wire::{MAX_MQTT_PACKET_BYTES, MqttPacket, decode_mqtt_body, read_mqtt_packet_dyn};
use super::serverless_relay::{OutboundPublish, RelayInboundMessage, ServerlessRelayClient};
use super::tls_roots::{SocketProtectFn, connect_tls_boxed};
use super::ws_stream::{
    WS_OP_BINARY, WS_OP_CLOSE, WS_OP_PING, WS_OP_PONG, WS_OP_TEXT, decode_ntfy_ws_message,
    encode_ntfy_http_post, ws_client_handshake, ws_read_frame, ws_write_frame,
};

pub(super) async fn write_mqtt_transport_frame(
    wr: &mut (dyn AsyncWrite + Unpin + Send),
    is_ws: bool,
    bytes: &[u8],
) -> Result<(), Error> {
    if is_ws {
        ws_write_frame(wr, WS_OP_BINARY, bytes).await
    } else {
        wr.write_all(bytes).await?;
        wr.flush().await
    }
}

pub(super) async fn read_mqtt_transport_packets(
    rd: &mut (dyn AsyncRead + Unpin + Send),
    is_ws: bool,
) -> Result<Vec<MqttPacket>, Error> {
    if !is_ws {
        return Ok(vec![read_mqtt_packet_dyn(rd, MAX_MQTT_PACKET_BYTES).await?]);
    }
    let (op, buf) = ws_read_frame(rd, MAX_MQTT_PACKET_BYTES).await?;
    match op {
        WS_OP_BINARY => Ok(decode_mqtt_frames_from_slice(&buf)),
        WS_OP_CLOSE => Err(Error::new(ErrorKind::UnexpectedEof, "WSS closed")),
        _ => Ok(Vec::new()),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn connect_ntfy_443(
    url: &str,
    host: &str,
    port: u16,
    topics: &[String],
    crypto: &ZeroVpsCircleCrypto,
    custom_ca: Option<CertificateDer<'static>>,
    started: Instant,
    wait: Duration,
    protect_fd: Option<SocketProtectFn>,
) -> Result<ServerlessRelayClient, Error> {
    let rv_topic = crypto.rendezvous_topic().to_string();
    let rv_slug = crypto.flat_topic_slug(&rv_topic);
    let inbox_pair = topics
        .iter()
        .find(|t| t.as_str() != rv_topic.as_str())
        .map(|t| (crypto.flat_topic_slug(t), t.clone()));
    let ws_path = match &inbox_pair {
        Some((islug, _)) => format!("/{rv_slug},{islug}/ws"),
        None => format!("/{rv_slug}/ws"),
    };

    let mut tls =
        connect_tls_boxed(host, port, wait, custom_ca.clone(), protect_fd.as_ref()).await?;
    timeout(wait, ws_client_handshake(&mut tls, host, &ws_path, None))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "ntfy WSS upgrade timed out"))??;

    let rtt_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let (pub_tx, mut pub_rx) = mpsc::channel::<OutboundPublish>(128);
    let (in_tx, in_rx) = mpsc::channel::<RelayInboundMessage>(128);
    let host_owned = host.to_string();
    let crypto_owned = crypto.clone();

    let task = flx_core::spawn_boxed(async move {
        let (mut rd, mut wr) = tokio::io::split(tls);
        loop {
            tokio::select! {
                res = ws_read_frame(&mut rd, MAX_MQTT_PACKET_BYTES) => {
                    match res {
                        Ok((WS_OP_TEXT, buf)) => {
                            if let Ok(txt) = std::str::from_utf8(&buf)
                                && let Some(payload) = decode_ntfy_ws_message(txt)
                            {
                                let topic = inbox_pair
                                    .as_ref()
                                    .filter(|(s, _)| txt.contains(s.as_str()))
                                    .map(|(_, t)| t.clone())
                                    .unwrap_or_else(|| rv_topic.clone());
                                if in_tx.send(RelayInboundMessage { topic, payload }).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Ok((WS_OP_PING, payload)) => {
                            let _ = ws_write_frame(&mut wr, WS_OP_PONG, &payload).await;
                        }
                        Ok((WS_OP_CLOSE, _)) | Err(_) => break,
                        _ => {}
                    }
                }
                cmd = pub_rx.recv() => {
                    let Some(msg) = cmd else { break };
                    let slug = crypto_owned.flat_topic_slug(&msg.topic);
                    let req = encode_ntfy_http_post(&host_owned, &slug, &msg.payload);
                    ntfy_publish_once(&host_owned, port, &req, custom_ca.clone(), protect_fd.as_ref()).await;
                }
            }
        }
    });

    Ok(ServerlessRelayClient::from_parts(
        url.to_string(),
        rtt_ms,
        pub_tx,
        in_rx,
        task,
    ))
}

#[inline(never)]
async fn ntfy_publish_once(
    host: &str,
    port: u16,
    req: &[u8],
    custom_ca: Option<CertificateDer<'static>>,
    protect_fd: Option<&SocketProtectFn>,
) {
    if let Ok(mut t) =
        connect_tls_boxed(host, port, Duration::from_secs(3), custom_ca, protect_fd).await
    {
        let _ = t.write_all(req).await;
        let _ = t.flush().await;
    }
}

fn decode_mqtt_frames_from_slice(mut slice: &[u8]) -> Vec<MqttPacket> {
    let mut out = Vec::new();
    while slice.len() >= 2 {
        let ptype = slice[0] >> 4;
        let flags = slice[0] & 0x0f;
        let mut mult = 1usize;
        let mut rem = 0usize;
        let mut idx = 1usize;
        let mut done = false;
        while idx < slice.len() && idx <= 4 {
            let b = slice[idx];
            rem += usize::from(b & 0x7f) * mult;
            idx += 1;
            if (b & 0x80) == 0 {
                done = true;
                break;
            }
            mult *= 128;
        }
        if !done || idx + rem > slice.len() {
            break;
        }
        if let Ok(pkt) = decode_mqtt_body(ptype, flags, &slice[idx..idx + rem]) {
            out.push(pkt);
        }
        slice = &slice[idx + rem..];
    }
    out
}
