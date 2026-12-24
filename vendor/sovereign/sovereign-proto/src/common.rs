use serde::{Deserialize, Serialize};

/// Trust boundary / transport origin of a protocol envelope.
///
/// Only [`MessageOrigin::LocalHardware`] is ever permitted to carry local user
/// confirmations (`SafetyConfirmLocal` or `ApprovalDecision::Approved`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageOrigin {
    /// Direct physical local hardware input (keyboard/mouse/biometric/hotkey).
    LocalHardware,
    /// Local Unix Domain Socket IPC from another local plane on this host.
    LocalUds,
    /// Any network / remote peer transport.
    RemotePeer,
}

impl MessageOrigin {
    /// Returns `true` iff this origin is trusted for human local confirmation.
    pub const fn allows_local_confirm(&self) -> bool {
        matches!(self, Self::LocalHardware)
    }

    /// Returns `true` iff this origin crosses a remote transport boundary.
    pub const fn is_remote(&self) -> bool {
        matches!(self, Self::RemotePeer)
    }
}

/// Logical planes in the personal sovereign ecosystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaneId {
    Ori,
    Emo,
    Flx,
    Mgo,
    Sen,
    Jvs,
}

impl PlaneId {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Ori => "ori",
            Self::Emo => "emo",
            Self::Flx => "flx",
            Self::Mgo => "mgo",
            Self::Sen => "sen",
            Self::Jvs => "jvs",
        }
    }
}

impl std::fmt::Display for PlaneId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
