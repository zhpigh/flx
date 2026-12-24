//! Built-in zero-regex Service Pack registry (single source of truth).
//!
//! Each service pack compiles into an O(labels) `DomainSuffixTrie` (plus optional IP CIDR list)
//! so users can route whole services (`gemini`, `openai`, `claude`, `tiktok`, `netflix`, `youtube`,
//! `github`, `china_direct`, `sensitive_direct`) without writing brittle regular expressions.

use serde::Serialize;

use crate::routing::trie::{DomainSuffixTrie, IpCidr};

/// Static definition of a built-in zero-regex service pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServicePackDef {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: &'static str,
    pub recommended_target: &'static str,
    pub domains: &'static [&'static str],
    pub cidrs: &'static [&'static str],
}

/// Read-only wire summary of a service pack returned by `rules.list` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServicePackSummary {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub recommended_target: String,
    pub domain_count: usize,
    pub cidr_count: usize,
    pub sample_domains: Vec<String>,
}

const GEMINI_DOMAINS: &[&str] = &[
    "gemini.google.com",
    "aistudio.google.com",
    "generativelanguage.googleapis.com",
    "makersuite.google.com",
    "ai.google.dev",
    "deepmind.google",
    "deepmind.com",
    "bard.google.com",
    "geller-pa.googleapis.com",
    "proactivebackend-pa.googleapis.com",
    "alkalimakersuite-pa.clients6.google.com",
];

const OPENAI_DOMAINS: &[&str] = &[
    "openai.com",
    "chatgpt.com",
    "oaistatic.com",
    "oaiusercontent.com",
    "sora.com",
    "chat.com",
    "ai.com",
];

const CLAUDE_DOMAINS: &[&str] = &["claude.ai", "anthropic.com", "claude.com"];

const TIKTOK_DOMAINS: &[&str] = &[
    "tiktok.com",
    "tiktokv.com",
    "tiktokcdn.com",
    "tiktokcdn-us.com",
    "tiktokcdn-eu.com",
    "tiktokw.us",
    "byteoversea.com",
    "ibytedtos.com",
    "ibyteimg.com",
    "ipstatp.com",
    "muscdn.com",
    "musical.ly",
    "sgpstatp.com",
    "snssdk.com",
    "tik-tokapi.com",
    "ttwstatic.com",
];

const NETFLIX_DOMAINS: &[&str] = &[
    "netflix.com",
    "netflix.net",
    "nflxext.com",
    "nflximg.com",
    "nflximg.net",
    "nflxso.net",
    "nflxvideo.net",
    "fast.com",
];

const YOUTUBE_DOMAINS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "googlevideo.com",
    "ytimg.com",
    "yt3.ggpht.com",
    "youtube-nocookie.com",
    "youtubei.googleapis.com",
];

const GITHUB_DOMAINS: &[&str] = &[
    "github.com",
    "github.io",
    "githubusercontent.com",
    "githubassets.com",
    "githubapp.com",
    "ghcr.io",
    "git.io",
];

const CHINA_DIRECT_DOMAINS: &[&str] = &[
    "cn",
    "baidu.com",
    "bdimg.com",
    "bdstatic.com",
    "qq.com",
    "weixin.qq.com",
    "wechat.com",
    "taobao.com",
    "tmall.com",
    "aliyun.com",
    "alicdn.com",
    "alipay.com",
    "jd.com",
    "360buyimg.com",
    "bilibili.com",
    "hdslb.com",
    "zhihu.com",
    "douyin.com",
    "toutiao.com",
    "163.com",
    "126.com",
    "sina.com.cn",
    "weibo.com",
    "feishu.cn",
    "dingtalk.com",
    "xiaomi.com",
    "mi.com",
    "huawei.com",
    "meituan.com",
    "pinduoduo.com",
    "ctrip.com",
];

const SENSITIVE_DIRECT_DOMAINS: &[&str] = &[
    // Banking & payment networks (prevent anti-fraud risk-control blocks)
    "icbc.com.cn",
    "ccb.com",
    "ccb.com.cn",
    "abchina.com",
    "abchina.com.cn",
    "boc.cn",
    "bankofchina.com",
    "bankcomm.com",
    "cmbchina.com",
    "psbc.com",
    "citicbank.com",
    "spdb.com.cn",
    "cib.com.cn",
    "pingan.com",
    "cmbc.com.cn",
    "cebbank.com",
    "hxb.com.cn",
    "cgbchina.com.cn",
    "unionpay.com",
    "95516.com",
    "alipay.com",
    "alipayobjects.com",
    "tenpay.com",
    "wechatpay.cn",
    "pay.weixin.qq.com",
    // Government, tax, healthcare & public transit portals
    "gov.cn",
    "edu.cn",
    "12306.cn",
    "chinatax.gov.cn",
    "nhsa.gov.cn",
    "gjzwfw.gov.cn",
    "mohrss.gov.cn",
    "court.gov.cn",
    "mps.gov.cn",
    "customs.gov.cn",
    "12315.cn",
    "chsi.com.cn",
    // Local gateways, mDNS & captive portal checks (excluding loopback, which is pinned)
    "local",
    "lan",
    "home.arpa",
    "internal",
    "router.asus.com",
    "tplinkwifi.net",
    "miwifi.com",
    "melogin.cn",
    "falogin.cn",
    "fritz.box",
    "captive.apple.com",
    "msftconnecttest.com",
];

