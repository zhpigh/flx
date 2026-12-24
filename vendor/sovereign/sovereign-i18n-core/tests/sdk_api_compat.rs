//! v1.5 Public SDK API compatibility lock for `sovereign-i18n-core`.
//! Guarantees zero accidental breaking changes for all 5 sibling apps (`ori/emo/flx/mgo/sen`).

use sovereign_i18n_core::{
    detect_system_locale_from_candidates, format_template, translate, translate_for_code,
    validate_builtin_catalog, CoreLocale, I18nCatalog, Language, OverlayStrings, BUILTIN_ENTRIES,
    CORE_LOCALES, RESERVED_PUBLIC_PREFIXES, SOVEREIGN_APP_IDS, STANDARD_LANGUAGE_CODES,
    STANDARD_LANGUAGE_SPECS,
};

#[test]
fn sdk_api_compat_i18n_core_contract() {
    assert_eq!(CORE_LOCALES.len(), 4);
    assert_eq!(SOVEREIGN_APP_IDS.len(), 6);
    assert_eq!(STANDARD_LANGUAGE_CODES.len(), 13);
    assert_eq!(STANDARD_LANGUAGE_SPECS.len(), 13);
    assert!(!BUILTIN_ENTRIES.is_empty());
    assert!(!RESERVED_PUBLIC_PREFIXES.is_empty());

    let report = validate_builtin_catalog().expect("builtin catalog must be clean");
    assert!(report.builtin_key_count > 0);

    let detected = detect_system_locale_from_candidates(["ja_JP.UTF-8"]);
    assert_eq!(CoreLocale::from_tag(&detected), CoreLocale::Ja);
    assert_eq!(
        format_template("hello {name}", &[("name", "jvs")]),
        "hello jvs"
    );

    let mut cat = I18nCatalog::new(Language::System);
    assert_eq!(cat.language(), &Language::System);
    assert_eq!(cat.selector_options().len(), 13);
    cat.set_language(Language::En);
    assert!(!translate("zh-CN", "common.save").is_empty());
    assert!(!translate_for_code("fr", "common.save").is_empty());
    assert!(!cat.translate_for_active("common.save").is_empty());

    // App overlay cannot pollute reserved shared namespaces.
    let overlay = OverlayStrings::new("x", "x", "x", "x");
    assert!(cat.register_app_string("common.hijack", overlay).is_err());
}
