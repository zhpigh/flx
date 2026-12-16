//! Compact, RSI #19-hardened hand-written `Deserialize` implementations for `RuleExpr`
//! and `UserRuleCondition`.
//!
//! Eliminates `serde::private::de::content::ContentDeserializer` monomorphization bloat
//! while strictly rejecting duplicate keys at every nesting depth (including out-of-order
//! `"value"`-before-`"type"` payloads).

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::routing::RuleExpr;
use crate::routing::rules_store::UserRuleCondition;

const MAX_NESTING_DEPTH: usize = 64;

/// Strictly duplicate-key-rejecting buffered JSON value used ONLY when `"value"` arrives
/// before `"type"` in an adjacently tagged `RuleExpr` object.
enum StrictVal {
    Null,
    Bool(bool),
    U64(u64),
    I64(i64),
    Str(String),
    Seq(Vec<StrictVal>),
    Map(Vec<(String, StrictVal)>),
}

impl<'de> Deserialize<'de> for StrictVal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StrictVisitor;
        impl<'de> Visitor<'de> for StrictVisitor {
            type Value = StrictVal;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON value without duplicate keys")
            }
            fn visit_unit<E: de::Error>(self) -> Result<StrictVal, E> {
                Ok(StrictVal::Null)
            }
            fn visit_none<E: de::Error>(self) -> Result<StrictVal, E> {
                Ok(StrictVal::Null)
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<StrictVal, E> {
                Ok(StrictVal::Bool(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<StrictVal, E> {
                Ok(StrictVal::U64(v))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<StrictVal, E> {
                Ok(StrictVal::I64(v))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<StrictVal, E> {
                Ok(StrictVal::Str(v.to_owned()))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<StrictVal, E> {
                Ok(StrictVal::Str(v))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<StrictVal, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element()? {
                    out.push(item);
                }
                Ok(StrictVal::Seq(out))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<StrictVal, A::Error> {
                let mut seen = BTreeSet::new();
                let mut out = Vec::new();
                while let Some(k) = map.next_key::<String>()? {
                    if !seen.insert(k.clone()) {
                        return Err(de::Error::custom(format!("duplicate field `{k}`")));
                    }
                    let v = map.next_value()?;
                    out.push((k, v));
                }
                Ok(StrictVal::Map(out))
            }
        }
        deserializer.deserialize_any(StrictVisitor)
    }
}

impl StrictVal {
    fn into_string<E: de::Error>(self) -> Result<String, E> {
        match self {
            Self::Str(s) => Ok(s),
            _ => Err(de::Error::custom("expected string")),
        }
    }

    fn into_bool<E: de::Error>(self) -> Result<bool, E> {
        match self {
            Self::Bool(b) => Ok(b),
            _ => Err(de::Error::custom("expected boolean")),
        }
    }

    fn into_opt_u16<E: de::Error>(self) -> Result<Option<u16>, E> {
        match self {
            Self::Null => Ok(None),
            Self::U64(n) => u16::try_from(n)
                .map(Some)
                .map_err(|_| de::Error::custom("port out of u16 range")),
            Self::I64(n) => u16::try_from(n)
                .map(Some)
                .map_err(|_| de::Error::custom("port out of u16 range")),
            _ => Err(de::Error::custom("expected optional u16")),
        }
    }

    fn into_opt_string<E: de::Error>(self) -> Result<Option<String>, E> {
        match self {
            Self::Null => Ok(None),
            Self::Str(s) => Ok(Some(s)),
            _ => Err(de::Error::custom("expected optional string")),
        }
    }

    fn into_rule_expr<E: de::Error>(self, depth: usize) -> Result<RuleExpr, E> {
        if depth > MAX_NESTING_DEPTH {
            return Err(de::Error::custom("rule expression nesting depth exceeded"));
        }
        let Self::Map(entries) = self else {
            return Err(de::Error::custom("expected RuleExpr object"));
        };
        let mut tag: Option<String> = None;
        let mut val: Option<StrictVal> = None;
        for (k, v) in entries {
            match k.as_str() {
                "type" => tag = Some(v.into_string()?),
                "value" => val = Some(v),
                _ => {}
            }
        }
        let tag = tag.ok_or_else(|| de::Error::missing_field("type"))?;
        if tag == "match_all" {
            return Ok(RuleExpr::MatchAll);
        }
        let val = val.ok_or_else(|| de::Error::missing_field("value"))?;
        decode_rule_expr_from_val(&tag, val, depth)
    }
}

fn decode_rule_expr_from_val<E: de::Error>(
    tag: &str,
    val: StrictVal,
    depth: usize,
) -> Result<RuleExpr, E> {
    if depth > MAX_NESTING_DEPTH {
        return Err(de::Error::custom("rule expression nesting depth exceeded"));
    }
    match tag {
        "domain_exact" => Ok(RuleExpr::DomainExact(val.into_string()?)),
        "domain_suffix" => Ok(RuleExpr::DomainSuffix(val.into_string()?)),
        "domain_keyword" => Ok(RuleExpr::DomainKeyword(val.into_string()?)),
        "ip_cidr" => Ok(RuleExpr::IpCidr(val.into_string()?)),
        "geo_ip" => Ok(RuleExpr::GeoIp(val.into_string()?)),
        "geo_site" => Ok(RuleExpr::GeoSite(val.into_string()?)),
        "dst_port" => {
            Ok(RuleExpr::DstPort(val.into_opt_u16()?.ok_or_else(|| {
                de::Error::custom("expected u16 for dst_port")
            })?))
        }
        "match_all" => Ok(RuleExpr::MatchAll),
        "service_pack" => Ok(RuleExpr::ServicePack(val.into_string()?)),
        "app_process" => {
            let StrictVal::Map(entries) = val else {
                return Err(de::Error::custom("expected object for app_process"));
            };
            let mut name_or_bundle = None;
            let mut include_children = None;
            for (k, v) in entries {
                match k.as_str() {
                    "name_or_bundle" => name_or_bundle = Some(v.into_string()?),
                    "include_children" => include_children = Some(v.into_bool()?),
                    _ => {}
                }
            }
            Ok(RuleExpr::AppProcess {
                name_or_bundle: name_or_bundle
                    .ok_or_else(|| de::Error::missing_field("name_or_bundle"))?,
                include_children: include_children.unwrap_or(true),
            })
        }
        "api_endpoint" => {
            let StrictVal::Map(entries) = val else {
                return Err(de::Error::custom("expected object for api_endpoint"));
            };
            let mut host = None;
            let mut port = None;
            let mut path_prefix = None;
            for (k, v) in entries {
                match k.as_str() {
                    "host" => host = Some(v.into_string()?),
                    "port" => port = v.into_opt_u16()?,
                    "path_prefix" => path_prefix = v.into_opt_string()?,
                    _ => {}
                }
            }
            Ok(RuleExpr::ApiEndpoint {
                host: host.ok_or_else(|| de::Error::missing_field("host"))?,
                port,
                path_prefix,
            })
        }
        "process_and_target" => {
            let StrictVal::Map(entries) = val else {
                return Err(de::Error::custom("expected object for process_and_target"));
            };
            let mut process = None;
            let mut target_host = None;
            for (k, v) in entries {
                match k.as_str() {
                    "process" => process = Some(v.into_string()?),
                    "target_host" => target_host = Some(v.into_string()?),
                    _ => {}
                }
            }
            Ok(RuleExpr::ProcessAndTarget {
                process: process.ok_or_else(|| de::Error::missing_field("process"))?,
                target_host: target_host.ok_or_else(|| de::Error::missing_field("target_host"))?,
            })
        }
        "and" => {
            let StrictVal::Seq(items) = val else {
                return Err(de::Error::custom("expected array for and"));
            };
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(item.into_rule_expr(depth + 1)?);
            }
            Ok(RuleExpr::And(out))
        }
        "or" => {
            let StrictVal::Seq(items) = val else {
                return Err(de::Error::custom("expected array for or"));
            };
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(item.into_rule_expr(depth + 1)?);
            }
            Ok(RuleExpr::Or(out))
        }
        "not" => Ok(RuleExpr::Not(Box::new(val.into_rule_expr(depth + 1)?))),
        other => Err(de::Error::custom(format!(
            "unknown RuleExpr type `{other}`"
        ))),
    }
}

impl<'de> Deserialize<'de> for RuleExpr {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RuleExprVisitor;
        impl<'de> Visitor<'de> for RuleExprVisitor {
            type Value = RuleExpr;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("tagged RuleExpr object with `type` and `value`")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<RuleExpr, A::Error> {
                let mut seen = BTreeSet::new();
                let mut tag: Option<String> = None;
                let mut direct: Option<RuleExpr> = None;
                let mut buffered: Option<StrictVal> = None;

                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(de::Error::custom(format!("duplicate field `{key}`")));
                    }
                    match key.as_str() {
                        "type" => tag = Some(map.next_value()?),
                        "value" => {
                            if let Some(ref t) = tag {
                                direct = Some(match t.as_str() {
                                    "domain_exact" => RuleExpr::DomainExact(map.next_value()?),
                                    "domain_suffix" => RuleExpr::DomainSuffix(map.next_value()?),
                                    "domain_keyword" => RuleExpr::DomainKeyword(map.next_value()?),
                                    "ip_cidr" => RuleExpr::IpCidr(map.next_value()?),
                                    "geo_ip" => RuleExpr::GeoIp(map.next_value()?),
                                    "geo_site" => RuleExpr::GeoSite(map.next_value()?),
                                    "dst_port" => RuleExpr::DstPort(map.next_value()?),
                                    "service_pack" => RuleExpr::ServicePack(map.next_value()?),
                                    "and" => RuleExpr::And(map.next_value()?),
                                    "or" => RuleExpr::Or(map.next_value()?),
                                    "not" => RuleExpr::Not(map.next_value()?),
                                    other => {
                                        let v: StrictVal = map.next_value()?;
                                        decode_rule_expr_from_val(other, v, 0)?
                                    }
                                });
                            } else {
                                buffered = Some(map.next_value()?);
                            }
                        }
                        _ => {
                            let _: StrictVal = map.next_value()?;
                        }
                    }
                }
                if let Some(expr) = direct {
                    return Ok(expr);
                }
                let tag = tag.ok_or_else(|| de::Error::missing_field("type"))?;
                if tag == "match_all" {
                    return Ok(RuleExpr::MatchAll);
                }
                let val = buffered.ok_or_else(|| de::Error::missing_field("value"))?;
                decode_rule_expr_from_val(&tag, val, 0)
            }
        }
        deserializer.deserialize_map(RuleExprVisitor)
    }
}