/// RFC1918, link-local, IPv6 ULA/link-local, and mDNS ranges (never includes 127.0.0.0/8 or ::1).
const SENSITIVE_DIRECT_CIDRS: &[&str] = &[
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "169.254.0.0/16",
    "224.0.0.251/32",
    "fc00::/7",
    "fe80::/10",
    "ff02::fb/128",
];

const BUILTIN_SERVICE_PACKS: &[ServicePackDef] = &[
    ServicePackDef {
        id: "gemini",
        display_name: "Google Gemini",
        category: "ai",
        recommended_target: "auto:US",
        domains: GEMINI_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "openai",
        display_name: "OpenAI / ChatGPT",
        category: "ai",
        recommended_target: "auto:US",
        domains: OPENAI_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "claude",
        display_name: "Anthropic Claude",
        category: "ai",
        recommended_target: "auto:US",
        domains: CLAUDE_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "tiktok",
        display_name: "TikTok",
        category: "media",
        recommended_target: "auto:JP",
        domains: TIKTOK_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "netflix",
        display_name: "Netflix",
        category: "media",
        recommended_target: "auto:US",
        domains: NETFLIX_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "youtube",
        display_name: "YouTube",
        category: "media",
        recommended_target: "auto:SG",
        domains: YOUTUBE_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "github",
        display_name: "GitHub",
        category: "developer",
        recommended_target: "auto:fastest",
        domains: GITHUB_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "china_direct",
        display_name: "China Direct",
        category: "direct",
        recommended_target: "direct",
        domains: CHINA_DIRECT_DOMAINS,
        cidrs: &[],
    },
    ServicePackDef {
        id: "sensitive_direct",
        display_name: "Sensitive Direct (Banking / Gov / LAN)",
        category: "direct",
        recommended_target: "direct",
        domains: SENSITIVE_DIRECT_DOMAINS,
        cidrs: SENSITIVE_DIRECT_CIDRS,
    },
];

/// Return all built-in service pack definitions.
pub const fn all_service_packs() -> &'static [ServicePackDef] {
    BUILTIN_SERVICE_PACKS
}

/// Look up a built-in service pack by canonical ID (ASCII case-insensitive).
pub fn lookup_service_pack(id: &str) -> Option<&'static ServicePackDef> {
    let norm = id.trim().to_ascii_lowercase().replace('-', "_");
    BUILTIN_SERVICE_PACKS
        .iter()
        .find(|pack| pack.id.eq_ignore_ascii_case(&norm))
}

/// Compile a built-in service pack's domains into a zero-regex O(labels) `DomainSuffixTrie`.
pub fn compile_service_pack_trie(id: &str) -> Option<DomainSuffixTrie> {
    let pack = lookup_service_pack(id)?;
    let mut trie = DomainSuffixTrie::default();
    for domain in pack.domains {
        trie.insert(domain);
    }
    Some(trie)
}

/// Compile a built-in service pack's IP/CIDR ranges (e.g. RFC1918/mDNS for `sensitive_direct`).
pub fn compile_service_pack_cidrs(id: &str) -> Vec<IpCidr> {
    let Some(pack) = lookup_service_pack(id) else {
        return Vec::new();
    };
    pack.cidrs.iter().filter_map(|c| IpCidr::parse(c)).collect()
}

/// Build wire-ready `ServicePackSummary` records for `rules.list`.
pub fn list_service_pack_summaries() -> Vec<ServicePackSummary> {
    BUILTIN_SERVICE_PACKS
        .iter()
        .map(|p| ServicePackSummary {
            id: p.id.to_string(),
            display_name: p.display_name.to_string(),
            category: p.category.to_string(),
            recommended_target: p.recommended_target.to_string(),
            domain_count: p.domains.len(),
            cidr_count: p.cidrs.len(),
            sample_domains: p.domains.iter().take(4).map(|d| (*d).to_string()).collect(),
        })
        .collect()
}
