//! Per-device Mesh metadata & Stealth Mode (`shields_up`) patch model for `mesh.device_update`.

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::net::IpAddr;

use flx_core::routing::trie::IpCidr;
use serde::{Deserialize, Serialize};

pub const MAX_DEVICE_NAME_LEN: usize = 64;
pub const MAX_DEVICE_SUBNET_CIDRS: usize = 32;

/// Authoritative Mesh device settings for self or a paired peer device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshDeviceProfile {
    pub id: String,
    pub is_self: bool,
    pub name: String,
    pub circles: Vec<String>,
    pub lan_ips: BTreeMap<String, String>,
    pub allow_exit_node: bool,
    pub share_local_subnet: bool,
    pub subnet_cidrs: Vec<String>,
    pub shields_up: bool,
}

impl MeshDeviceProfile {
    pub fn new_self(local_node_id: &str, default_vip: IpAddr) -> Self {
        let mut lan_ips = BTreeMap::new();
        lan_ips.insert(
            crate::circle::PERSONAL_CIRCLE_ID.to_string(),
            default_vip.to_string(),
        );
        Self {
            id: local_node_id.to_string(),
            is_self: true,
            name: local_node_id.to_string(),
            circles: vec![crate::circle::PERSONAL_CIRCLE_ID.to_string()],
            lan_ips,
            allow_exit_node: false,
            share_local_subnet: false,
            subnet_cidrs: Vec::new(),
            shields_up: false,
        }
    }

    pub fn new_peer(peer_id: &str, display_name: &str) -> Self {
        Self {
            id: peer_id.to_string(),
            is_self: false,
            name: display_name.to_string(),
            circles: vec![crate::circle::PERSONAL_CIRCLE_ID.to_string()],
            lan_ips: BTreeMap::new(),
            allow_exit_node: false,
            share_local_subnet: false,
            subnet_cidrs: Vec::new(),
            shields_up: false,
        }
    }

    /// Apply a validated partial update to this device profile.
    pub fn apply_patch(&mut self, patch: MeshDevicePatch) -> Result<(), Error> {
        if let Some(raw_name) = patch.name {
            let trimmed = raw_name.trim();
            if trimmed.is_empty()
                || trimmed.len() > MAX_DEVICE_NAME_LEN
                || trimmed.chars().any(char::is_control)
            {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "device name must be 1..=64 printable characters",
                ));
            }
            self.name = trimmed.to_string();
        }
        if let Some(circles) = patch.circles {
            let mut clean = Vec::with_capacity(circles.len());
            for c in circles {
                let t = c.trim();
                if !flx_core::is_valid_identifier_slug(t) {
                    return Err(Error::new(
                        ErrorKind::InvalidInput,
                        format!("invalid circle id '{t}'"),
                    ));
                }
                if !clean.iter().any(|x| x == t) {
                    clean.push(t.to_string());
                }
            }
            self.circles = clean;
        }
        if let Some(lan_ips) = patch.lan_ips {
            let mut validated = BTreeMap::new();
            for (cid, ip_str) in lan_ips {
                let cid_t = cid.trim();
                if !flx_core::is_valid_identifier_slug(cid_t) {
                    return Err(Error::new(
                        ErrorKind::InvalidInput,
                        format!("invalid lan_ips circle key '{cid_t}'"),
                    ));
                }
                let parsed: IpAddr = ip_str.trim().parse().map_err(|_| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        format!("invalid IP address '{ip_str}' for circle '{cid_t}'"),
                    )
                })?;
                validated.insert(cid_t.to_string(), parsed.to_string());
            }
            self.lan_ips = validated;
        }
        if let Some(allow_exit) = patch.allow_exit_node {
            self.allow_exit_node = allow_exit;
        }
        if let Some(share_subnet) = patch.share_local_subnet {
            self.share_local_subnet = share_subnet;
        }
        if let Some(cidrs) = patch.subnet_cidrs {
            if cidrs.len() > MAX_DEVICE_SUBNET_CIDRS {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "too many subnet_cidrs (max 32)",
                ));
            }
            let mut normalized = Vec::with_capacity(cidrs.len());
            for raw in cidrs {
                let t = raw.trim();
                if t.is_empty() {
                    continue;
                }
                if IpCidr::parse(t).is_none() {
                    return Err(Error::new(
                        ErrorKind::InvalidInput,
                        format!("invalid subnet CIDR '{t}'"),
                    ));
                }
                if !normalized.iter().any(|x| x == t) {
                    normalized.push(t.to_string());
                }
            }
            self.subnet_cidrs = normalized;
        }
        if let Some(shields) = patch.shields_up {
            if !self.is_self && shields {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "shields_up stealth mode can only be configured on the local self device",
                ));
            }
            self.shields_up = shields;
        }
        Ok(())
    }
}

/// Partial update payload accepted by `mesh.device_update`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshDevicePatch {
    pub name: Option<String>,
    pub circles: Option<Vec<String>>,
    pub lan_ips: Option<BTreeMap<String, String>>,
    pub allow_exit_node: Option<bool>,
    pub share_local_subnet: Option<bool>,
    pub subnet_cidrs: Option<Vec<String>>,
    pub shields_up: Option<bool>,
}
