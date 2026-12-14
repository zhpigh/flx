//! Region tag normalization and node region detection (flags, Chinese, word-bounded English, ISO tokens).

use crate::config::{OutboundNode, OutboundProtocol};

/// Normalize a region tag (e.g. `"us"` -> `"US"`, `"gb"` -> `"UK"`).
pub fn normalize_region_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 || trimmed.len() > 4 || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    Some(if upper == "GB" {
        "UK".to_string()
    } else {
        upper
    })
}

/// Detect canonical ISO/region tag (`US`, `JP`, `HK`, `SG`, `TW`, `UK`, `DE`, `KR`, ...) for `node`.
pub fn detect_node_region(node: &OutboundNode) -> Option<String> {
    if matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) {
        return None;
    }
    if let Some(explicit) = node.transport_options.get("region")
        && let Some(norm) = normalize_region_code(explicit)
    {
        return Some(norm);
    }
    detect_region_from_name(&node.name)
}

/// Detect canonical region tag from a node display name (supports regional indicator flag pairs,
/// Chinese keywords, word-bounded English phrases, and token-bounded ISO codes without substring
/// false positives such as `"Busan"`/`"Musashi"` -> `US` or `"Indiana"` -> `IN` [P2-2]).
pub fn detect_region_from_name(name: &str) -> Option<String> {
    if let Some(code) = detect_regional_indicator_flag(name) {
        return Some(code);
    }

    let lower = name.to_ascii_lowercase();
    const PHRASE_RULES: &[(&str, &[&str])] = &[
        (
            "US",
            &[
                "美国",
                "美國",
                "洛杉矶",
                "硅谷",
                "圣何塞",
                "西雅图",
                "纽约",
                "达拉斯",
                "芝加哥",
                "united states",
                "america",
                "los angeles",
                "silicon valley",
                "san jose",
                "new york",
                "seattle",
            ],
        ),
        (
            "JP",
            &["日本", "东京", "東京", "大阪", "japan", "tokyo", "osaka"],
        ),
        ("HK", &["香港", "hong kong", "hongkong"]),
        ("SG", &["新加坡", "狮城", "獅城", "singapore"]),
        ("TW", &["台湾", "台灣", "台北", "台澎", "taiwan", "taipei"]),
        (
            "UK",
            &[
                "英国",
                "英國",
                "伦敦",
                "倫敦",
                "united kingdom",
                "britain",
                "london",
            ],
        ),
        (
            "DE",
            &["德国", "德國", "法兰克福", "germany", "frankfurt", "berlin"],
        ),
        ("KR", &["韩国", "韓國", "首尔", "首爾", "korea", "seoul"]),
        ("CA", &["加拿大", "多伦多", "温哥华", "canada", "toronto"]),
        ("AU", &["澳大利亚", "澳洲", "悉尼", "australia", "sydney"]),
        ("FR", &["法国", "法國", "巴黎", "france", "paris"]),
        (
            "NL",
            &["荷兰", "荷蘭", "阿姆斯特丹", "netherlands", "amsterdam"],
        ),
        ("IN", &["印度", "孟买", "india", "mumbai"]),
        ("TR", &["土耳其", "伊斯坦布尔", "turkey", "istanbul"]),
    ];

    for (region, keywords) in PHRASE_RULES {
        if keywords.iter().any(|kw| {
            if kw.is_ascii() {
                contains_ascii_word_phrase(&lower, kw)
            } else {
                name.contains(kw)
            }
        }) {
            return Some((*region).to_string());
        }
    }

    for token in lower.split(|c: char| !c.is_ascii_alphabetic()) {
        let matched = match token {
            "us" | "usa" => Some("US"),
            "jp" | "jpn" => Some("JP"),
            "hk" | "hkg" => Some("HK"),
            "sg" | "sgp" => Some("SG"),
            "tw" | "twn" => Some("TW"),
            "uk" | "gb" | "gbr" => Some("UK"),
            "de" | "deu" => Some("DE"),
            "kr" | "kor" => Some("KR"),
            "ca" | "can" => Some("CA"),
            "au" | "aus" => Some("AU"),
            "fr" | "fra" => Some("FR"),
            "nl" | "nld" => Some("NL"),
            "in" | "ind" => Some("IN"),
            "tr" | "tur" => Some("TR"),
            "br" | "bra" => Some("BR"),
            "eu" => Some("EU"),
            _ => None,
        };
        if let Some(code) = matched {
            return Some(code.to_string());
        }
    }
    None
}

/// Match an ASCII phrase only on ASCII alphabetic word boundaries (P2-2).
fn contains_ascii_word_phrase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let mut offset = 0usize;
    while let Some(rel) = haystack[offset..].find(needle) {
        let start = offset + rel;
        let end = start + needle.len();
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphabetic();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphabetic();
        if left_ok && right_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn detect_regional_indicator_flag(name: &str) -> Option<String> {
    let mut prev: Option<u8> = None;
    for ch in name.chars() {
        let cp = ch as u32;
        if (0x1F1E6..=0x1F1FF).contains(&cp) {
            let letter = b'A' + (cp - 0x1F1E6) as u8;
            if let Some(first) = prev.take() {
                let pair = [first, letter];
                if let Ok(s) = std::str::from_utf8(&pair) {
                    return normalize_region_code(s);
                }
            } else {
                prev = Some(letter);
            }
        } else {
            prev = None;
        }
    }
    None
}
