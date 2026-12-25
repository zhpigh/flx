//! Minimal in-process loopback MQTT 3.1.1 QoS-0 broker for deterministic offline CI tests
//! and zero-plaintext-leakage wire inspection (0 `unsafe`).

use std::io::Error;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::mqtt_wire::{
    MAX_MQTT_PACKET_BYTES, MqttPacket, encode_connack_ok, encode_pingresp, encode_publish_qos0,
    encode_suback_ok, read_mqtt_packet,
};

#[derive(Debug, Clone)]
pub struct ObservedBrokerPublish {
    pub topic: String,
    pub payload: Vec<u8>,
}

struct BrokerClient {
    id: u64,
    topics: Vec<String>,
    tx: mpsc::Sender<Vec<u8>>,
}

#[derive(Default)]
struct BrokerState {
    next_id: u64,
    clients: Vec<BrokerClient>,
    observed: Vec<ObservedBrokerPublish>,
}

/// Pure-safe in-process loopback MQTT 3.1.1 broker for offline E2E tests.
#[derive(Debug)]
pub struct LocalMqttTestBroker {
    pub addr: SocketAddr,
    state: Arc<Mutex<BrokerState>>,
    task: JoinHandle<()>,
}

impl std::fmt::Debug for BrokerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrokerState")
            .field("clients", &self.clients.len())
            .field("observed", &self.observed.len())
            .finish()
    }
}

impl LocalMqttTestBroker {
    /// Start an ephemeral loopback MQTT 3.1.1 broker on `127.0.0.1:0`.
    pub async fn start() -> Result<Self, Error> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let state = Arc::new(Mutex::new(BrokerState::default()));
        let state_bg = Arc::clone(&state);
        let task = flx_core::spawn_boxed(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let st = Arc::clone(&state_bg);
                flx_core::spawn_boxed(handle_broker_client(stream, st));
            }
        });
        Ok(Self { addr, state, task })
    }

    pub fn url(&self) -> String {
        format!("tcp://{}", self.addr)
    }

    /// Snapshot every raw `(topic, payload)` ever seen by the broker (for zero-plaintext assertions).
    pub fn observed_publishes(&self) -> Vec<ObservedBrokerPublish> {
        self.state
            .lock()
            .map(|g| g.observed.clone())
            .unwrap_or_default()
    }
}

impl Drop for LocalMqttTestBroker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_broker_client(stream: TcpStream, state: Arc<Mutex<BrokerState>>) {
    let _ = stream.set_nodelay(true);
    let (mut rd, mut wr) = tokio::io::split(stream);
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(256);
    let client_id = {
        let Ok(mut g) = state.lock() else {
            return;
        };
        g.next_id += 1;
        let id = g.next_id;
        g.clients.push(BrokerClient {
            id,
            topics: Vec::new(),
            tx,
        });
        id
    };

    let writer_task = flx_core::spawn_boxed(async move {
        while let Some(frame) = rx.recv().await {
            if wr.write_all(&frame).await.is_err() {
                break;
            }
        }
    });

    while let Ok(pkt) = read_mqtt_packet(&mut rd, MAX_MQTT_PACKET_BYTES).await {
        match pkt {
            MqttPacket::Connect { .. } => {
                send_to_client(&state, client_id, encode_connack_ok().to_vec());
            }
            MqttPacket::Subscribe { packet_id, topics } => {
                let count = topics.len();
                if let Ok(mut g) = state.lock()
                    && let Some(c) = g.clients.iter_mut().find(|c| c.id == client_id)
                {
                    for t in topics {
                        if !c.topics.contains(&t) {
                            c.topics.push(t);
                        }
                    }
                }
                send_to_client(&state, client_id, encode_suback_ok(packet_id, count));
            }
            MqttPacket::Publish { topic, payload } => {
                let Ok(frame) = encode_publish_qos0(&topic, &payload) else {
                    continue;
                };
                let targets: Vec<mpsc::Sender<Vec<u8>>> = if let Ok(mut g) = state.lock() {
                    if g.observed.len() < 1024 {
                        g.observed.push(ObservedBrokerPublish {
                            topic: topic.clone(),
                            payload,
                        });
                    }
                    g.clients
                        .iter()
                        .filter(|c| c.id != client_id && c.topics.iter().any(|t| t == &topic))
                        .map(|c| c.tx.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                for dst in targets {
                    let _ = dst.try_send(frame.clone());
                }
            }
            MqttPacket::PingReq => {
                send_to_client(&state, client_id, encode_pingresp().to_vec());
            }
            MqttPacket::Disconnect => break,
            _ => {}
        }
    }

    if let Ok(mut g) = state.lock() {
        g.clients.retain(|c| c.id != client_id);
    }
    writer_task.abort();
}

fn send_to_client(state: &Arc<Mutex<BrokerState>>, id: u64, frame: Vec<u8>) {
    let tx = state
        .lock()
        .ok()
        .and_then(|g| g.clients.iter().find(|c| c.id == id).map(|c| c.tx.clone()));
    if let Some(t) = tx {
        let _ = t.try_send(frame);
    }
}
