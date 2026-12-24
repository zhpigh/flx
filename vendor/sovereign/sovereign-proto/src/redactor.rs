use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Replacement marker inserted whenever secret material is scrubbed.
pub const REDACTED_MARKER: &str = "[REDACTED]";

/// Built-in password manager identifiers that automatically trigger Fail-Closed blackout.
pub const DEFAULT_SENSITIVE_APPS: &[&str] = &[
    "1password",
    "bitwarden",
    "keychain access",
    "keychainaccess",
    "keepassxc",
    "ori-vault",
];

/// Exact JSON object key names (lowercased) whose string values are always scrubbed.
const SENSITIVE_JSON_KEYS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "client_secret",
    "api_key",
    "apikey",
    "private_key",
    "access_token",
    "refresh_token",
    "bearer_token",
    "authorization",
];

/// Foreground UI context evaluated for Fail-Closed blackout decisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SensitiveContext {
    pub foreground_app: String,
    pub focused_ax_role: Option<String>,
    pub blacklist_apps: Vec<String>,
}

/// Fail-Closed privacy mask outcome produced by [`Redactor::evaluate_context`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivacyMaskDecision {
    pub privacy_mask: bool,
    pub video_blackout: bool,
    pub audio_mute: bool,
    pub reason: Option<String>,
}

impl PrivacyMaskDecision {
    pub fn allow() -> Self {
        Self {
            privacy_mask: false,
            video_blackout: false,
            audio_mute: false,
            reason: None,
        }
    }

    pub fn fail_closed(reason: impl Into<String>) -> Self {
        Self {
            privacy_mask: true,
            video_blackout: true,
            audio_mute: true,
            reason: Some(reason.into()),
        }
    }
}

/// Mandatory Fail-Closed Sanitizer for UI context and secret scrubbing.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    extra_blacklist_apps: Vec<String>,
}

impl Redactor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_blacklist(extra_blacklist_apps: Vec<String>) -> Self {
        Self {
            extra_blacklist_apps,
        }
    }

    /// Evaluates foreground UI context and returns a Fail-Closed privacy mask decision.
    ///
    /// Automatically engages `privacy_mask = true`, `video_blackout = true`, `audio_mute = true`
    /// when `focused_ax_role == Some("AXSecureTextField")`, or when `foreground_app` matches a
    /// known password manager (`1Password`, `Bitwarden`, `Keychain Access`, `KeePassXC`,
    /// `ori-vault`) or user blacklist.
    pub fn evaluate_context(&self, ctx: &SensitiveContext) -> PrivacyMaskDecision {
        if ctx.focused_ax_role.as_deref() == Some("AXSecureTextField") {
            return PrivacyMaskDecision::fail_closed("focused_ax_role:AXSecureTextField");
        }

        let app_lower = ctx.foreground_app.trim().to_ascii_lowercase();
        if !app_lower.is_empty() {
            for builtin in DEFAULT_SENSITIVE_APPS {
                if app_lower.contains(builtin) {
                    return PrivacyMaskDecision::fail_closed(format!(
                        "sensitive_app:{}",
                        ctx.foreground_app
                    ));
                }
            }

            for entry in ctx
                .blacklist_apps
                .iter()
                .chain(self.extra_blacklist_apps.iter())
            {
                let entry_lower = entry.trim().to_ascii_lowercase();
                if !entry_lower.is_empty() && app_lower.contains(&entry_lower) {
                    return PrivacyMaskDecision::fail_closed(format!(
                        "blacklisted_app:{}",
                        ctx.foreground_app
                    ));
                }
            }
        }

        PrivacyMaskDecision::allow()
    }

    /// Scrubs secret patterns from a string, replacing secrets with `[REDACTED]`.
    ///
    /// Covered patterns:
    /// - PEM private key blocks (`-----BEGIN ... PRIVATE KEY-----` ... `-----END ... PRIVATE KEY-----`)
    /// - Bearer tokens (`Bearer <token>`)
    /// - API keys (`sk-...`, `ghp_...`, `AIza...`)
    /// - Credential assignments (`password=...`, `passwd=...`, `secret=...`)
    pub fn redact_str(&self, input: &str) -> String {
        let s = redact_pem_blocks(input);
        let s = redact_bearer_tokens(&s);
        let s = redact_key_value_secrets(&s);
        redact_prefixed_tokens(&s)
    }

    /// Recursively scrubs secret patterns and sensitive fields from any `serde_json::Value`.
    pub fn redact_json(&self, value: &Value) -> Value {
        match value {
            Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
            Value::String(s) => Value::String(self.redact_str(s)),
            Value::Array(items) => {
                Value::Array(items.iter().map(|v| self.redact_json(v)).collect())
            }
            Value::Object(map) => {
                let mut out = Map::with_capacity(map.len());
                for (k, v) in map {
                    let k_lower = k.to_ascii_lowercase();
                    if SENSITIVE_JSON_KEYS.contains(&k_lower.as_str()) {
                        match v {
                            Value::String(s) if !s.is_empty() => {
                                out.insert(k.clone(), Value::String(REDACTED_MARKER.to_string()));
                            }
                            _ => {
                                out.insert(k.clone(), self.redact_json(v));
                            }
                        }
                    } else {
                        out.insert(k.clone(), self.redact_json(v));
                    }
                }
                Value::Object(out)
            }
        }
    }
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=')
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

