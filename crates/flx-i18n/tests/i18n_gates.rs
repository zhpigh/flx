use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::Instant;

use flx_i18n::{
    EMBEDDED_EN_JSON, EMBEDDED_ZH_HANS_JSON, EnvelopeInput, Locale, LocaleCatalog, MessageKey,
    PackError, ResponseCode, ResponseEnvelope, TextDirection, canonicalize_bcp47,
    contains_printf_placeholder, direction_for, extract_placeholders, fallback_chain,
    global_locale_registry, params, redact_sensitive,
};

fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3000..=0x303F | 0xFF00..=0xFFEF
        )
    })
}

fn contains_arabic(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x0600..=0x06FF))
}

#[test]
fn layer1_static_parity_and_footprint_gate() {
    let started = Instant::now();
    let en: BTreeMap<String, String> = serde_json::from_str(EMBEDDED_EN_JSON).unwrap();
    let zh: BTreeMap<String, String> = serde_json::from_str(EMBEDDED_ZH_HANS_JSON).unwrap();

    // Footprint budget: embedded dictionaries < 70 KB
    assert!(
        LocaleCatalog::embedded_byte_size() < 70 * 1024,
        "embedded dictionaries exceeded 70 KB budget: {} bytes",
        LocaleCatalog::embedded_byte_size()
    );

    let en_keys: BTreeSet<&str> = en.keys().map(String::as_str).collect();
    let zh_keys: BTreeSet<&str> = zh.keys().map(String::as_str).collect();
    let sym_diff: Vec<&str> = en_keys.symmetric_difference(&zh_keys).copied().collect();
    assert!(
        sym_diff.is_empty(),
        "en.json and zh-Hans.json key symmetric difference must be empty: {sym_diff:?}"
    );

    // 100% MessageKey::ALL coverage
    let enum_keys: BTreeSet<&str> = MessageKey::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(
        enum_keys, en_keys,
        "MessageKey::ALL must match en.json keys 100%"
    );

    for (key, en_val) in &en {
        let zh_val = zh.get(key).unwrap();
        assert!(!en_val.trim().is_empty(), "empty en value for {key}");
        assert!(!zh_val.trim().is_empty(), "empty zh-Hans value for {key}");
        assert!(
            !contains_printf_placeholder(en_val),
            "printf placeholder forbidden in en.{key}: {en_val}"
        );
        assert!(
            !contains_printf_placeholder(zh_val),
            "printf placeholder forbidden in zh-Hans.{key}: {zh_val}"
        );
        assert_eq!(
            extract_placeholders(en_val),
            extract_placeholders(zh_val),
            "placeholder mismatch between en and zh-Hans for {key}"
        );
        // Zero CJK leakage in English
        assert!(
            !contains_cjk(en_val),
            "CJK leakage found in en.{key}: {en_val}"
        );
        // Non-Latin script check & anti-untranslated duplicate check in zh-Hans
        assert!(
            contains_cjk(zh_val),
            "zh-Hans.{key} must contain Chinese characters: {zh_val}"
        );
        assert_ne!(
            en_val, zh_val,
            "untranslated duplicate detected in zh-Hans.{key}"
        );
    }

    assert!(
        started.elapsed().as_millis() < 500,
        "layer 1 static gate should complete in milliseconds"
    );
}

#[test]
fn layer2_exhaustive_enum_sweep_en_and_zh_hans() {
    let catalog = LocaleCatalog::new();
    let sample_params = params(&[
        ("mode", "rule"),
        ("outbound", "hk-01"),
        ("tx_id", "tx_123"),
        ("remaining_ms", "8000"),
        ("version", "42"),
        ("host", "example.com"),
        ("address", "93.184.216.34"),
        ("fake_ip", "198.18.0.10"),
        ("rule", "domain_suffix:example.com"),
        ("protocol", "direct"),
        ("target", "example.com:443"),
        ("latency_ms", "14"),
        ("deadline_ms", "10000"),
        ("snapshot_id", "snap_1"),
        ("field", "theme"),
        ("socket", "/tmp/flx.sock"),
        ("resource", "lease_9"),
        ("detail", "tx already active"),
        ("value", "neon"),
        ("before", "rule"),
        ("after", "global"),
        ("count", "3"),
        ("ttl_secs", "60"),
        ("lease_id", "lease_1"),
        ("proxy_id", "px_1"),
        ("listen_addr", "127.0.0.1:41234"),
        ("theme", "dark"),
        ("locale", "zh-Hans"),
        ("status", "502"),
        ("group", "demo-group"),
    ]);

    for &key in MessageKey::ALL {
        let en_msg = catalog.render_builtin(Locale::En, key, &sample_params);
        assert!(
            !contains_cjk(&en_msg.localized),
            "Locale::En leaked CJK for {:?}: {}",
            key,
            en_msg.localized
        );
        assert!(
            !en_msg.localized.contains('{'),
            "Unresolved placeholder in en.{:?}: {}",
            key,
            en_msg.localized
        );

        let zh_msg = catalog.render_builtin(Locale::ZhHans, key, &sample_params);
        assert!(
            contains_cjk(&zh_msg.localized),
            "Locale::ZhHans missing CJK for {:?}: {}",
            key,
            zh_msg.localized
        );
        assert!(
            !zh_msg.localized.contains('{'),
            "Unresolved placeholder in zh-Hans.{:?}: {}",
            key,
            zh_msg.localized
        );
        assert_ne!(
            en_msg.localized, zh_msg.localized,
            "zh-Hans rendered identical English sentence for {:?}",
            key
        );
    }
}

