//! Multi-provider Zero-VPS Serverless E2E Relay Client supporting:
//! - Primary binary MQTTS (`mqtts://host:8883`, MQTT 3.1.1 over TLS, QoS 0, retain=false)
//! - WebSocket-over-TLS MQTT (`wss://host:8084/mqtt`)
//! - Port-443 HTTPS/WSS firewall fallback (`https://ntfy.sh:443`)
//! - Loopback TCP MQTT (`tcp://127.0.0.1:port`) for offline deterministic CI tests.

use std::io::{Error, ErrorKind};
use std::time::{Duration, Instant};

use flx_core::outbound::BoxedStream;
use rustls::pki_types::CertificateDer;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Interval, MissedTickBehavior, timeout};

use crate::relay_pool::extract_relay_host_port;

use super::crypto::ZeroVpsCircleCrypto;
use super::mqtt_wire::{
    MqttPacket, encode_connect, encode_pingreq, encode_publish_qos0, encode_subscribe,
};
use super::serverless_ws::{
    connect_ntfy_443, read_mqtt_transport_packets, write_mqtt_transport_frame,
};
use super::tls_roots::{SocketProtectFn, connect_protected_tcp, connect_tls_boxed};
use super::ws_stream::ws_client_handshake;

#[derive(Debug, Clone)]
pub struct RelayInboundMessage {
    pub topic: String,
    pub payload: Vec<u8>,
}

pub(super) struct OutboundPublish {
    pub(super) topic: String,
    pub(super) payload: Vec<u8>,
}

/// Live handle to an active Zero-VPS serverless relay connection with background keepalive.
#[derive(Debug)]
pub struct ServerlessRelayClient {
    provider_url: String,
    connect_rtt_ms: u32,
    tx: mpsc::Sender<OutboundPublish>,
    rx: mpsc::Receiver<RelayInboundMessage>,
    task: JoinHandle<()>,
}

impl ServerlessRelayClient {
    pub(super) fn from_parts(
        provider_url: String,
        connect_rtt_ms: u32,
        tx: mpsc::Sender<OutboundPublish>,
        rx: mpsc::Receiver<RelayInboundMessage>,
        task: JoinHandle<()>,
    ) -> Self {
        Self {
            provider_url,
            connect_rtt_ms,
            tx,
            rx,
            task,
        }
    }

    pub fn provider_url(&self) -> &str {
        &self.provider_url
    }

    pub const fn connect_rtt_ms(&self) -> u32 {
        self.connect_rtt_ms
    }

    pub async fn publish(&self, topic: &str, payload: Vec<u8>) -> Result<(), Error> {
        self.tx
            .send(OutboundPublish {
                topic: topic.to_string(),
                payload,
            })
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "serverless relay writer closed"))
    }

    pub async fn recv(&mut self) -> Option<RelayInboundMessage> {
        self.rx.recv().await
    }
}

impl Drop for ServerlessRelayClient {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Connect to the first reachable healthy serverless relay from `candidates`, subscribing to `topics`.
pub async fn connect_serverless_relay_pool(
    candidates: &[String],
    topics: &[String],
    crypto: &ZeroVpsCircleCrypto,
    per_provider_timeout: Duration,
    custom_ca: Option<CertificateDer<'static>>,
    protect_fd: Option<SocketProtectFn>,
) -> Result<ServerlessRelayClient, Error> {
    let mut last_err = None;
    for url in candidates {
        match connect_single_provider(
            url,
            topics,
            crypto,
            per_provider_timeout,
            custom_ca.clone(),
            protect_fd.clone(),
        )
        .await
        {
            Ok(client) => return Ok(client),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        Error::new(
            ErrorKind::NotConnected,
            "all zero-vps serverless relay providers unreachable",
        )
    }))
}

