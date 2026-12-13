use std::collections::BTreeMap;

use flx_core::{EffectiveTheme, Profile};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use flx_proto::protocol_capabilities;
use serde_json::json;

pub(crate) fn build_offline_status_envelope(locale_override: Option<&str>) -> ResponseEnvelope {
    let profile = Profile::default();
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or(&profile.locale);
    let active_locale = catalog.resolve_locale(loc_pref);
    let effective_theme = profile.theme.resolve_effective(EffectiveTheme::Light);

    ResponseEnvelope::build(
        &catalog,
        loc_pref,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some("status.offline".to_string()),
            retryable: false,
            facts: json!({
                "offline": true,
                "state_version": 0,
                "mode": profile.mode,
                "capture": profile.capture,
                "fake_ip": profile.fake_ip,
                "sniffing": profile.sniffing,
                "kill_switch": profile.kill_switch,
                "theme": profile.theme,
                "effective_theme": effective_theme,
                "locale": profile.locale,
                "active_locale": active_locale,
                "selected_outbound": profile.selected_outbound,
                "node_count": profile.nodes.len(),
            }),
            message_key: MessageKey::StatusOffline,
            params: params(&[("mode", profile.mode.as_str())]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    )
}

pub(crate) fn build_offline_protocols_envelope(locale_override: Option<&str>) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");
    let caps = protocol_capabilities();
    ResponseEnvelope::build(
        &catalog,
        loc_pref,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some("protocols.offline".to_string()),
            retryable: false,
            facts: json!({
                "offline": true,
                "protocols": caps.protocols,
                "transports": caps.transports,
                "dns_protocols": caps.dns_protocols,
                "features": caps.features,
            }),
            message_key: MessageKey::StatusOffline,
            params: params(&[("mode", "rule")]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    )
}
