//! AmneziaWG obfuscation parameter struct (`Jc`, `Jmin`, `Jmax`, `S1`, `S2`, `H1`–`H4`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::ConfigError;

/// AmneziaWG obfuscation parameters parsed from `[Interface]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WgAmneziaOpts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jc: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jmin: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jmax: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s1: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s2: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h1: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h2: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h3: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h4: Option<u32>,
}

impl WgAmneziaOpts {
    pub fn is_empty(&self) -> bool {
        [self.jc, self.jmin, self.jmax, self.s1, self.s2]
            .iter()
            .all(Option::is_none)
            && [self.h1, self.h2, self.h3, self.h4]
                .iter()
                .all(Option::is_none)
    }

    pub(crate) fn parse_field(&mut self, key: &str, val: &str) -> Result<bool, ConfigError> {
        match key {
            "jc" => self.jc = Some(parse_u16("Jc", val)?),
            "jmin" => self.jmin = Some(parse_u16("Jmin", val)?),
            "jmax" => self.jmax = Some(parse_u16("Jmax", val)?),
            "s1" => self.s1 = Some(parse_u16("S1", val)?),
            "s2" => self.s2 = Some(parse_u16("S2", val)?),
            "h1" => self.h1 = Some(parse_u32("H1", val)?),
            "h2" => self.h2 = Some(parse_u32("H2", val)?),
            "h3" => self.h3 = Some(parse_u32("H3", val)?),
            "h4" => self.h4 = Some(parse_u32("H4", val)?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn write_into_transport_opts(&self, opts: &mut BTreeMap<String, String>) {
        for (k, v) in [
            ("jc", self.jc.map(u32::from)),
            ("jmin", self.jmin.map(u32::from)),
            ("jmax", self.jmax.map(u32::from)),
            ("s1", self.s1.map(u32::from)),
            ("s2", self.s2.map(u32::from)),
            ("h1", self.h1),
            ("h2", self.h2),
            ("h3", self.h3),
            ("h4", self.h4),
        ] {
            if let Some(val) = v {
                opts.insert(k.to_string(), val.to_string());
            }
        }
    }
}

fn parse_u16(name: &str, val: &str) -> Result<u16, ConfigError> {
    val.parse::<u16>()
        .map_err(|_| ConfigError::ParseError(format!("invalid AmneziaWG {name}: {val}")))
}

fn parse_u32(name: &str, val: &str) -> Result<u32, ConfigError> {
    val.parse::<u32>()
        .map_err(|_| ConfigError::ParseError(format!("invalid AmneziaWG {name}: {val}")))
}
