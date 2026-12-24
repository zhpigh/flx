use sovereign_i18n_core::{
    app_language_config_path, detect_system_locale_from_candidates, format_template, translate,
    translate_for_code, validate_builtin_catalog, AppStringEntry, CoreLocale, I18nCatalog,
    I18nError, Language, OverlayStrings, BUILTIN_ENTRIES, EXTENDED_BUILTIN_ENTRIES,
    REQUIRED_BRAIN_KEYS, REQUIRED_ICEBERG_KEYS, SOVEREIGN_APP_IDS, STANDARD_LANGUAGE_CODES,
    STANDARD_LANGUAGE_SPECS,
};
use std::str::FromStr;

#[test]
fn builtin_catalog_passes_4_locale_completeness_placeholders_and_jargon_checks() {
    let report = validate_builtin_catalog().expect("built-in catalog must pass all checks");
    assert_eq!(REQUIRED_BRAIN_KEYS.len(), 45);
    assert_eq!(REQUIRED_ICEBERG_KEYS.len(), 45);
    assert!(report.brain_key_count >= 45);
    assert!(report.iceberg_key_count >= 45);
    assert!(report.common_key_count >= 25);
    assert!(report.perm_key_count >= 40);
    assert!(report.feedback_key_count >= 18);
    assert_eq!(report.overlay_key_count, 0);
}

#[test]
fn default_language_is_system_and_mother_tongue_selector_options_are_preserved() {
    assert_eq!(Language::default(), Language::System);
    assert_eq!(Language::System.native_self_name(), "系统");
    assert_eq!(Language::system_label(CoreLocale::ZhCn), "系统");
    assert_eq!(Language::system_label(CoreLocale::En), "System");
    assert_eq!(Language::system_label(CoreLocale::Ja), "システム");
    assert_eq!(Language::system_label(CoreLocale::Ko), "시스템");

    let expected_codes = [
        "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi",
    ];
    let expected_native_tail = [
        "简体中文",
        "繁體中文",
        "English",
        "日本語",
        "한국어",
        "Français",
        "Deutsch",
        "Español",
        "Português",
        "Русский",
        "العربية",
        "हिन्दी",
    ];
    assert_eq!(STANDARD_LANGUAGE_CODES, expected_codes);
    assert_eq!(STANDARD_LANGUAGE_SPECS.len(), 13);
    assert_eq!(STANDARD_LANGUAGE_SPECS[0], ("system", "系统"));
    for (i, &label) in expected_native_tail.iter().enumerate() {
        assert_eq!(
            STANDARD_LANGUAGE_SPECS[i + 1],
            (expected_codes[i + 1], label)
        );
    }

    let options_en = Language::selector_options(CoreLocale::En);
    assert_eq!(options_en.len(), 13);
    assert_eq!(options_en[0].code, "system");
    assert_eq!(options_en[0].label, "System");
    for (i, &label) in expected_native_tail.iter().enumerate() {
        assert_eq!(options_en[i + 1].code, expected_codes[i + 1]);
        assert_eq!(options_en[i + 1].label, label);
    }

    let options_ja = Language::selector_options(CoreLocale::Ja);
    assert_eq!(options_ja.len(), 13);
    assert_eq!(options_ja[0].label, "システム");
    // Mother-tongue self-names remain invariant regardless of current UI locale.
    for (i, &label) in expected_native_tail.iter().enumerate() {
        assert_eq!(options_ja[i + 1].label, label);
    }
}

