//! Authoritative `sovereign.dual-iceberg.v1` `ConfigSchema` for `flx`.
//!
//! Compact static specification table:
//! - 20 core `flx` settings: 4 `L1` (20% high-frequency UI controls) + 16 `L3` (80% deep config).
//! - 0 `restart_required` items (`0% < 1%` gate).

#[path = "schema_l3.rs"]
mod l3;

use serde_json::Value;
use sovereign_config_core::{
    AppId, ApplyMode, CapabilityKind, CapabilitySpec, ConfigSchema, IcebergTier, RiskLevel,
    ValueType,
};

use crate::iceberg::{KEY_EXIT_OUTBOUND, KEY_LANGUAGE, KEY_MODE, KEY_THEME};

#[derive(Clone, Copy)]
pub(super) enum Def {
    B(bool),
    I(i64),
    S(&'static str),
}

impl Def {
    fn to_json(self) -> Value {
        match self {
            Self::B(b) => Value::Bool(b),
            Self::I(n) => Value::from(n),
            Self::S(s) => Value::String(s.to_string()),
        }
    }
}

pub(super) struct Row(
    pub(super) &'static str,       // key
    pub(super) &'static str,       // alias
    pub(super) &'static str,       // domain
    pub(super) IcebergTier,        // tier
    pub(super) ValueType,          // value_type
    pub(super) &'static str,       // enum_csv
    pub(super) Option<(f64, f64)>, // bounds
    pub(super) Def,                // default
    pub(super) &'static str,       // rationale
    pub(super) ApplyMode,          // apply_mode
    pub(super) RiskLevel,          // risk_level
    pub(super) u32,                // confirm_window_sec
    pub(super) &'static str,       // keywords_csv
);

use ApplyMode::Instant;
use IcebergTier::L1;
use RiskLevel::{R0, R1, R2};
use ValueType::{Enum, String as VStr};

const L1_ROWS: &[Row] = &[
    Row(
        KEY_LANGUAGE,
        "language",
        "general",
        L1,
        Enum,
        "system,zh-CN,zh-TW,en,ja,ko",
        None,
        Def::S("system"),
        "默认跟随本机系统语言，仅独立作用于 flx，不自动联动其他软件",
        Instant,
        R0,
        0,
        "language,locale,语言,中文,英文,yy,i18n",
    ),
    Row(
        KEY_THEME,
        "theme",
        "general",
        L1,
        Enum,
        "system,light,dark,midnight,warm-paper,high-contrast",
        None,
        Def::S("system"),
        "默认跟随系统外观自动切换浅色或深色，仅独立作用于 flx",
        Instant,
        R0,
        0,
        "theme,appearance,dark,light,主题,外观,深色,浅色,zt",
    ),
    Row(
        KEY_MODE,
        "mode",
        "routing",
        L1,
        Enum,
        "rule,global,direct",
        None,
        Def::S("rule"),
        "默认规则分流兼顾国内直连速度与海外稳定访问，无需手动切全局",
        Instant,
        R1,
        0,
        "mode,routing,rule,global,direct,模式,分流,全局,直连,ms",
    ),
    Row(
        KEY_EXIT_OUTBOUND,
        "exit_outbound",
        "routing",
        L1,
        VStr,
        "",
        None,
        Def::S("auto"),
        "默认由自适应优选自动选择低延迟健康出口，切换出口附带 15 秒防失联保险",
        Instant,
        R2,
        15,
        "exit_outbound,outbound,node,proxy,出口,节点,代理出口,ck",
    ),
];

fn all_rows() -> impl Iterator<Item = &'static Row> {
    L1_ROWS.iter().chain(l3::L3_ROWS.iter())
}

fn split_csv(csv: &str) -> Vec<String> {
    if csv.is_empty() {
        Vec::new()
    } else {
        csv.split(',').map(str::to_string).collect()
    }
}

/// Resolves a trimmed short alias or canonical dotted key into its canonical key string.
#[inline(never)]
pub fn resolve_flx_key(raw: &str) -> &str {
    let trimmed = raw.trim();
    for r in all_rows() {
        if r.0 == trimmed || r.1 == trimmed {
            return r.0;
        }
    }
    trimmed
}

/// Builds the authoritative `sovereign.dual-iceberg.v1` [`ConfigSchema`] for `AppId::Flx`.
#[inline(never)]
pub fn flx_config_schema() -> ConfigSchema {
    let mut specs = Vec::with_capacity(L1_ROWS.len() + l3::L3_ROWS.len());
    for r in all_rows() {
        specs.push(CapabilitySpec {
            key: r.0.to_string(),
            domain: r.2.to_string(),
            kind: CapabilityKind::Config,
            tier: r.3,
            value_type: r.4,
            enum_values: split_csv(r.5),
            min: r.6.map(|(lo, _)| lo),
            max: r.6.map(|(_, hi)| hi),
            default: r.7.to_json(),
            default_rationale: r.8.to_string(),
            apply_mode: r.9,
            restart_reason: None,
            risk_level: r.10,
            confirm_window_sec: r.11,
            label_key: format!("flx.cfg.{}.label", r.0),
            desc_key: format!("flx.cfg.{}.desc", r.0),
            keywords: split_csv(r.12),
            sensitive: false,
        });
    }
    ConfigSchema::new(AppId::Flx, specs)
}