fn is_word_boundary_before(bytes: &[u8], idx: usize) -> bool {
    idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_')
}

fn redact_pem_blocks(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel_start) = input[cursor..].find("-----BEGIN ") {
        let start = cursor + rel_start;
        let after_begin = &input[start..];
        let Some(header_end_rel) = after_begin.find("-----") else {
            break;
        };
        let header_line_end = after_begin[header_end_rel + 5..]
            .find("-----")
            .map(|i| header_end_rel + 5 + i + 5);
        let Some(header_end) = header_line_end else {
            break;
        };
        let header = &after_begin[..header_end];
        if !header.contains("PRIVATE KEY") {
            out.push_str(&input[cursor..start + header_end]);
            cursor = start + header_end;
            continue;
        }

        out.push_str(&input[cursor..start]);
        out.push_str(REDACTED_MARKER);

        // Locate matching END PRIVATE KEY trailer; if truncated, Fail-Closed redact to end.
        if let Some(end_marker_rel) = after_begin[header_end..].find("-----END ") {
            let end_marker_start = header_end + end_marker_rel;
            let rest = &after_begin[end_marker_start + 9..];
            if let Some(trailer_close) = rest.find("-----") {
                cursor = start + end_marker_start + 9 + trailer_close + 5;
                continue;
            }
        }
        cursor = input.len();
        break;
    }

    out.push_str(&input[cursor..]);
    out
}