#[test]
fn canonical_13_language_selector_bcp47_normalization_and_system_labels() {
    let expected_system_labels = [
        ("zh-CN", "系统"),
        ("zh-TW", "系統"),
        ("en", "System"),
        ("ja", "システム"),
        ("ko", "시스템"),
        ("fr", "Système"),
        ("de", "System"),
        ("es", "Sistema"),
        ("pt", "Sistema"),
        ("ru", "Система"),
        ("ar", "النظام"),
        ("hi", "सिस्टम"),
    ];

    for (code, expected_sys) in expected_system_labels {
        assert_eq!(Language::system_label_for_code(code), expected_sys);
        let opts = Language::selector_options_for_code(code);
        assert_eq!(opts.len(), 13);
        assert_eq!(opts[0].code, "system");
        assert_eq!(opts[0].label, expected_sys);
        for (idx, opt) in opts.iter().enumerate() {
            assert_eq!(opt.code, STANDARD_LANGUAGE_CODES[idx]);
            if idx > 0 {
                assert_eq!(opt.label, STANDARD_LANGUAGE_SPECS[idx].1);
                assert_eq!(
                    opt.language.native_self_name(),
                    STANDARD_LANGUAGE_SPECS[idx].1
                );
            }
        }
    }

    // BCP-47 variant normalization for all 13 canonical languages
    let bcp47_cases = [
        ("system", "system", "系统"),
        ("auto", "system", "系统"),
        ("zh-Hans", "zh-CN", "简体中文"),
        ("zh-Hans-CN", "zh-CN", "简体中文"),
        ("zh-HK", "zh-TW", "繁體中文"),
        ("zh-Hant", "zh-TW", "繁體中文"),
        ("zh-Hant-TW", "zh-TW", "繁體中文"),
        ("en-US", "en", "English"),
        ("ja-JP", "ja", "日本語"),
        ("ko-KR", "ko", "한국어"),
        ("fr-FR", "fr", "Français"),
        ("de-DE", "de", "Deutsch"),
        ("es-MX", "es", "Español"),
        ("pt-BR", "pt", "Português"),
        ("ru-RU", "ru", "Русский"),
        ("ar-SA", "ar", "العربية"),
        ("hi-IN", "hi", "हिन्दी"),
    ];
    for (raw, expected_code, expected_native) in bcp47_cases {
        let parsed = Language::from_str(raw).expect("parse language tag");
        assert_eq!(parsed.as_code(), expected_code, "raw={raw}");
        assert_eq!(parsed.native_self_name(), expected_native, "raw={raw}");
    }

    // Zero residual "跟随系统" anywhere in built-in or extended catalogs.
    for entry in BUILTIN_ENTRIES {
        assert!(
            !entry.zh_cn.contains("跟随系统"),
            "legacy 跟随系统 found in {}",
            entry.key
        );
    }
    for ext in EXTENDED_BUILTIN_ENTRIES {
        assert!(
            !ext.zh_tw.contains("跟隨系統"),
            "legacy 跟隨系統 found in {}",
            ext.key
        );
    }
}

#[test]
fn translate_for_code_and_active_support_all_13_languages_with_graceful_fallback() {
    assert_eq!(
        translate_for_code("zh-CN", "common.language.follow_system"),
        "系统"
    );
    assert_eq!(
        translate_for_code("zh-TW", "common.language.follow_system"),
        "系統"
    );
    assert_eq!(translate_for_code("fr-FR", "common.settings"), "Réglages");
    assert_eq!(
        translate_for_code("de-DE", "common.settings"),
        "Einstellungen"
    );
    assert_eq!(translate_for_code("es-MX", "common.settings"), "Ajustes");
    assert_eq!(
        translate_for_code("pt-BR", "brain.nav.title"),
        "IA e modelos"
    );
    assert_eq!(
        translate_for_code("ru-RU", "brain.nav.title"),
        "ИИ и модели"
    );
    assert_eq!(translate_for_code("ar-SA", "iceberg.nav.general"), "عام");
    assert_eq!(translate_for_code("hi-IN", "iceberg.nav.general"), "सामान्य");

    // Uncovered long prose entry gracefully falls back to `en` (never empty).
    let long_prose_fr = translate_for_code("fr", "perm.input_monitoring.pre_prompt");
    assert!(!long_prose_fr.is_empty());
    assert_eq!(
        long_prose_fr,
        translate_for_code("en", "perm.input_monitoring.pre_prompt")
    );

    // Unknown key falls back to key; empty key falls back to "?".
    assert_eq!(
        translate_for_code("de", "custom.unknown.key"),
        "custom.unknown.key"
    );
    assert_eq!(translate_for_code("ar", ""), "?");

    // I18nCatalog::translate_for_active resolves Language::System and extended languages.
    let mut catalog = I18nCatalog::with_system_locale(Language::System, "fr_FR.UTF-8");
    assert_eq!(catalog.active_locale_code(), "fr");
    assert_eq!(catalog.selector_options()[0].label, "Système");
    assert_eq!(catalog.translate_for_active("common.save"), "Enregistrer");
    assert_eq!(
        catalog.format_for_active("common.settings_window_title", &[("app", "jvs")]),
        "Réglages jvs"
    );

    catalog.set_language(Language::from_str("hi-IN").unwrap());
    assert_eq!(catalog.active_locale_code(), "hi");
    assert_eq!(catalog.selector_options()[0].label, "सिस्टम");
    assert_eq!(catalog.translate_for_active("common.save"), "सहेजें");

    catalog.set_language(Language::ZhTw);
    assert_eq!(catalog.active_locale_code(), "zh-TW");
    assert_eq!(catalog.selector_options()[0].label, "系統");
    assert_eq!(catalog.translate_for_active("common.save"), "儲存");
}

