use serde::{Deserialize, Serialize};

/// Maximum TTL allowed for `TrustLevel::UntrustedExternal` ephemeral rules or isolated proxies (5 min).
pub const MAX_UNTRUSTED_TTL_SECS: u64 = 300;

/// Five-plane ecosystem origin (`ori · emo · flx · mgo · sen`) plus direct `user` actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientPlane {
    Ori,
    Emo,
    Flx,
    Mgo,
    Sen,
    #[default]
    User,
}

impl ClientPlane {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ori => "ori",
            Self::Emo => "emo",
            Self::Flx => "flx",
            Self::Mgo => "mgo",
            Self::Sen => "sen",
            Self::User => "user",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ori" => Some(Self::Ori),
            "emo" => Some(Self::Emo),
            "flx" => Some(Self::Flx),
            "mgo" => Some(Self::Mgo),
            "sen" => Some(Self::Sen),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

/// Isomorphic QoS class shared across the five-plane ecosystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QosClass {
    Signaling,
    RealtimeAv,
    SpatialSensor,
    ControlTunnel,
    DatabaseLongLived,
    ObjectStream,
    Bulk,
}

impl QosClass {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Signaling => "signaling",
            Self::RealtimeAv => "realtime_av",
            Self::SpatialSensor => "spatial_sensor",
            Self::ControlTunnel => "control_tunnel",
            Self::DatabaseLongLived => "database_long_lived",
            Self::ObjectStream => "object_stream",
            Self::Bulk => "bulk",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "Signaling" => return Some(Self::Signaling),
            "RealtimeAv" => return Some(Self::RealtimeAv),
            "SpatialSensor" => return Some(Self::SpatialSensor),
            "ControlTunnel" | "Interactive" => return Some(Self::ControlTunnel),
            "DatabaseLongLived" => return Some(Self::DatabaseLongLived),
            "ObjectStream" => return Some(Self::ObjectStream),
            "Bulk" => return Some(Self::Bulk),
            _ => {}
        }
        match raw.trim().to_ascii_lowercase().as_str() {
            "signaling" => Some(Self::Signaling),
            "realtime_av" | "realtime-av" => Some(Self::RealtimeAv),
            "spatial_sensor" | "spatial-sensor" => Some(Self::SpatialSensor),
            "control_tunnel" | "control-tunnel" | "interactive" => Some(Self::ControlTunnel),
            "database_long_lived" | "database-long-lived" => Some(Self::DatabaseLongLived),
            "object_stream" | "object-stream" => Some(Self::ObjectStream),
            "bulk" => Some(Self::Bulk),
            _ => None,
        }
    }

    /// Returns `true` for long-lived low-jitter keepalive-priority flows (DB/Redis/SSH/SFTP).
    pub const fn is_low_jitter_keepalive(self) -> bool {
        matches!(self, Self::DatabaseLongLived)
    }

    /// Returns `true` for high-throughput streaming object transfers (OSS/SFTP chunks).
    pub const fn is_high_throughput_object(self) -> bool {
        matches!(self, Self::ObjectStream)
    }
}

/// Trust boundary tag enforcing taint isolation for untrusted external callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustLevel {
    #[default]
    TrustedUser,
    UntrustedExternal,
}

impl TrustLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TrustedUser => "trusted_user",
            Self::UntrustedExternal => "untrusted_external",
        }
    }

    pub const fn is_untrusted(self) -> bool {
        matches!(self, Self::UntrustedExternal)
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "trusted_user" | "trusted-user" | "trusted" => Some(Self::TrustedUser),
            "untrusted_external" | "untrusted-external" | "untrusted" => {
                Some(Self::UntrustedExternal)
            }
            _ => None,
        }
    }
}

/// Optional five-plane metadata attached to control-plane mutations, queries, and audit records.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlaneContext {
    #[serde(default)]
    pub client_plane: ClientPlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default)]
    pub trust: TrustLevel,
}

impl PlaneContext {
    pub fn new(client_plane: ClientPlane, qos_class: Option<QosClass>, trust: TrustLevel) -> Self {
        Self {
            client_plane,
            qos_class,
            trust,
        }
    }
}