impl<'de> Deserialize<'de> for UserRuleCondition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CondVisitor;
        impl<'de> Visitor<'de> for CondVisitor {
            type Value = UserRuleCondition;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("internally tagged UserRuleCondition object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<UserRuleCondition, A::Error> {
                let mut seen = BTreeSet::new();
                let mut tag: Option<String> = None;
                let mut id: Option<String> = None;
                let mut name_or_bundle: Option<String> = None;
                let mut include_children: Option<bool> = None;
                let mut domain: Option<String> = None;
                let mut cidr: Option<String> = None;
                let mut host: Option<String> = None;
                let mut port: Option<u16> = None;
                let mut path_prefix: Option<String> = None;
                let mut process: Option<String> = None;
                let mut target_host: Option<String> = None;

                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(de::Error::custom(format!("duplicate field `{key}`")));
                    }
                    match key.as_str() {
                        "type" => tag = Some(map.next_value()?),
                        "id" => id = Some(map.next_value()?),
                        "name_or_bundle" => name_or_bundle = Some(map.next_value()?),
                        "include_children" => include_children = Some(map.next_value()?),
                        "domain" => domain = Some(map.next_value()?),
                        "cidr" => cidr = Some(map.next_value()?),
                        "host" => host = Some(map.next_value()?),
                        "port" => port = map.next_value()?,
                        "path_prefix" => path_prefix = map.next_value()?,
                        "process" => process = Some(map.next_value()?),
                        "target_host" => target_host = Some(map.next_value()?),
                        _ => {
                            let _: StrictVal = map.next_value()?;
                        }
                    }
                }
                let tag = tag.ok_or_else(|| de::Error::missing_field("type"))?;
                match tag.as_str() {
                    "service_pack" => Ok(UserRuleCondition::ServicePack {
                        id: id.ok_or_else(|| de::Error::missing_field("id"))?,
                    }),
                    "app_process" => Ok(UserRuleCondition::AppProcess {
                        name_or_bundle: name_or_bundle
                            .ok_or_else(|| de::Error::missing_field("name_or_bundle"))?,
                        include_children: include_children.unwrap_or(true),
                    }),
                    "domain_suffix" => Ok(UserRuleCondition::DomainSuffix {
                        domain: domain.ok_or_else(|| de::Error::missing_field("domain"))?,
                    }),
                    "ip_cidr" => Ok(UserRuleCondition::IpCidr {
                        cidr: cidr.ok_or_else(|| de::Error::missing_field("cidr"))?,
                    }),
                    "api_endpoint" => Ok(UserRuleCondition::ApiEndpoint {
                        host: host.ok_or_else(|| de::Error::missing_field("host"))?,
                        port,
                        path_prefix,
                    }),
                    "process_and_target" => Ok(UserRuleCondition::ProcessAndTarget {
                        process: process.ok_or_else(|| de::Error::missing_field("process"))?,
                        target_host: target_host
                            .ok_or_else(|| de::Error::missing_field("target_host"))?,
                    }),
                    other => Err(de::Error::custom(format!(
                        "unknown UserRuleCondition type `{other}`"
                    ))),
                }
            }
        }
        deserializer.deserialize_map(CondVisitor)
    }
}