#[test]
fn system_locale_detection_and_deterministic_fallback_chain() {
    assert_eq!(
        detect_system_locale_from_candidates(["C", "POSIX", "zh_CN.UTF-8"]),
        "zh-CN"
    );
    assert_eq!(
        detect_system_locale_from_candidates(["ja_JP.UTF-8@calendar=gregorian"]),
        "ja-JP"
    );
    assert_eq!(
        detect_system_locale_from_candidates(["", "C", "POSIX"]),
        "en"
    );

    // Unsupported language falls back deterministically to `en`.
    let fr = Language::from_str("fr-FR").expect("parse fr-FR");
    assert_eq!(fr.resolve("zh-CN"), CoreLocale::En);

    // Unknown key never returns empty string.
    let catalog = I18nCatalog::with_system_locale(Language::En, "en-US");
    assert_eq!(catalog.get("custom.missing.key"), "custom.missing.key");
    assert_eq!(catalog.get(""), "?");
    assert_eq!(translate("de-DE", "iceberg.nav.general"), "General");
    assert_eq!(translate("zh-TW", "iceberg.nav.general"), "通用");
}

#[test]
fn hot_switch_language_zero_restart_and_placeholder_formatting() {
    let mut catalog = I18nCatalog::with_system_locale(Language::System, "zh_CN.UTF-8");
    assert_eq!(catalog.effective_locale(), CoreLocale::ZhCn);
    assert_eq!(
        catalog.format("iceberg.confirm.title", &[("count", "3")]),
        "确认应用这 3 项修改？"
    );
    assert_eq!(
        catalog.format("iceberg.rollback.countdown", &[("sec", "15")]),
        "15 秒后未确认将自动恢复原设置"
    );
    assert_eq!(
        catalog.format("iceberg.ttl.remaining", &[("time", "28 分钟")]),
        "临时 · 剩 28 分钟"
    );
    assert_eq!(
        catalog.format("iceberg.nav.cmdk_hint", &[("shortcut", "⌘K")]),
        "没找到想要的设置？按 ⌘K 搜索，或直接告诉 AI"
    );
    assert_eq!(
        catalog.format("iceberg.cmdk.ask_ai", &[("query", "开启专注静音")]),
        "✦ 让 AI 执行：「开启专注静音」"
    );
    assert_eq!(
        catalog.format("iceberg.toast.ai_done", &[("summary", "专注静音")]),
        "AI 已修改「专注静音」"
    );

    // Hot switch to English without restart
    assert_eq!(catalog.set_language(Language::En), CoreLocale::En);
    assert_eq!(
        catalog.format("iceberg.confirm.title", &[("count", "3")]),
        "Apply these 3 changes?"
    );
    assert_eq!(
        catalog.format("brain.account.cooldown", &[("time", "14:30")]),
        "Resets at 14:30"
    );

    // Hot switch to Japanese & Korean
    assert_eq!(catalog.set_language(Language::Ja), CoreLocale::Ja);
    assert_eq!(catalog.get("iceberg.nav.customized"), "カスタマイズ済み");

    assert_eq!(catalog.set_language(Language::Ko), CoreLocale::Ko);
    assert_eq!(catalog.get("iceberg.nav.customized"), "사용자 지정");

    // Single-pass formatter must NOT recursively expand placeholder syntax inside user values
    let formatted = format_template("Hello {a} and {b}", &[("a", "{b}"), ("b", "world")]);
    assert_eq!(formatted, "Hello {b} and world");
}

