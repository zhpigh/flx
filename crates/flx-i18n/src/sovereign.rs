//! Thin `flx` bridge over `sovereign-i18n-core`: reuses 100% of shared public namespaces
//! (`common.* / brain.* / iceberg.* / perm.* / feedback.*`) and registers only `flx.*`-exclusive
//! product overlay strings.

use std::str::FromStr;

pub use sovereign_i18n_core::{
    AppStringEntry, BUILTIN_ENTRIES, CoreLocale, I18nCatalog as SovereignI18nCatalog, I18nError,
    Language as SovereignLanguage, LanguageOption, OverlayStrings, RESERVED_PUBLIC_PREFIXES,
    app_language_config_path, extract_placeholders, format_template,
    translate as translate_sovereign, validate_builtin_catalog,
};

/// Build the unified `sovereign-i18n-core` catalog for `flx`: reuses 100% of shared public
/// namespaces (`common.* / brain.* / iceberg.* / perm.* / feedback.*`) and registers only
/// `flx`-exclusive overlay strings.
pub fn build_flx_sovereign_catalog(language: SovereignLanguage) -> SovereignI18nCatalog {
    let mut catalog = SovereignI18nCatalog::new(language);
    let _ = catalog.register_app_strings([
        AppStringEntry::new(
            "flx.nav.routing",
            "网络与分流",
            "Routing",
            "経路設定",
            "라우팅",
        ),
        AppStringEntry::new("flx.nav.nodes", "节点列表", "Nodes", "ノード", "노드"),
        AppStringEntry::new(
            "flx.nav.mesh",
            "设备互联",
            "Device Mesh",
            "デバイスメッシュ",
            "기기 메시",
        ),
        AppStringEntry::new(
            "flx.nav.rules",
            "分流规则",
            "Traffic Rules",
            "通信ルール",
            "트래픽 규칙",
        ),
        AppStringEntry::new(
            "flx.nav.dns",
            "安全解析",
            "Secure DNS",
            "安全DNS",
            "보안 DNS",
        ),
        AppStringEntry::new(
            "flx.nav.kill_switch",
            "断网保护",
            "Kill Switch",
            "キルスイッチ",
            "킬 스위치",
        ),
    ]);
    catalog
}

/// Build a `sovereign-i18n-core` catalog hot-switched to `locale_pref` (`"system"` or BCP-47).
pub fn sovereign_catalog_for_locale(locale_pref: &str) -> SovereignI18nCatalog {
    let lang = SovereignLanguage::from_str(locale_pref).unwrap_or(SovereignLanguage::System);
    build_flx_sovereign_catalog(lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LocaleCatalog;

    #[test]
    fn shared_public_namespaces_and_isolated_flx_overlay_work() {
        let cat = LocaleCatalog::new();
        let zh = cat.translate_shared("zh-CN", "iceberg.confirm.title", &[("count", "3")]);
        let en = cat.translate_shared("en", "iceberg.confirm.title", &[("count", "3")]);
        assert!(zh.contains('3') && !zh.is_empty());
        assert!(en.contains('3') && !en.is_empty());
        assert_ne!(zh, en);

        for public_key in [
            "common.cancel",
            "brain.nav.title",
            "perm.action.open_settings",
            "feedback.category.bug_report",
        ] {
            let val = cat.translate_shared("en", public_key, &[]);
            assert_ne!(val, public_key, "public key {public_key} must resolve");
            assert!(!val.trim().is_empty());
        }

        assert_eq!(
            cat.translate_shared("zh-CN", "flx.nav.routing", &[]),
            "网络与分流"
        );
        assert_eq!(
            cat.translate_shared("en", "flx.nav.routing", &[]),
            "Routing"
        );
        assert_eq!(
            cat.translate_shared("ja", "flx.nav.routing", &[]),
            "経路設定"
        );
        assert_eq!(cat.translate_shared("ko", "flx.nav.routing", &[]), "라우팅");

        let mut isolated = build_flx_sovereign_catalog(SovereignLanguage::En);
        let err = isolated
            .register_app_strings([AppStringEntry::new("common.cancel", "a", "b", "c", "d")])
            .unwrap_err();
        assert!(matches!(err, I18nError::ReservedNamespaceViolation { .. }));
        assert!(isolated.validate_completeness().is_ok());
    }
}