#[test]
fn global_registry_coverage_and_explicit_bcp47_fallback_chains() {
    let registry = global_locale_registry();
    assert!(
        registry.len() >= 180,
        "global locale registry must cover 180+ ISO 639-1 / BCP-47 locales, found {}",
        registry.len()
    );

    // Traditional Chinese MUST fall back to zh-Hant -> en, NEVER zh-Hans!
    for trad in ["zh-TW", "zh-HK", "zh-MO", "zh_Hant_TW", "zh-Hant-HK"] {
        let chain = fallback_chain(trad);
        assert!(
            chain.iter().any(|t| t == "zh-Hant"),
            "{trad} must fall back to zh-Hant, got {chain:?}"
        );
        assert!(
            !chain.iter().any(|t| t == "zh-Hans"),
            "{trad} must NEVER fall back to zh-Hans, got {chain:?}"
        );
        assert_eq!(chain.last().map(String::as_str), Some("en"));
    }

    // Simplified Chinese regional tags -> zh-Hans -> en
    assert_eq!(fallback_chain("zh-CN"), vec!["zh-Hans", "en"]);
    assert_eq!(fallback_chain("zh-SG"), vec!["zh-SG", "zh-Hans", "en"]);

    // Regional Portuguese, Spanish, Arabic + RTL metadata
    assert_eq!(fallback_chain("pt-BR"), vec!["pt-BR", "pt", "en"]);
    assert_eq!(fallback_chain("es-MX"), vec!["es-MX", "es", "en"]);
    assert_eq!(fallback_chain("ar-SA"), vec!["ar-SA", "ar", "en"]);
    assert_eq!(direction_for("ar-SA"), TextDirection::Rtl);
    assert_eq!(direction_for("he"), TextDirection::Rtl);
    assert_eq!(direction_for("de"), TextDirection::Ltr);

    assert_eq!(canonicalize_bcp47("zh_TW.UTF-8"), Some("zh-TW".to_string()));
    assert_eq!(canonicalize_bcp47("not a locale!!"), None);
}