#[test]
fn product_overlay_registers_app_keys_and_forbids_polluting_public_namespaces() {
    let mut catalog = I18nCatalog::with_system_locale(Language::ZhCn, "en-US");

    // App-exclusive keys succeed and support fallback to en when partial.
    let added = catalog
        .register_app_strings([
            AppStringEntry::new(
                "flx.routing.smart",
                "智能分流",
                "Smart Routing",
                "スマート経路",
                "스마트 라우팅",
            ),
            AppStringEntry {
                key: "flx.routing.beta_note".to_string(),
                strings: OverlayStrings::with_en_fallback("Route check ready"),
            },
        ])
        .expect("register app-exclusive strings");
    assert_eq!(added, 2);
    assert_eq!(catalog.get("flx.routing.smart"), "智能分流");
    // Missing zh-CN falls back cleanly to en (never empty!)
    assert_eq!(catalog.get("flx.routing.beta_note"), "Route check ready");

    // Attempting to pollute ANY reserved public namespace is hard-rejected.
    for forbidden_key in [
        "common.confirm",
        "brain.nav.title",
        "iceberg.nav.general",
        "perm.accessibility.title",
        "feedback.nav.title",
    ] {
        let err = catalog
            .register_app_string(
                forbidden_key,
                OverlayStrings::new("篡改", "Tamper", "改ざん", "변조"),
            )
            .unwrap_err();
        assert!(
            matches!(err, I18nError::ReservedNamespaceViolation { .. }),
            "expected ReservedNamespaceViolation for {forbidden_key}, got {err:?}"
        );
    }

    // Built-in dictionary remains untouched and completeness check passes.
    assert_eq!(catalog.get("common.confirm"), "确认");
    let report = catalog
        .validate_completeness()
        .expect("catalog + clean overlay passes validation");
    assert_eq!(report.overlay_key_count, 2);
}

#[test]
fn per_app_language_storage_contract_is_physically_isolated() {
    let root_buf = std::env::temp_dir().join("sovereign-i18n-isolation/.config/sovereign");
    let root = root_buf.as_path();
    for app in SOVEREIGN_APP_IDS {
        let p = app_language_config_path(root, app).expect("valid sovereign app");
        assert_eq!(p, root.join("apps").join(app).join("config.json"));
    }
    assert_ne!(
        app_language_config_path(root, "flx").unwrap(),
        app_language_config_path(root, "emo").unwrap()
    );
    assert!(matches!(
        app_language_config_path(root, "../evil"),
        Err(I18nError::InvalidAppId(_))
    ));
}

#[test]
fn validate_completeness_rejects_jargon_and_placeholder_mismatch_in_product_overlay() {
    let mut catalog = I18nCatalog::with_system_locale(Language::En, "en-US");
    catalog
        .register_app_string(
            "mgo.bad.mismatch",
            OverlayStrings::new(
                "剩余 {count} 项",
                "Remaining {wrong_var} items",
                "残り {count} 件",
                "남은 {count}개",
            ),
        )
        .expect("register overlay");
    catalog
        .register_app_string(
            "mgo.bad.jargon",
            OverlayStrings::new(
                "需要开启 TCC 权限",
                "Requires TCC permission",
                "TCC が必要です",
                "TCC 권한 필요",
            ),
        )
        .expect("register jargon overlay");

    let errs = catalog
        .validate_completeness()
        .expect_err("overlay with placeholder mismatch and jargon must fail validation");
    assert!(errs.iter().any(|e| e.contains("placeholder mismatch")));
    assert!(errs.iter().any(|e| e.contains("forbidden jargon")));
}