async fn connect_single_provider(
    url: &str,
    topics: &[String],
    crypto: &ZeroVpsCircleCrypto,
    wait: Duration,
    custom_ca: Option<CertificateDer<'static>>,
    protect_fd: Option<SocketProtectFn>,
) -> Result<ServerlessRelayClient, Error> {
    let started = Instant::now();
    let (scheme, _) = url
        .split_once("://")
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "missing relay scheme"))?;
    let (host, port) = extract_relay_host_port(url)?;
    let path = extract_url_path(url);

    match scheme {
        "tcp" => {
            let stream = connect_protected_tcp(&host, port, wait, protect_fd.as_ref()).await?;
            finish_mqtt_stream(url, Box::new(stream), false, topics, started, wait).await
        }
        "mqtts" => {
            let tls = connect_tls_boxed(&host, port, wait, custom_ca, protect_fd.as_ref()).await?;
            finish_mqtt_stream(url, tls, false, topics, started, wait).await
        }
        "wss" => {
            let mut tls =
                connect_tls_boxed(&host, port, wait, custom_ca, protect_fd.as_ref()).await?;
            let host_hdr = format!("{host}:{port}");
            let ws_path = if path.is_empty() { "/mqtt" } else { &path };
            timeout(
                wait,
                ws_client_handshake(&mut tls, &host_hdr, ws_path, Some("mqtt")),
            )
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "WSS MQTT upgrade timed out"))??;
            finish_mqtt_stream(url, tls, true, topics, started, wait).await
        }
        "https" => {
            connect_ntfy_443(
                url, &host, port, topics, crypto, custom_ca, started, wait, protect_fd,
            )
            .await
        }
        other => Err(Error::new(
            ErrorKind::InvalidInput,
            format!("unsupported zero-vps serverless relay scheme '{other}'"),
        )),
    }
}

async fn finish_mqtt_stream(
    url: &str,
    mut stream: BoxedStream,
    is_ws: bool,
    topics: &[String],
    started: Instant,
    wait: Duration,
) -> Result<ServerlessRelayClient, Error> {
    let cid = random_client_id();
    let conn_pkt = encode_connect(&cid, 30)?;
    write_mqtt_transport_frame(&mut stream, is_ws, &conn_pkt).await?;
    let acks = timeout(wait, read_mqtt_transport_packets(&mut stream, is_ws))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "MQTT CONNACK timed out"))??;
    if !acks
        .iter()
        .any(|p| matches!(p, MqttPacket::ConnAck { return_code: 0 }))
    {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "MQTT CONNACK rejected",
        ));
    }
    let refs: Vec<&str> = topics.iter().map(String::as_str).collect();
    if !refs.is_empty() {
        let sub_pkt = encode_subscribe(1, &refs)?;
        write_mqtt_transport_frame(&mut stream, is_ws, &sub_pkt).await?;
        let subs = timeout(wait, read_mqtt_transport_packets(&mut stream, is_ws))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "MQTT SUBACK timed out"))??;
        if !subs.iter().any(|p| matches!(p, MqttPacket::SubAck { .. })) {
            return Err(Error::new(ErrorKind::InvalidData, "MQTT SUBACK invalid"));
        }
    }

    let rtt_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let (pub_tx, mut pub_rx) = mpsc::channel::<OutboundPublish>(256);
    let (in_tx, in_rx) = mpsc::channel::<RelayInboundMessage>(256);
    let (mut rd, mut wr) = tokio::io::split(stream);

    let task = flx_core::spawn_boxed(async move {
        let mut ping_iv: Interval = tokio::time::interval(Duration::from_secs(20));
        ping_iv.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ping_iv.tick().await;
        loop {
            tokio::select! {
                res = read_mqtt_transport_packets(&mut rd, is_ws) => {
                    match res {
                        Ok(pkts) => {
                            for pkt in pkts {
                                if let MqttPacket::Publish { topic, payload } = pkt
                                    && in_tx.send(RelayInboundMessage { topic, payload }).await.is_err()
                                {
                                    return;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                cmd = pub_rx.recv() => {
                    let Some(msg) = cmd else { break };
                    if let Ok(frame) = encode_publish_qos0(&msg.topic, &msg.payload)
                        && write_mqtt_transport_frame(&mut wr, is_ws, &frame).await.is_err()
                    {
                        break;
                    }
                }
                _ = ping_iv.tick() => {
                    if write_mqtt_transport_frame(&mut wr, is_ws, &encode_pingreq()).await.is_err() {
                        break;
                    }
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

fn extract_url_path(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return String::new();
    };
    match rest.find('/') {
        Some(idx) => rest[idx..].to_string(),
        None => String::new(),
    }
}

pub(super) fn random_client_id() -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    format!("flx-{}", crate::identity::encode_hex(&bytes))
}
