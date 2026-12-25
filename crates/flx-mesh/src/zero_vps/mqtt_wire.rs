//! Pure-safe minimal MQTT 3.1.1 wire codec (QoS 0, retain=false) for Zero-VPS Serverless Relay.
//! Runs unchanged over MQTTS (TLS port 8883), WSS `/mqtt` (WebSocket-over-TLS), or loopback TCP.

use std::io::{Error, ErrorKind};

use tokio::io::{AsyncRead, AsyncReadExt};

pub const MQTT_TYPE_CONNECT: u8 = 1;
pub const MQTT_TYPE_CONNACK: u8 = 2;
pub const MQTT_TYPE_PUBLISH: u8 = 3;
pub const MQTT_TYPE_SUBSCRIBE: u8 = 8;
pub const MQTT_TYPE_SUBACK: u8 = 9;
pub const MQTT_TYPE_PINGREQ: u8 = 12;
pub const MQTT_TYPE_PINGRESP: u8 = 13;
pub const MQTT_TYPE_DISCONNECT: u8 = 14;

/// Maximum single MQTT packet body size accepted (64 KiB).
pub const MAX_MQTT_PACKET_BYTES: usize = 65_536;

/// Decoded MQTT 3.1.1 packet relevant to Zero-VPS pub/sub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MqttPacket {
    ConnAck { return_code: u8 },
    SubAck { packet_id: u16 },
    Publish { topic: String, payload: Vec<u8> },
    PingResp,
    Connect { client_id: String },
    Subscribe { packet_id: u16, topics: Vec<String> },
    PingReq,
    Disconnect,
    Other(u8),
}

/// Encode MQTT 3.1.1 variable-byte Remaining Length (1..=4 bytes).
pub fn encode_remaining_len(mut len: usize, out: &mut Vec<u8>) -> Result<(), Error> {
    if len > 268_435_455 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "MQTT packet exceeds 256MB protocol limit",
        ));
    }
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            break;
        }
    }
    Ok(())
}

/// Encode a UTF-8 MQTT string (`[2B big-endian len][bytes]`).
fn push_mqtt_str(s: &str, out: &mut Vec<u8>) -> Result<(), Error> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "MQTT string too long"))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

/// Build an MQTT 3.1.1 `CONNECT` packet (Clean Session=1, no username/password, KeepAlive).
pub fn encode_connect(client_id: &str, keepalive_secs: u16) -> Result<Vec<u8>, Error> {
    let mut body = Vec::with_capacity(12 + client_id.len());
    push_mqtt_str("MQTT", &mut body)?;
    body.push(4); // Protocol Level 4 = MQTT 3.1.1
    body.push(0x02); // Clean Session
    body.extend_from_slice(&keepalive_secs.to_be_bytes());
    push_mqtt_str(client_id, &mut body)?;

    let mut out = Vec::with_capacity(5 + body.len());
    out.push(MQTT_TYPE_CONNECT << 4);
    encode_remaining_len(body.len(), &mut out)?;
    out.extend_from_slice(&body);
    Ok(out)
}

/// Build an MQTT 3.1.1 `SUBSCRIBE` packet for one or more topics at QoS 0.
pub fn encode_subscribe(packet_id: u16, topics: &[&str]) -> Result<Vec<u8>, Error> {
    let mut body = Vec::with_capacity(64);
    body.extend_from_slice(&packet_id.to_be_bytes());
    for topic in topics {
        push_mqtt_str(topic, &mut body)?;
        body.push(0); // QoS 0
    }
    let mut out = Vec::with_capacity(5 + body.len());
    out.push((MQTT_TYPE_SUBSCRIBE << 4) | 0x02);
    encode_remaining_len(body.len(), &mut out)?;
    out.extend_from_slice(&body);
    Ok(out)
}

/// Build an MQTT 3.1.1 `PUBLISH` packet with QoS 0, DUP=0, RETAIN=0 (ephemeral zero-retention).
pub fn encode_publish_qos0(topic: &str, payload: &[u8]) -> Result<Vec<u8>, Error> {
    if payload.len() + topic.len() + 2 > MAX_MQTT_PACKET_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "MQTT publish exceeds max frame bytes",
        ));
    }
    let mut body = Vec::with_capacity(2 + topic.len() + payload.len());
    push_mqtt_str(topic, &mut body)?;
    body.extend_from_slice(payload);

    let mut out = Vec::with_capacity(5 + body.len());
    out.push(MQTT_TYPE_PUBLISH << 4);
    encode_remaining_len(body.len(), &mut out)?;
    out.extend_from_slice(&body);
    Ok(out)
}

pub const fn encode_pingreq() -> [u8; 2] {
    [MQTT_TYPE_PINGREQ << 4, 0]
}

pub const fn encode_pingresp() -> [u8; 2] {
    [MQTT_TYPE_PINGRESP << 4, 0]
}

pub const fn encode_disconnect() -> [u8; 2] {
    [MQTT_TYPE_DISCONNECT << 4, 0]
}

pub const fn encode_connack_ok() -> [u8; 4] {
    [MQTT_TYPE_CONNACK << 4, 2, 0, 0]
}

