use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::LocaleCatalog;
use crate::keys::MessageKey;
use crate::registry::direction_for;
use crate::registry_data::TextDirection;

/// Machine-stable, locale-independent response status code.
/// Business, protocol, and guardrail tests MUST assert on this enum and `facts`,
/// never on localized natural-language copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResponseCode {
    Ok,
    ApprovalRequired,
    PinnedByAntiSelfLockout,
    RollbackTriggered,
    Unauthorized,
    InvalidArgument,
    DaemonUnreachable,
    NotFound,
    Conflict,
    InternalError,
}

/// Uniform localized triple returned by core diagnostics and control-plane APIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedMessage {
    pub key: MessageKey,
    pub params: BTreeMap<String, String>,
    pub localized: String,
}

/// Two-layer response envelope shared by CLI `--json` and MCP tool results.
///
/// - Machine-stable layer: `ok`, `code`, `step_id`, `retryable`, `facts`,
///   `active_locale`, `direction`, `message_key`, `params`.
/// - Human presentation layer: `message`, `next_action`, and separate redacted `diagnostic`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResponseEnvelope {
    pub ok: bool,
    pub code: ResponseCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_id: Option<String>,
    pub retryable: bool,
    pub facts: Value,
    pub active_locale: String,
    pub direction: TextDirection,
    pub message_key: MessageKey,
    pub params: BTreeMap<String, String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<String>,
}

/// Parameters for building a `ResponseEnvelope`.
#[derive(Debug, Clone)]
pub struct EnvelopeInput {
    pub ok: bool,
    pub code: ResponseCode,
    pub step_id: Option<String>,
    pub retryable: bool,
    pub facts: Value,
    pub message_key: MessageKey,
    pub params: BTreeMap<String, String>,
    pub next_action_key: Option<MessageKey>,
    pub next_action_params: BTreeMap<String, String>,
    pub diagnostic: Option<String>,
}

impl ResponseEnvelope {
    /// Render a two-layer envelope using the provided locale catalog and preference.
    #[inline(never)]
    pub fn build(catalog: &LocaleCatalog, locale_pref: &str, input: EnvelopeInput) -> Self {
        let (active_locale, rendered) =
            catalog.render(locale_pref, input.message_key, &input.params);
        let next_action = input.next_action_key.map(|k| {
            let (_, next_msg) = catalog.render(locale_pref, k, &input.next_action_params);
            next_msg.localized
        });
        let direction = direction_for(&active_locale);
        let diagnostic = input.diagnostic.map(|d| redact_sensitive(&d));

        Self {
            ok: input.ok,
            code: input.code,
            step_id: input.step_id,
            retryable: input.retryable,
            facts: input.facts,
            active_locale,
            direction,
            message_key: rendered.key,
            params: rendered.params,
            message: rendered.localized,
            next_action,
            diagnostic,
        }
    }
}

/// Redact tokens, passwords, and secret query values from diagnostic or audit strings.
pub fn redact_sensitive(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    let markers = [
        "token=",
        "password=",
        "secret=",
        "key=",
        "auth=",
        "Bearer ",
        "bearer ",
    ];

    while !rest.is_empty() {
        let next_hit = markers
            .iter()
            .filter_map(|m| rest.find(m).map(|idx| (idx, *m)))
            .min_by_key(|(idx, _)| *idx);

        let Some((idx, marker)) = next_hit else {
            result.push_str(rest);
            break;
        };

        result.push_str(&rest[..idx]);
        result.push_str(marker);
        result.push_str("[REDACTED]");

        let after_marker = &rest[idx + marker.len()..];
        let end = after_marker
            .find(|c: char| c.is_whitespace() || matches!(c, '&' | ';' | ',' | '"' | '\'' | ')'))
            .unwrap_or(after_marker.len());
        rest = &after_marker[end..];
    }

    result
}