#[test]
fn layer3_external_json_pack_hot_loader_de_and_rtl_ar() {
    let tmp = std::env::temp_dir().join(format!("flx-i18n-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Partial German pack (tests per-key fallback to en for missing keys)
    fs::write(
        tmp.join("de.json"),
        r#"{
  "status.running": "Steuerungsebene läuft im Modus {mode} über {outbound}."
}"#,
    )
    .unwrap();

    // Partial Arabic RTL pack
    fs::write(
        tmp.join("ar.json"),
        r#"{
  "status.running": "لوحة التحكم تعمل في وضع {mode} عبر {outbound}."
}"#,
    )
    .unwrap();

    let mut catalog = LocaleCatalog::new();
    let loaded = catalog.load_external_dir(&tmp).unwrap();
    assert_eq!(loaded, vec!["ar".to_string(), "de".to_string()]);

    let p = params(&[("mode", "rule"), ("outbound", "direct")]);

    // German key renders in German; missing key falls back per-key to English
    let (de_active, de_msg) = catalog.render("de-DE", MessageKey::StatusRunning, &p);
    assert_eq!(de_active, "de");
    assert!(!contains_cjk(&de_msg.localized));
    assert!(de_msg.localized.contains("Steuerungsebene"));

    let (_, de_fallback) = catalog.render("de-DE", MessageKey::ErrUnauthorized, &BTreeMap::new());
    assert!(de_fallback.localized.contains("Access denied"));

    // Arabic regional tag ar-SA resolves to ar pack and carries RTL direction in envelope
    let envelope = ResponseEnvelope::build(
        &catalog,
        "ar-SA",
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some("status".to_string()),
            retryable: false,
            facts: serde_json::json!({ "mode": "rule" }),
            message_key: MessageKey::StatusRunning,
            params: p.clone(),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: Some("auth failed with token=supersecret123 & key=abc".to_string()),
        },
    );
    assert_eq!(envelope.active_locale, "ar");
    assert_eq!(envelope.direction, TextDirection::Rtl);
    assert!(contains_arabic(&envelope.message));
    assert!(
        !envelope
            .diagnostic
            .as_deref()
            .unwrap()
            .contains("supersecret123")
    );
    assert_eq!(
        redact_sensitive("Bearer tok_xyz123 password=hunter2"),
        "Bearer [REDACTED] password=[REDACTED]"
    );

    // Invalid packs MUST be rejected (printf placeholder, mismatched placeholder, empty value)
    let bad_printf = catalog.load_pack_json("fr", r#"{"status.running": "Mode %s via %s"}"#);
    assert!(matches!(
        bad_printf,
        Err(PackError::PrintfPlaceholderForbidden { .. })
    ));

    let bad_ph = catalog.load_pack_json("fr", r#"{"status.running": "Mode {wrong_param}"}"#);
    assert!(matches!(bad_ph, Err(PackError::PlaceholderMismatch { .. })));

    let bad_empty = catalog.load_pack_json("fr", r#"{"status.running": "   "}"#);
    assert!(matches!(bad_empty, Err(PackError::EmptyValue { .. })));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn layer3_repo_root_26_locale_packs_load_and_rtl_verified() {
    let locales_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    assert!(
        locales_dir.join("manifest.json").is_file(),
        "repo root locales/manifest.json must exist"
    );

    let mut catalog = LocaleCatalog::new();
    let loaded = catalog
        .load_external_dir(&locales_dir)
        .expect("loading repo root locales/ must skip manifest.json and succeed with 0 errors");
    assert_eq!(
        loaded.len(),
        26,
        "expected all 26 locale packs to load, got {}: {loaded:?}",
        loaded.len()
    );
    assert!(
        !loaded.iter().any(|t| t.eq_ignore_ascii_case("manifest")),
        "manifest.json must be skipped by load_external_dir"
    );

    // Verify all 4 RTL packs are loaded and resolve to TextDirection::Rtl
    let rtl_packs = ["ar", "fa", "he", "ur"];
    for tag in rtl_packs {
        assert!(
            loaded.iter().any(|t| t == tag),
            "expected RTL pack '{tag}' to be loaded"
        );
        assert_eq!(
            direction_for(tag),
            TextDirection::Rtl,
            "pack '{tag}' must be RTL"
        );
    }
    let rtl_count = loaded
        .iter()
        .filter(|tag| direction_for(tag) == TextDirection::Rtl)
        .count();
    assert_eq!(rtl_count, 4, "expected exactly 4 RTL packs among 26 packs");

    // Verify every loaded pack renders StatusRunning cleanly without unresolved placeholders
    let p = params(&[("mode", "rule"), ("outbound", "direct")]);
    for tag in &loaded {
        let (active, msg) = catalog.render(tag, MessageKey::StatusRunning, &p);
        assert_eq!(&active, tag);
        assert!(
            !msg.localized.trim().is_empty(),
            "empty rendering for {tag}"
        );
        assert!(
            !msg.localized.contains('{'),
            "unresolved placeholder in {tag}: {}",
            msg.localized
        );
    }

    // Zero external competitor client brand names across ALL locale packs
    let forbidden_brands = [
        "clash",
        "shadowrocket",
        "surge",
        "sing-box",
        "v2ray",
        "mihomo",
        "quantumult",
        "stash",
        "nekobox",
        "hiddify",
    ];
    for entry in fs::read_dir(&locales_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("json")
            || path.file_name().and_then(|s| s.to_str()) == Some("manifest.json")
        {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap().to_ascii_lowercase();
        for brand in forbidden_brands {
            assert!(
                !text.contains(brand),
                "forbidden competitor brand '{brand}' leaked in {}",
                path.display()
            );
        }
    }
}