pub fn encode_suback_ok(packet_id: u16, topic_count: usize) -> Vec<u8> {
    let rem = 2 + topic_count;
    let mut out = Vec::with_capacity(2 + rem);
    out.push(MQTT_TYPE_SUBACK << 4);
    let _ = encode_remaining_len(rem, &mut out);
    out.extend_from_slice(&packet_id.to_be_bytes());
    out.resize(out.len() + topic_count, 0);
    out
}

/// Read and decode one MQTT 3.1.1 packet from an async stream.
pub async fn read_mqtt_packet<R: AsyncRead + Unpin + Send>(
    rd: &mut R,
    max_len: usize,
) -> Result<MqttPacket, Error> {
    read_mqtt_packet_dyn(rd, max_len).await
}

#[inline(never)]
pub(crate) async fn read_mqtt_packet_dyn(
    rd: &mut (dyn AsyncRead + Unpin + Send),
    max_len: usize,
) -> Result<MqttPacket, Error> {
    let first = rd.read_u8().await?;
    let ptype = first >> 4;
    let flags = first & 0x0f;
    let rem_len = read_remaining_len(rd).await?;
    if rem_len > max_len {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("MQTT packet {rem_len} exceeds limit {max_len}"),
        ));
    }
    let mut body = vec![0u8; rem_len];
    if rem_len > 0 {
        rd.read_exact(&mut body).await?;
    }
    decode_mqtt_body(ptype, flags, &body)
}

async fn read_remaining_len(rd: &mut (dyn AsyncRead + Unpin + Send)) -> Result<usize, Error> {
    let mut mult = 1usize;
    let mut value = 0usize;
    for _ in 0..4 {
        let byte = rd.read_u8().await?;
        value += usize::from(byte & 0x7f) * mult;
        if (byte & 0x80) == 0 {
            return Ok(value);
        }
        mult *= 128;
    }
    Err(Error::new(
        ErrorKind::InvalidData,
        "malformed MQTT remaining length",
    ))
}

/// Decode an MQTT packet body given its fixed-header type and flags.
pub fn decode_mqtt_body(ptype: u8, flags: u8, body: &[u8]) -> Result<MqttPacket, Error> {
    match ptype {
        MQTT_TYPE_CONNACK => {
            if body.len() < 2 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "short CONNACK"));
            }
            Ok(MqttPacket::ConnAck {
                return_code: body[1],
            })
        }
        MQTT_TYPE_SUBACK => {
            if body.len() < 2 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "short SUBACK"));
            }
            Ok(MqttPacket::SubAck {
                packet_id: u16::from_be_bytes([body[0], body[1]]),
            })
        }
        MQTT_TYPE_PUBLISH => {
            let (topic, mut pos) = read_str_slice(body, 0)?;
            let qos = (flags >> 1) & 0x03;
            if qos > 0 {
                if pos + 2 > body.len() {
                    return Err(Error::new(ErrorKind::UnexpectedEof, "short PUBLISH pid"));
                }
                pos += 2;
            }
            Ok(MqttPacket::Publish {
                topic,
                payload: body[pos..].to_vec(),
            })
        }
        MQTT_TYPE_PINGREQ => Ok(MqttPacket::PingReq),
        MQTT_TYPE_PINGRESP => Ok(MqttPacket::PingResp),
        MQTT_TYPE_DISCONNECT => Ok(MqttPacket::Disconnect),
        MQTT_TYPE_CONNECT => {
            let (_proto, pos) = read_str_slice(body, 0)?;
            if pos + 4 > body.len() {
                return Err(Error::new(ErrorKind::UnexpectedEof, "short CONNECT"));
            }
            let (client_id, _) = read_str_slice(body, pos + 4)?;
            Ok(MqttPacket::Connect { client_id })
        }
        MQTT_TYPE_SUBSCRIBE => {
            if body.len() < 2 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "short SUBSCRIBE"));
            }
            let packet_id = u16::from_be_bytes([body[0], body[1]]);
            let mut pos = 2;
            let mut topics = Vec::new();
            while pos < body.len() {
                let (t, next) = read_str_slice(body, pos)?;
                if next >= body.len() {
                    return Err(Error::new(ErrorKind::UnexpectedEof, "missing QoS byte"));
                }
                topics.push(t);
                pos = next + 1;
            }
            Ok(MqttPacket::Subscribe { packet_id, topics })
        }
        other => Ok(MqttPacket::Other(other)),
    }
}

fn read_str_slice(body: &[u8], pos: usize) -> Result<(String, usize), Error> {
    if pos + 2 > body.len() {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "short MQTT string len",
        ));
    }
    let len = usize::from(u16::from_be_bytes([body[pos], body[pos + 1]]));
    let end = pos + 2 + len;
    if end > body.len() {
        return Err(Error::new(ErrorKind::UnexpectedEof, "short MQTT string"));
    }
    let s = std::str::from_utf8(&body[pos + 2..end])
        .map_err(|_| Error::new(ErrorKind::InvalidData, "non-UTF8 MQTT string"))?
        .to_string();
    Ok((s, end))
}
