use std::time::{Duration, Instant};

use flx_i18n::ResponseEnvelope;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// JSON-RPC 2.0 request envelope over the local 0600 Unix Domain Socket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
}

/// JSON-RPC 2.0 response wrapping the two-layer `ResponseEnvelope`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    pub result: ResponseEnvelope,
}

impl RpcResponse {
    pub fn from_envelope(id: Value, envelope: ResponseEnvelope) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: envelope,
        }
    }
}

#[inline(never)]
pub(crate) fn parse_rpc_request_bytes(raw: &[u8]) -> Result<RpcRequest, String> {
    let val: Value = flx_core::parse_strict_json_bytes(raw).map_err(|e| e.to_string())?;
    let o = flx_core::JsonObj::from_value(&val, false).map_err(|e| e.to_string())?;
    let id = o
        .get("id")
        .cloned()
        .ok_or_else(|| "missing field `id`".to_string())?;
    Ok(RpcRequest {
        jsonrpc: o.req_str("jsonrpc").map_err(|e| e.to_string())?,
        id,
        method: o.req_str("method").map_err(|e| e.to_string())?,
        params: o.get("params").cloned().unwrap_or(Value::Null),
        token: o.opt_str("token").map_err(|e| e.to_string())?,
        locale: o.opt_str("locale").map_err(|e| e.to_string())?,
    })
}

/// Short-lived capability token validator with constant-time comparison.
#[derive(Clone)]
pub struct CapabilityToken {
    secret: String,
    expires_at: Instant,
}

impl std::fmt::Debug for CapabilityToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapabilityToken")
            .field("secret", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl CapabilityToken {
    pub fn generate(ttl: Duration) -> Result<Self, std::io::Error> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        let mut hex = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{b:02x}");
        }
        Ok(Self {
            secret: hex,
            expires_at: Instant::now() + ttl,
        })
    }

    pub fn from_fixed(secret: String, ttl: Duration) -> Self {
        Self {
            secret,
            expires_at: Instant::now() + ttl,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.secret
    }

    pub fn verify(&self, candidate: Option<&str>) -> bool {
        if Instant::now() > self.expires_at {
            return false;
        }
        let Some(provided) = candidate else {
            return false;
        };
        constant_time_eq(self.secret.as_bytes(), provided.as_bytes())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