fn redact_bearer_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && is_word_boundary_before(bytes, i)
            && bytes[i..i + 6].eq_ignore_ascii_case(b"bearer")
            && bytes[i + 6].is_ascii_whitespace()
        {
            out.push_str(&input[i..i + 6]);
            let mut j = i + 6;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                out.push(bytes[j] as char);
                j += 1;
            }
            let token_start = j;
            while j < bytes.len() && is_token_char(bytes[j]) {
                j += 1;
            }
            if j > token_start {
                out.push_str(REDACTED_MARKER);
                i = j;
                continue;
            }
            i = token_start;
            continue;
        }

        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn redact_key_value_secrets(input: &str) -> String {
    const KEYS: &[&str] = &["password", "passwd", "secret"];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        if is_word_boundary_before(bytes, i) {
            for &key in KEYS {
                let klen = key.len();
                if i + klen < bytes.len()
                    && bytes[i..i + klen].eq_ignore_ascii_case(key.as_bytes())
                    && bytes[i + klen] == b'='
                {
                    out.push_str(&input[i..i + klen + 1]);
                    let mut j = i + klen + 1;
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let quote = bytes[j];
                        out.push(quote as char);
                        j += 1;
                        while j < bytes.len() && bytes[j] != quote {
                            j += 1;
                        }
                        out.push_str(REDACTED_MARKER);
                        if j < bytes.len() && bytes[j] == quote {
                            out.push(quote as char);
                            j += 1;
                        }
                    } else {
                        let val_start = j;
                        while j < bytes.len()
                            && !bytes[j].is_ascii_whitespace()
                            && !matches!(bytes[j], b';' | b',' | b'&' | b'"' | b'\'' | b')' | b'}')
                        {
                            j += 1;
                        }
                        if j > val_start {
                            out.push_str(REDACTED_MARKER);
                        }
                    }
                    i = j;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

fn redact_prefixed_tokens(input: &str) -> String {
    // (prefix, min_suffix_len)
    const PREFIXES: &[(&str, usize)] = &[
        ("sk-", 8),
        ("ghp_", 8),
        ("gho_", 8),
        ("ghu_", 8),
        ("ghs_", 8),
        ("ghr_", 8),
        ("AIza", 16),
    ];

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        if is_word_boundary_before(bytes, i) {
            for &(prefix, min_suffix) in PREFIXES {
                if input[i..].starts_with(prefix) {
                    let mut j = i + prefix.len();
                    while j < bytes.len() && is_key_char(bytes[j]) {
                        j += 1;
                    }
                    if j - (i + prefix.len()) >= min_suffix {
                        out.push_str(REDACTED_MARKER);
                        i = j;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fail_closed_on_secure_text_field_and_password_managers() {
        let redactor = Redactor::new();

        let secure_ctx = SensitiveContext {
            foreground_app: "Safari".to_string(),
            focused_ax_role: Some("AXSecureTextField".to_string()),
            blacklist_apps: vec![],
        };
        let decision = redactor.evaluate_context(&secure_ctx);
        assert!(decision.privacy_mask);
        assert!(decision.video_blackout);
        assert!(decision.audio_mute);
        assert_eq!(
            decision.reason.as_deref(),
            Some("focused_ax_role:AXSecureTextField")
        );

        for app in [
            "1Password",
            "Bitwarden",
            "Keychain Access",
            "KeePassXC",
            "ori-vault",
        ] {
            let ctx = SensitiveContext {
                foreground_app: app.to_string(),
                focused_ax_role: Some("AXWindow".to_string()),
                blacklist_apps: vec![],
            };
            let d = redactor.evaluate_context(&ctx);
            assert!(d.privacy_mask, "expected fail-closed for {app}");
            assert!(d.video_blackout);
            assert!(d.audio_mute);
        }

        let blacklisted_ctx = SensitiveContext {
            foreground_app: "MyBankApp".to_string(),
            focused_ax_role: None,
            blacklist_apps: vec!["mybankapp".to_string()],
        };
        assert!(redactor.evaluate_context(&blacklisted_ctx).privacy_mask);

        let safe_ctx = SensitiveContext {
            foreground_app: "TextEdit".to_string(),
            focused_ax_role: Some("AXTextArea".to_string()),
            blacklist_apps: vec!["MyBankApp".to_string()],
        };
        assert!(!redactor.evaluate_context(&safe_ctx).privacy_mask);
    }

    #[test]
    fn redacts_all_secret_patterns_in_strings_and_json() {
        let redactor = Redactor::new();

        let pem = "header\n-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAtest\n-----END RSA PRIVATE KEY-----\nfooter";
        assert_eq!(redactor.redact_str(pem), "header\n[REDACTED]\nfooter");

        let line = "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc.def; key=sk-proj-1234567890abcdef gh=ghp_1234567890abcdef goog=AIzaSyD-1234567890abcdefGHIJ password=hunter2";
        let scrubbed = redactor.redact_str(line);
        assert!(!scrubbed.contains("eyJhbGci"));
        assert!(!scrubbed.contains("sk-proj-"));
        assert!(!scrubbed.contains("ghp_1234"));
        assert!(!scrubbed.contains("AIzaSyD"));
        assert!(!scrubbed.contains("hunter2"));
        assert_eq!(scrubbed.matches("[REDACTED]").count(), 5);

        let tree = json!({
            "note": "using sk-live-abcdef12345678",
            "nested": {
                "password": "super-secret-value",
                "items": ["Bearer tok_999999", "normal text"]
            }
        });
        let redacted = redactor.redact_json(&tree);
        assert_eq!(redacted["note"], "using [REDACTED]");
        assert_eq!(redacted["nested"]["password"], "[REDACTED]");
        assert_eq!(redacted["nested"]["items"][0], "Bearer [REDACTED]");
        assert_eq!(redacted["nested"]["items"][1], "normal text");

        // Ensure multi-byte UTF-8 text around secrets never panics.
        let unicode = "中文密码 password=secret_中文前 Bearer tok_abc123 后缀";
        let scrubbed_u = redactor.redact_str(unicode);
        assert!(scrubbed_u.contains("中文密码 password=[REDACTED] Bearer [REDACTED] 后缀"));
    }
}
