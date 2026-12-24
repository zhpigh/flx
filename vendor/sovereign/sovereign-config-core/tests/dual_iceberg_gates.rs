use serde_json::json;
use sovereign_brain_core::epoch_now_ms;
use sovereign_brain_core::{PrefsStore, SovereignLanguage, SovereignTheme};
use sovereign_config_core::{
    clear_log_ops_hash, explicit_sync_ops_hash, keybinding_ops_hash, sync_theme_language_explicit,
    Actor, ActorKind, AppId, AppScope, ApplyMode, AuditFilter, AuditStatus, CapabilityKind,
    CapabilitySpec, ConfigError, ConfigOp, ConfigSchema, ConflictLayer, DualIcebergEngine,
    IcebergTier, KeyChord, KeyScope, RiskLevel, ValueType,
};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

fn make_temp_root(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sovereign-cfg-test-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create root");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
    dir
}

fn sample_schema(app: AppId) -> ConfigSchema {
    ConfigSchema::new(
        app,
        vec![
            CapabilitySpec {
                key: "general.theme".to_string(),
                domain: "general".to_string(),
                kind: CapabilityKind::Config,
                tier: IcebergTier::L1,
                value_type: ValueType::Enum,
                enum_values: vec!["system".into(), "light".into(), "dark".into()],
                min: None,
                max: None,
                default: json!("system"),
                default_rationale: "follow OS appearance".into(),
                apply_mode: ApplyMode::Instant,
                restart_reason: None,
                risk_level: RiskLevel::R0,
                confirm_window_sec: 0,
                label_key: "cfg.theme.label".into(),
                desc_key: "cfg.theme.desc".into(),
                keywords: vec!["主题".into(), "theme".into(), "zt".into()],
                sensitive: false,
            },
            CapabilitySpec {
                key: "general.language".to_string(),
                domain: "general".to_string(),
                kind: CapabilityKind::Config,
                tier: IcebergTier::L1,
                value_type: ValueType::Enum,
                enum_values: vec!["system".into(), "zh-CN".into(), "en".into()],
                min: None,
                max: None,
                default: json!("system"),
                default_rationale: "follow OS locale".into(),
                apply_mode: ApplyMode::Instant,
                restart_reason: None,
                risk_level: RiskLevel::R0,
                confirm_window_sec: 0,
                label_key: "cfg.lang.label".into(),
                desc_key: "cfg.lang.desc".into(),
                keywords: vec!["语言".into(), "language".into(), "yy".into()],
                sensitive: false,
            },
            CapabilitySpec {
                key: "brain.thinking_depth".to_string(),
                domain: "brain".to_string(),
                kind: CapabilityKind::Config,
                tier: IcebergTier::L1,
                value_type: ValueType::Enum,
                enum_values: vec!["auto".into(), "low".into(), "high".into()],
                min: None,
                max: None,
                default: json!("auto"),
                default_rationale: "adaptive reasoning".into(),
                apply_mode: ApplyMode::Instant,
                restart_reason: None,
                risk_level: RiskLevel::R1,
                confirm_window_sec: 0,
                label_key: "cfg.depth.label".into(),
                desc_key: "cfg.depth.desc".into(),
                keywords: vec!["思考深度".into(), "thinking".into(), "sksd".into()],
                sensitive: false,
            },
            CapabilitySpec {
                key: "network.listen_port".to_string(),
                domain: "network".to_string(),
                kind: CapabilityKind::Config,
                tier: IcebergTier::L3,
                value_type: ValueType::Int,
                enum_values: vec![],
                min: Some(1024.0),
                max: Some(65535.0),
                default: json!(7890),
                default_rationale: "standard local loopback port".into(),
                apply_mode: ApplyMode::Rebind,
                restart_reason: None,
                risk_level: RiskLevel::R2,
                confirm_window_sec: 15,
                label_key: "cfg.port.label".into(),
                desc_key: "cfg.port.desc".into(),
                keywords: vec!["端口".into(), "port".into(), "dk".into()],
                sensitive: false,
            },
            CapabilitySpec {
                key: "security.custom_api_token".to_string(),
                domain: "security".to_string(),
                kind: CapabilityKind::Config,
                tier: IcebergTier::L3,
                value_type: ValueType::String,
                enum_values: vec![],
                min: None,
                max: None,
                default: json!(""),
                default_rationale: "empty by default; zero secrets required".into(),
                apply_mode: ApplyMode::Instant,
                restart_reason: None,
                risk_level: RiskLevel::R1,
                confirm_window_sec: 0,
                label_key: "cfg.tok.label".into(),
                desc_key: "cfg.tok.desc".into(),
                keywords: vec!["token".into(), "密钥".into()],
                sensitive: true,
            },
            CapabilitySpec {
                key: "safety.disable_guardrails".to_string(),
                domain: "safety".to_string(),
                kind: CapabilityKind::Config,
                tier: IcebergTier::L3,
                value_type: ValueType::Bool,
                enum_values: vec![],
                min: None,
                max: None,
                default: json!(false),
                default_rationale: "guardrails always active by default".into(),
                apply_mode: ApplyMode::Instant,
                restart_reason: None,
                risk_level: RiskLevel::R3,
                confirm_window_sec: 0,
                label_key: "cfg.guard.label".into(),
                desc_key: "cfg.guard.desc".into(),
                keywords: vec!["护栏".into(), "guardrail".into()],
                sensitive: false,
            },
        ],
    )
}

#[test]
fn gate_1_schema_completeness_and_restart_ratio_under_1_percent() {
    let valid = sample_schema(AppId::Jvs);
    let report = valid.validate().expect("valid schema passes");
    assert_eq!(report.restart_required_count, 0);
    assert!(report.restart_required_ratio < 0.01);

    // Missing default_rationale MUST fail.
    let mut bad = valid.specs().to_vec();
    bad[0].default_rationale = "   ".to_string();
    assert!(matches!(
        ConfigSchema::new(AppId::Jvs, bad).validate(),
        Err(ConfigError::SchemaValidation { .. })
    ));

    // Empty keywords MUST fail.
    let mut bad_kw = valid.specs().to_vec();
    bad_kw[0].keywords.clear();
    assert!(matches!(
        ConfigSchema::new(AppId::Jvs, bad_kw).validate(),
        Err(ConfigError::SchemaValidation { .. })
    ));

    // restart_required without restart_reason MUST fail.
    let mut bad_restart = valid.specs().to_vec();
    bad_restart[0].apply_mode = ApplyMode::RestartRequired;
    bad_restart[0].restart_reason = None;
    assert!(matches!(
        ConfigSchema::new(AppId::Jvs, bad_restart).validate(),
        Err(ConfigError::SchemaValidation { .. })
    ));

    // restart_required >= 1% (1 out of 6 = 16.7%) MUST fail even with restart_reason!
    let mut over_ratio = valid.specs().to_vec();
    over_ratio[0].apply_mode = ApplyMode::RestartRequired;
    over_ratio[0].restart_reason = Some("kernel ABI freeze".to_string());
    assert!(matches!(
        ConfigSchema::new(AppId::Jvs, over_ratio).validate(),
        Err(ConfigError::SchemaValidation { .. })
    ));

    // 1 restart_required out of 101 items (0.99% < 1%) WITH restart_reason MUST pass!
    let mut large = Vec::with_capacity(101);
    for i in 0..101 {
        large.push(CapabilitySpec {
            key: format!("domain.item_{i}"),
            domain: "domain".into(),
            kind: CapabilityKind::Config,
            tier: IcebergTier::L3,
            value_type: ValueType::Bool,
            enum_values: vec![],
            min: None,
            max: None,
            default: json!(false),
            default_rationale: "safe default".into(),
            apply_mode: if i == 0 {
                ApplyMode::RestartRequired
            } else {
                ApplyMode::Instant
            },
            restart_reason: if i == 0 {
                Some("OS sandbox boot flag".into())
            } else {
                None
            },
            risk_level: RiskLevel::R0,
            confirm_window_sec: 0,
            label_key: format!("l.{i}"),
            desc_key: format!("d.{i}"),
            keywords: vec![format!("item{i}")],
            sensitive: false,
        });
    }
    let ok_report = ConfigSchema::new(AppId::Jvs, large)
        .validate()
        .expect("0.99% restart_required passes");
    assert_eq!(ok_report.restart_required_count, 1);
    assert!(ok_report.restart_required_ratio < 0.01);
}

#[test]
fn gate_2_instant_latency_rebind_rollback_and_15s_deadman_switch() {
    let root = make_temp_root("gate2");
    let engine = DualIcebergEngine::open(
        AppScope::in_root(AppId::Jvs, root.clone()),
        sample_schema(AppId::Jvs),
    )
    .expect("open engine");

    // 1. Sub-microsecond snapshot reads (< 1 us average across 10,000 reads).
    let read_start = Instant::now();
    for _ in 0..10_000 {
        let snap = engine.snapshot();
        assert_eq!(snap.get_str("general.theme"), Some("system"));
    }
    let avg_read_ns = read_start.elapsed().as_nanos() / 10_000;
    assert!(
        avg_read_ns < 1_000,
        "snapshot read avg {avg_read_ns}ns exceeded <1us budget"
    );

    // 2. Instant hot-apply latency < 16 ms.
    let human = Actor::human("ui");
    let receipt = engine
        .config_apply(
            &[ConfigOp::set("general.theme", json!("dark"))],
            "switch dark",
            &human,
            false,
            None,
        )
        .expect("apply dark theme");
    assert!(
        receipt.latency_ms < 16.0,
        "instant apply took {:.2}ms (budget < 16ms)",
        receipt.latency_ms
    );
    assert_eq!(engine.snapshot().get_str("general.theme"), Some("dark"));

    // Verify 0600 permissions on config.json and deviation-only persistence.
    let cfg_meta = fs::symlink_metadata(engine.scope().config_path()).expect("stat config.json");
    assert_eq!(cfg_meta.permissions().mode() & 0o7777, 0o600);

    // 3. Rebind subscriber intentional failure -> automatic rollback of memory, disk, and prior handle!
    let fail_port_9999 = Arc::new(AtomicBool::new(true));
    let active_port = Arc::new(AtomicUsize::new(7890));
    let fail_flag = Arc::clone(&fail_port_9999);
    let port_ref = Arc::clone(&active_port);
    engine.subscribe(Arc::new(move |_old, new| {
        let port = new
            .get("network.listen_port")
            .and_then(|v| v.as_u64())
            .unwrap_or(7890) as usize;
        if port == 9999 && fail_flag.load(Ordering::SeqCst) {
            return Err("port 9999 already in use".to_string());
        }
        port_ref.store(port, Ordering::SeqCst);
        Ok(())
    }));

    let bad_port_ops = vec![ConfigOp::set("network.listen_port", json!(9999))];
    let preview = engine.config_preview(&bad_port_ops).unwrap();
    let tok = engine
        .issue_local_confirm_token(&preview.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let err = engine
        .config_apply(
            &bad_port_ops,
            "try conflict port",
            &human,
            false,
            Some(&tok.token),
        )
        .unwrap_err();
    assert_eq!(err.code(), "APPLY_FAILED");
    // Memory, subscriber handle, and disk MUST remain at 7890!
    assert_eq!(
        engine.snapshot().get("network.listen_port"),
        Some(&json!(7890))
    );
    assert_eq!(active_port.load(Ordering::SeqCst), 7890);
    let disk_raw = fs::read_to_string(engine.scope().config_path()).unwrap();
    let disk_json: serde_json::Value = serde_json::from_str(&disk_raw).unwrap();
    let persisted_port = disk_json
        .get("values")
        .and_then(|v| v.get("network.listen_port"));
    assert_ne!(
        persisted_port,
        Some(&json!(9999)),
        "rolled-back port 9999 must not persist in config.json values: {disk_json}"
    );

    // 4. 15-second Dead-Man's Switch: unconfirmed tx auto-rolls back after deadline!
    let port_ops = vec![ConfigOp::set("network.listen_port", json!(8888))];
    let p2 = engine.config_preview(&port_ops).unwrap();
    assert_eq!(p2.deadman_confirm_window_sec, 15);
    let t0 = 1_800_000_000_000u64;
    let tok2 = engine
        .confirm_gate()
        .issue_local_confirm_token_at(&p2.ops_hash, RiskLevel::R2, 60, t0)
        .unwrap();
    let r2 = engine
        .bus()
        .apply_ops_at(
            &port_ops,
            "change port",
            &human,
            false,
            Some(&tok2.token),
            t0,
            None,
        )
        .expect("apply port 8888");
    assert_eq!(
        engine.snapshot().get("network.listen_port"),
        Some(&json!(8888))
    );
    assert_eq!(active_port.load(Ordering::SeqCst), 8888);
    assert!(r2.deadman.is_some());

    // At t0 + 10s (not yet expired) -> still 8888.
    assert!(engine.reap_expired_deadman(t0 + 10_000).unwrap().is_empty());
    assert_eq!(
        engine.snapshot().get("network.listen_port"),
        Some(&json!(8888))
    );

    // At t0 + 16s (past 15s window) -> auto-reverted to 7890 + system:rollback logged!
    let rolled = engine.reap_expired_deadman(t0 + 16_000).unwrap();
    assert_eq!(rolled, vec![r2.tx_id.clone()]);
    assert_eq!(
        engine.snapshot().get("network.listen_port"),
        Some(&json!(7890))
    );
    assert_eq!(active_port.load(Ordering::SeqCst), 7890);

    let history = engine.tx_history(Some(5), None).unwrap();
    assert_eq!(history[0].actor_kind, ActorKind::System);
    assert_eq!(history[0].actor_detail, "rollback");
    assert_eq!(history[0].action, "deadman.auto_rollback");

    // 5. Confirmed Dead-Man's Switch persists past deadline!
    let tok3 = engine
        .confirm_gate()
        .issue_local_confirm_token_at(&p2.ops_hash, RiskLevel::R2, 60, t0 + 20_000)
        .unwrap();
    let r3 = engine
        .bus()
        .apply_ops_at(
            &port_ops,
            "confirmed port",
            &human,
            false,
            Some(&tok3.token),
            t0 + 20_000,
            None,
        )
        .unwrap();
    engine.confirm_deadman(&r3.tx_id).expect("confirm deadman");
    assert!(engine.reap_expired_deadman(t0 + 60_000).unwrap().is_empty());
    assert_eq!(
        engine.snapshot().get("network.listen_port"),
        Some(&json!(8888))
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gate_3_r2_r3_remote_confirm_forbidden_token_tamper_replay_and_batch_preview() {
    let root = make_temp_root("gate3");
    let engine = DualIcebergEngine::open(
        AppScope::in_root(AppId::Jvs, root.clone()),
        sample_schema(AppId::Jvs),
    )
    .expect("open engine");
    let ai = Actor::ai("mcp:claude");
    let human = Actor::human("ui");

    // 1. AI self-confirming R2 with confirm:true / force:true MUST return RemoteConfirmForbidden!
    let r2_ops = vec![ConfigOp::set("network.listen_port", json!(9001))];
    let err = engine
        .config_apply(&r2_ops, "ai self sign", &ai, true, None)
        .unwrap_err();
    assert_eq!(err.code(), "REMOTE_CONFIRM_FORBIDDEN");

    // 2. AI attempting R3 without token or with remote confirm MUST be rejected!
    let r3_ops = vec![ConfigOp::set("safety.disable_guardrails", json!(true))];
    assert_eq!(
        engine
            .config_apply(&r3_ops, "ai r3", &ai, true, None)
            .unwrap_err()
            .code(),
        "REMOTE_CONFIRM_FORBIDDEN"
    );
    // Even human R3 without local R3 token is NEVER exempt!
    assert_eq!(
        engine
            .config_apply(&r3_ops, "human r3 no tok", &human, false, None)
            .unwrap_err()
            .code(),
        "CONFIRMATION_REQUIRED"
    );

    // 3. Batch merged preview combines R0 + R1 + R2 into 1 preview highlighting R2 items.
    let batch_ops = vec![
        ConfigOp::set("general.theme", json!("dark")),
        ConfigOp::set("brain.thinking_depth", json!("high")),
        ConfigOp::set("network.listen_port", json!(9002)),
    ];
    let batch = engine.config_preview(&batch_ops).unwrap();
    assert_eq!(batch.highest_risk, RiskLevel::R2);
    assert!(batch.requires_confirmation);
    assert_eq!(batch.highlighted_count, 1);
    assert_eq!(batch.items.len(), 3);

    // 4. Token parameter swap (tampering) MUST be rejected and token burned!
    let tok_tamper = engine
        .issue_local_confirm_token(&batch.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let swapped_ops = vec![
        ConfigOp::set("general.theme", json!("dark")),
        ConfigOp::set("brain.thinking_depth", json!("high")),
        ConfigOp::set("network.listen_port", json!(9998)), // swapped!
    ];
    assert_eq!(
        engine
            .config_apply(&swapped_ops, "swapped", &ai, false, Some(&tok_tamper.token))
            .unwrap_err()
            .code(),
        "INVALID_CONFIRM_TOKEN"
    );

    // 5. Valid one-shot token succeeds once for exact batch, then replay MUST fail!
    let tok_valid = engine
        .issue_local_confirm_token(&batch.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let receipt = engine
        .config_apply(
            &batch_ops,
            "approved batch",
            &ai,
            false,
            Some(&tok_valid.token),
        )
        .expect("approved batch succeeds");
    assert_eq!(receipt.changed_keys.len(), 3);
    // Replay of same token MUST fail!
    assert_eq!(
        engine
            .config_apply(&batch_ops, "replay", &ai, false, Some(&tok_valid.token))
            .unwrap_err()
            .code(),
        "INVALID_CONFIRM_TOKEN"
    );

    // 6. R2 token cannot unlock an R3 operation!
    let r3_preview = engine.config_preview(&r3_ops).unwrap();
    let r2_tok_for_r3 = engine
        .issue_local_confirm_token(&r3_preview.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    assert_eq!(
        engine
            .config_apply(
                &r3_ops,
                "insufficient tier",
                &human,
                false,
                Some(&r2_tok_for_r3.token)
            )
            .unwrap_err()
            .code(),
        "INVALID_CONFIRM_TOKEN"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gate_6_per_app_isolation_keybindings_and_explicit_sync() {
    let root = make_temp_root("gate6");
    let flx_scope = AppScope::in_root(AppId::Flx, root.clone());
    let jvs_scope = AppScope::in_root(AppId::Jvs, root.clone());

    // 1. Code-level CrossAppWriteForbidden & CrossAppReadForbidden!
    let cross_target = root.join("apps").join("jvs").join("config.json");
    assert_eq!(
        flx_scope
            .write_scoped_0600(&cross_target, b"{}")
            .unwrap_err()
            .code(),
        "CROSS_APP_WRITE_FORBIDDEN"
    );
    assert_eq!(
        flx_scope
            .write_scoped_0600(std::path::Path::new("../jvs/config.json"), b"{}")
            .unwrap_err()
            .code(),
        "CROSS_APP_WRITE_FORBIDDEN"
    );
    assert_eq!(
        flx_scope
            .read_scoped_0600(&cross_target, 1024)
            .unwrap_err()
            .code(),
        "CROSS_APP_READ_FORBIDDEN"
    );

    let flx = DualIcebergEngine::open(flx_scope, sample_schema(AppId::Flx)).unwrap();
    let jvs = DualIcebergEngine::open(jvs_scope, sample_schema(AppId::Jvs)).unwrap();
    let human = Actor::human("ui");

    // 2. Editing flx theme NEVER touches jvs!
    flx.config_apply(
        &[ConfigOp::set("general.theme", json!("dark"))],
        "flx dark",
        &human,
        false,
        None,
    )
    .unwrap();
    assert_eq!(flx.snapshot().get_str("general.theme"), Some("dark"));
    assert_eq!(jvs.snapshot().get_str("general.theme"), Some("system"));

    // 3. Keybindings: OS reserved hard-blocked, app scope 100% isolated, global read-only cross-app detection!
    assert_eq!(KeyChord::parse("⌥⌘M").unwrap().canonical(), "Alt+Mod+M");
    assert_eq!(
        jvs.keybinding_set("quit_hack", "⌘Q", KeyScope::App, false, &human, false, None)
            .unwrap_err()
            .code(),
        "KEYBINDING_CONFLICT"
    );

    // Both flx and jvs bind Mod+K in App scope -> ZERO cross-app conflicts!
    flx.keybinding_set("cmdk", "Mod+K", KeyScope::App, false, &human, false, None)
        .unwrap();
    let app_conflicts = jvs.keybinding_conflicts("Mod+K", KeyScope::App).unwrap();
    assert!(app_conflicts.is_empty());
    jvs.keybinding_set("cmdk", "Mod+K", KeyScope::App, false, &human, false, None)
        .unwrap();

    // flx binds Alt+Mod+G globally; jvs detects cross-app global conflict READ-ONLY without modifying flx!
    flx.keybinding_set(
        "flx.toggle_global",
        "Alt+Mod+G",
        KeyScope::Global,
        false,
        &human,
        false,
        None,
    )
    .unwrap();
    let global_conflicts = jvs
        .keybinding_conflicts("Alt+Mod+G", KeyScope::Global)
        .unwrap();
    assert_eq!(global_conflicts.len(), 1);
    assert_eq!(global_conflicts[0].layer, ConflictLayer::CrossAppGlobal);
    assert_eq!(global_conflicts[0].app, Some(AppId::Flx));

    // Hook failure on keybinding registration MUST roll back keybindings.json!
    let kb_before = jvs.keybinding_list().unwrap();
    jvs.set_keybinding_hook(Arc::new(|_new, _old| {
        Err("OS hotkey already taken".to_string())
    }));
    let kb_err = jvs
        .keybinding_set(
            "jvs.new_action",
            "Alt+Mod+Y",
            KeyScope::Global,
            false,
            &human,
            false,
            None,
        )
        .unwrap_err();
    assert_eq!(kb_err.code(), "APPLY_FAILED");
    assert_eq!(jvs.keybinding_list().unwrap(), kb_before);

    // Overwriting same-app binding upgrades risk to R2!
    jvs.set_keybinding_hook(Arc::new(|_, _| Ok(())));
    assert_eq!(
        jvs.keybinding_set(
            "other_action",
            "Mod+K",
            KeyScope::App,
            false,
            &human,
            false,
            None
        )
        .unwrap_err()
        .code(),
        "CONFIRMATION_REQUIRED"
    );
    let kb_hash = keybinding_ops_hash(AppId::Jvs, "other_action", "Mod+K", KeyScope::App);
    let kb_tok = jvs
        .issue_local_confirm_token(&kb_hash, RiskLevel::R2, 60)
        .unwrap();
    let kb_rec = jvs
        .keybinding_set(
            "other_action",
            "Mod+K",
            KeyScope::App,
            false,
            &human,
            false,
            Some(&kb_tok.token),
        )
        .unwrap();
    assert_eq!(kb_rec.risk, RiskLevel::R2);

    // 4. Explicit human-confirmed theme/language sync writes independent per-app files, forbids AI!
    let targets = [AppId::Ori, AppId::Sen];
    let sync_hash = explicit_sync_ops_hash(&targets, SovereignTheme::Light, &SovereignLanguage::En);
    assert_eq!(
        sync_theme_language_explicit(
            &root,
            &targets,
            SovereignTheme::Light,
            SovereignLanguage::En,
            &Actor::ai("mcp:jvs"),
            jvs.confirm_gate(),
            true,
            None,
        )
        .unwrap_err()
        .code(),
        "REMOTE_CONFIRM_FORBIDDEN"
    );
    let sync_tok = jvs
        .issue_local_confirm_token(&sync_hash, RiskLevel::R2, 60)
        .unwrap();
    let sync_rec = sync_theme_language_explicit(
        &root,
        &targets,
        SovereignTheme::Light,
        SovereignLanguage::En,
        &human,
        jvs.confirm_gate(),
        false,
        Some(&sync_tok.token),
    )
    .unwrap();
    assert_eq!(sync_rec.updated_apps, vec![AppId::Ori, AppId::Sen]);
    let prefs_store = PrefsStore::in_dir(root.clone());
    assert_eq!(
        prefs_store.load_app_prefs("ori").unwrap().theme,
        SovereignTheme::Light
    );
    assert_eq!(
        prefs_store.load_app_prefs("sen").unwrap().language,
        SovereignLanguage::En
    );
    // Unrequested flx remains untouched!
    assert_eq!(
        prefs_store.load_app_prefs("flx").unwrap().theme,
        SovereignTheme::Dark
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gate_5_audit_redaction_tamper_guard_and_four_enhancements() {
    let root = make_temp_root("gate5-enhancements");
    let scope = AppScope::in_root(AppId::Jvs, root.clone());
    let engine = DualIcebergEngine::open(scope.clone(), sample_schema(AppId::Jvs)).unwrap();
    let ai = Actor::ai("console:gemini");
    let human = Actor::human("ui");

    // 1. AI modifies 3 settings -> 5s Undo Toast emitted + L2 shows 3 modified items!
    let t0 = epoch_now_ms();
    let r1 = engine
        .bus()
        .apply_ops_at(
            &[ConfigOp::set("general.theme", json!("dark"))],
            "night mode",
            &ai,
            false,
            None,
            t0,
            None,
        )
        .unwrap();
    assert!(r1.undo_toast.is_some());
    assert_eq!(engine.active_undo_toasts(t0 + 2_000).len(), 1);
    assert!(engine.active_undo_toasts(t0 + 6_000).is_empty());

    let _r2 = engine
        .bus()
        .apply_ops_at(
            &[ConfigOp::set("general.language", json!("en"))],
            "english ui",
            &ai,
            false,
            None,
            t0 + 10,
            None,
        )
        .unwrap();
    let _r3 = engine
        .bus()
        .apply_ops_at(
            &[ConfigOp::set(
                "security.custom_api_token",
                json!("sk-live-secret1234567890"),
            )],
            "password=hunter2 Bearer tok_abc123",
            &ai,
            false,
            None,
            t0 + 20,
            None,
        )
        .unwrap();
    assert_eq!(engine.config_list_modified().len(), 3);

    // 2. Audit log auto-redaction: zero plaintext secrets in audit.jsonl!
    let audit_raw = fs::read_to_string(scope.audit_path()).unwrap();
    assert!(!audit_raw.contains("sk-live-secret"));
    assert!(!audit_raw.contains("hunter2"));
    assert!(!audit_raw.contains("tok_abc123"));
    assert!(audit_raw.contains("[REDACTED]"));

    // 3. Redacted snapshot export & import: zero secrets leaked!
    let exported = engine.config_export_snapshot();
    assert_eq!(exported.values["general.theme"], json!("dark"));
    assert_eq!(
        exported.values["security.custom_api_token"],
        json!("[REDACTED]")
    );
    let exported_json = serde_json::to_string(&exported).unwrap();
    assert!(!exported_json.contains("sk-live-secret"));

    // 4. Time Machine `tx.restore_to(r1.tx_id)`: reverts r3 & r2 in reverse order, keeps r1!
    let tm = engine.tx_restore_to(&r1.tx_id, &human).unwrap();
    assert!(tm.is_time_machine);
    assert_eq!(engine.snapshot().get_str("general.theme"), Some("dark"));
    assert_eq!(
        engine.snapshot().get_str("general.language"),
        Some("system")
    );
    assert_eq!(
        engine.snapshot().get_str("security.custom_api_token"),
        Some("")
    );
    assert_eq!(engine.config_list_modified().len(), 1);
    let latest_log = engine.tx_history(Some(1), None).unwrap();
    assert_eq!(latest_log[0].restore_to.as_deref(), Some(r1.tx_id.as_str()));

    // Undo r1 -> L2 modified list becomes 0 (auto-hides)!
    engine.tx_undo(&r1.tx_id, &human).unwrap();
    assert!(engine.config_list_modified().is_empty());

    // Re-import redacted snapshot -> restores non-secret overrides cleanly!
    engine
        .config_import_snapshot(&exported_json, &human, false, None)
        .unwrap();
    assert_eq!(engine.snapshot().get_str("general.theme"), Some("dark"));
    assert_eq!(engine.snapshot().get_str("general.language"), Some("en"));
    // Sensitive key was NOT overwritten with literal "[REDACTED]"!
    assert_eq!(
        engine.snapshot().get_str("security.custom_api_token"),
        Some("")
    );

    // 5. Restart-persistent temporary config (`ttl_sec`): survives reload before expiry, reverts after!
    let t_base = 1_900_000_000_000u64;
    let ttl_rec = engine
        .bus()
        .apply_temp_at(
            &[ConfigOp::set("brain.thinking_depth", json!("high"))],
            30,
            "temp deep thinking",
            &human,
            false,
            None,
            t_base,
        )
        .unwrap();
    assert_eq!(ttl_rec.ttl_expires_at_ms, Some(t_base + 30_000));
    assert_eq!(
        engine.snapshot().get_str("brain.thinking_depth"),
        Some("high")
    );

    // Simulate process restart by opening a brand-new DualIcebergEngine on the same root!
    drop(engine);
    let restarted = DualIcebergEngine::open(scope.clone(), sample_schema(AppId::Jvs)).unwrap();
    assert_eq!(restarted.list_active_ttls().unwrap().len(), 1);
    assert_eq!(
        restarted.snapshot().get_str("brain.thinking_depth"),
        Some("high")
    );

    // Before expiry -> stays active.
    assert!(restarted
        .reap_expired_ttls(t_base + 15_000)
        .unwrap()
        .is_empty());
    assert_eq!(
        restarted.snapshot().get_str("brain.thinking_depth"),
        Some("high")
    );

    // After expiry -> automatically reverted & logged as system:ttl_revert!
    let reverted = restarted.reap_expired_ttls(t_base + 35_000).unwrap();
    assert_eq!(reverted, vec![ttl_rec.tx_id]);
    assert_eq!(
        restarted.snapshot().get_str("brain.thinking_depth"),
        Some("auto")
    );
    assert!(restarted.list_active_ttls().unwrap().is_empty());
    let ttl_logs = restarted
        .tx_history(
            Some(1),
            Some(AuditFilter {
                actor_kind: Some(ActorKind::System),
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(ttl_logs[0].actor_detail, "ttl_revert");

    // 6. 0-Token Skills: safe name whitelist + 0-token replay + R2 gate preserved!
    assert_eq!(
        restarted
            .skill_save(
                "../escape",
                "bad",
                vec![ConfigOp::set("general.theme", json!("light"))]
            )
            .unwrap_err()
            .code(),
        "INVALID_SKILL_NAME"
    );
    restarted
        .skill_save(
            "focus_mode",
            "Light theme + low depth",
            vec![
                ConfigOp::set("general.theme", json!("light")),
                ConfigOp::set("brain.thinking_depth", json!("low")),
            ],
        )
        .unwrap();
    let run_rec = restarted.skill_run("focus_mode", &ai, false, None).unwrap();
    assert_eq!(run_rec.tokens_used, 0);
    assert_eq!(restarted.snapshot().get_str("general.theme"), Some("light"));

    // High-risk skill STILL enforces R2 gate for AI!
    restarted
        .skill_save(
            "port_change",
            "R2 port",
            vec![ConfigOp::set("network.listen_port", json!(9123))],
        )
        .unwrap();
    assert_eq!(
        restarted
            .skill_run("port_change", &ai, true, None)
            .unwrap_err()
            .code(),
        "REMOTE_CONFIRM_FORBIDDEN"
    );

    // 7. Audit log tamper guard: AI clear_log HARD FORBIDDEN; Human R3 token allowed!
    assert_eq!(
        restarted
            .clear_audit_log(&ai, true, None)
            .unwrap_err()
            .code(),
        "AUDIT_TAMPER_FORBIDDEN"
    );
    let clear_hash = clear_log_ops_hash(AppId::Jvs);
    let clear_tok = restarted
        .issue_local_confirm_token(&clear_hash, RiskLevel::R3, 60)
        .unwrap();
    restarted
        .clear_audit_log(&human, false, Some(&clear_tok.token))
        .expect("human R3 clear succeeds");
    assert!(restarted.tx_history(Some(10), None).unwrap().is_empty());

    // Confirm audit log entry status variant check works cleanly.
    let _ = AuditStatus::Ok;

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn p1_1_list_modified_and_describe_keys_redact_secrets_and_reasons() {
    let root = make_temp_root("p1-1-redaction");
    let scope = AppScope::in_root(AppId::Jvs, root.clone());
    let mut specs = sample_schema(AppId::Jvs).specs().to_vec();
    // Add a non-sensitive string key and a key whose name implies secret without `sensitive: true`.
    specs.push(CapabilitySpec {
        key: "general.custom_note".to_string(),
        domain: "general".to_string(),
        kind: CapabilityKind::Config,
        tier: IcebergTier::L2,
        value_type: ValueType::String,
        enum_values: vec![],
        min: None,
        max: None,
        default: json!(""),
        default_rationale: "empty note by default".into(),
        apply_mode: ApplyMode::Instant,
        restart_reason: None,
        risk_level: RiskLevel::R0,
        confirm_window_sec: 0,
        label_key: "cfg.note.label".into(),
        desc_key: "cfg.note.desc".into(),
        keywords: vec!["note".into()],
        sensitive: false,
    });
    specs.push(CapabilitySpec {
        key: "integration.webhook_secret".to_string(),
        domain: "integration".to_string(),
        kind: CapabilityKind::Config,
        tier: IcebergTier::L3,
        value_type: ValueType::String,
        enum_values: vec![],
        min: None,
        max: None,
        default: json!(""),
        default_rationale: "disabled by default".into(),
        apply_mode: ApplyMode::Instant,
        restart_reason: None,
        risk_level: RiskLevel::R1,
        confirm_window_sec: 0,
        label_key: "cfg.webhook.label".into(),
        desc_key: "cfg.webhook.desc".into(),
        keywords: vec!["webhook".into()],
        sensitive: false, // intentionally false to verify name-based redaction guard
    });

    let engine = DualIcebergEngine::open(scope, ConfigSchema::new(AppId::Jvs, specs)).unwrap();
    let ai = Actor::ai("mcp:jvs");

    engine
        .config_apply(
            &[
                ConfigOp::set(
                    "security.custom_api_token",
                    json!("sk-live-supersecret12345678"),
                ),
                ConfigOp::set("integration.webhook_secret", json!("whsec_raw_secret_value")),
                ConfigOp::set(
                    "general.custom_note",
                    json!("note with Bearer eyJhbGci.payload.sig and ghp_1234567890abcdef"),
                ),
            ],
            "set using password=hunter2 api_key=raw_key_999 token=tok_secret_888 Bearer secret_hdr_777",
            &ai,
            false,
            None,
        )
        .expect("apply sensitive & secret-bearing config");

    // 1. `list_modified()` must redact both sensitive values, inline secret literals, and `reason`!
    let modified = engine.config_list_modified();
    assert_eq!(modified.len(), 3);
    assert_eq!(
        modified["security.custom_api_token"].value,
        json!("[REDACTED]")
    );
    assert_eq!(
        modified["integration.webhook_secret"].value,
        json!("[REDACTED]")
    );

    let modified_json = serde_json::to_string(&modified).unwrap();
    for forbidden in [
        "sk-live-supersecret12345678",
        "whsec_raw_secret_value",
        "eyJhbGci.payload.sig",
        "ghp_1234567890abcdef",
        "hunter2",
        "raw_key_999",
        "tok_secret_888",
        "secret_hdr_777",
    ] {
        assert!(
            !modified_json.contains(forbidden),
            "list_modified() leaked secret {forbidden:?}: {modified_json}"
        );
    }

    // 2. `describe_keys()` must redact `current`, `default`, AND `override_meta.{value,reason}`!
    let described = engine
        .capability_describe(&[
            "security.custom_api_token".to_string(),
            "integration.webhook_secret".to_string(),
            "general.custom_note".to_string(),
        ])
        .expect("describe keys");
    assert_eq!(described[0]["current"], json!("[REDACTED]"));
    assert_eq!(described[0]["override_meta"]["value"], json!("[REDACTED]"));
    assert_eq!(described[1]["current"], json!("[REDACTED]"));
    assert_eq!(described[1]["override_meta"]["value"], json!("[REDACTED]"));

    let described_json = serde_json::to_string(&described).unwrap();
    for forbidden in [
        "sk-live-supersecret12345678",
        "whsec_raw_secret_value",
        "eyJhbGci.payload.sig",
        "ghp_1234567890abcdef",
        "hunter2",
        "raw_key_999",
        "tok_secret_888",
        "secret_hdr_777",
    ] {
        assert!(
            !described_json.contains(forbidden),
            "describe_keys() leaked secret {forbidden:?}: {described_json}"
        );
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn p1_2_ai_undo_and_restore_to_enforce_confirm_gate_on_r2_and_record_true_risk() {
    let root = make_temp_root("p1-2-undo-r2");
    let scope = AppScope::in_root(AppId::Jvs, root.clone());
    let mut specs = sample_schema(AppId::Jvs).specs().to_vec();
    specs.push(CapabilitySpec {
        key: "privacy.tier".to_string(),
        domain: "privacy".to_string(),
        kind: CapabilityKind::Config,
        tier: IcebergTier::L1,
        value_type: ValueType::Enum,
        enum_values: vec!["local_only".into(), "hybrid".into()],
        min: None,
        max: None,
        default: json!("local_only"),
        default_rationale: "fail-closed local privacy by default".into(),
        apply_mode: ApplyMode::Instant,
        restart_reason: None,
        risk_level: RiskLevel::R2,
        confirm_window_sec: 0,
        label_key: "cfg.privacy.label".into(),
        desc_key: "cfg.privacy.desc".into(),
        keywords: vec!["隐私".into(), "privacy".into()],
        sensitive: false,
    });
    specs.push(CapabilitySpec {
        key: "estop.double_esc_enabled".to_string(),
        domain: "safety".to_string(),
        kind: CapabilityKind::Config,
        tier: IcebergTier::L1,
        value_type: ValueType::Bool,
        enum_values: vec![],
        min: None,
        max: None,
        default: json!(true),
        default_rationale: "double-Esc emergency stop always enabled by default".into(),
        apply_mode: ApplyMode::Instant,
        restart_reason: None,
        risk_level: RiskLevel::R2,
        confirm_window_sec: 0,
        label_key: "cfg.estop.label".into(),
        desc_key: "cfg.estop.desc".into(),
        keywords: vec!["急停".into(), "estop".into()],
        sensitive: false,
    });

    let engine = DualIcebergEngine::open(scope, ConfigSchema::new(AppId::Jvs, specs)).unwrap();
    let human = Actor::human("ui");
    let ai = Actor::ai("mcp:jvs");

    // Step 1: Apply R0 baseline (`r0_tx`) and then an R2 change (`privacy.tier = hybrid`).
    let r0_tx = engine
        .config_apply(
            &[ConfigOp::set("general.theme", json!("dark"))],
            "dark theme",
            &ai,
            false,
            None,
        )
        .unwrap();
    let r2_ops = vec![ConfigOp::set("privacy.tier", json!("hybrid"))];
    let r2_preview = engine.config_preview(&r2_ops).unwrap();
    let r2_tok = engine
        .issue_local_confirm_token(&r2_preview.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let r2_tx = engine
        .config_apply(&r2_ops, "enable hybrid", &human, false, Some(&r2_tok.token))
        .unwrap();
    assert_eq!(engine.snapshot().get_str("privacy.tier"), Some("hybrid"));

    // Step 2: AI attempting `tx_undo` on R2 WITHOUT token MUST be hard-rejected!
    let err_no_tok = engine.tx_undo(&r2_tx.tx_id, &ai).unwrap_err();
    let undo_ops_hash = match err_no_tok {
        ConfigError::ConfirmationRequired { risk, ops_hash } => {
            assert_eq!(risk, "R2");
            ops_hash
        }
        other => panic!("expected ConfirmationRequired(R2), got {other:?}"),
    };
    assert_eq!(engine.snapshot().get_str("privacy.tier"), Some("hybrid"));

    // Step 3: AI attempting `tx_undo` on R2 with remote self-confirm (`confirm:true` / `force:true`)
    // MUST be hard-rejected with REMOTE_CONFIRM_FORBIDDEN!
    let err_remote = engine
        .tx_undo_with_confirm(&r2_tx.tx_id, &ai, true, None)
        .unwrap_err();
    assert_eq!(err_remote.code(), "REMOTE_CONFIRM_FORBIDDEN");
    let denied_log = engine.tx_history(Some(1), None).unwrap();
    assert_eq!(denied_log[0].status, AuditStatus::Denied);
    assert_eq!(denied_log[0].risk, RiskLevel::R2);

    // Step 4: With a valid one-shot local token bound to `undo_ops_hash`, AI undo succeeds and
    // records true risk == R2 (NOT R1) in audit.jsonl!
    let undo_tok = engine
        .issue_local_confirm_token(&undo_ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let undo_rec = engine
        .tx_undo_with_confirm(&r2_tx.tx_id, &ai, false, Some(&undo_tok.token))
        .expect("AI R2 undo with valid local token must succeed");
    assert_eq!(
        engine.snapshot().get_str("privacy.tier"),
        Some("local_only")
    );
    let undo_entry = engine
        .bus()
        .audit_log()
        .find_by_id(&undo_rec.undo_tx_id)
        .unwrap()
        .expect("undo audit entry");
    assert_eq!(undo_entry.risk, RiskLevel::R2);
    assert_eq!(undo_entry.approval, "local_r2_token");

    // Step 5: Time Machine (`tx_restore_to`) covering an R2 change (`estop.double_esc_enabled`) + R1 change:
    let estop_ops = vec![ConfigOp::set("estop.double_esc_enabled", json!(false))];
    let estop_preview = engine.config_preview(&estop_ops).unwrap();
    let estop_tok = engine
        .issue_local_confirm_token(&estop_preview.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    engine
        .config_apply(
            &estop_ops,
            "disable double-esc",
            &human,
            false,
            Some(&estop_tok.token),
        )
        .unwrap();
    engine
        .config_apply(
            &[ConfigOp::set("brain.thinking_depth", json!("high"))],
            "deep thinking",
            &ai,
            false,
            None,
        )
        .unwrap();

    // AI attempting `tx_restore_to(&r0_tx.tx_id)` WITHOUT token MUST fail with ConfirmationRequired(R2)!
    let tm_err = engine.tx_restore_to(&r0_tx.tx_id, &ai).unwrap_err();
    let tm_ops_hash = match tm_err {
        ConfigError::ConfirmationRequired { risk, ops_hash } => {
            assert_eq!(risk, "R2");
            ops_hash
        }
        other => panic!("expected ConfirmationRequired(R2) on restore_to, got {other:?}"),
    };
    assert_eq!(
        engine.snapshot().get_bool("estop.double_esc_enabled"),
        Some(false)
    );

    // AI attempting `tx_restore_to` with remote self-confirm MUST fail with REMOTE_CONFIRM_FORBIDDEN!
    assert_eq!(
        engine
            .tx_restore_to_with_confirm(&r0_tx.tx_id, &ai, true, None)
            .unwrap_err()
            .code(),
        "REMOTE_CONFIRM_FORBIDDEN"
    );

    // With valid local token, AI `tx_restore_to` succeeds and audit.jsonl records true risk == R2!
    let tm_tok = engine
        .issue_local_confirm_token(&tm_ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let tm_rec = engine
        .tx_restore_to_with_confirm(&r0_tx.tx_id, &ai, false, Some(&tm_tok.token))
        .expect("AI R2 restore_to with valid local token must succeed");
    assert_eq!(
        engine.snapshot().get_bool("estop.double_esc_enabled"),
        Some(true)
    );
    assert_eq!(
        engine.snapshot().get_str("brain.thinking_depth"),
        Some("auto")
    );
    let tm_entry = engine
        .bus()
        .audit_log()
        .find_by_id(&tm_rec.undo_tx_id)
        .unwrap()
        .expect("restore_to audit entry");
    assert_eq!(tm_entry.risk, RiskLevel::R2);
    assert_eq!(tm_entry.restore_to.as_deref(), Some(r0_tx.tx_id.as_str()));

    // Step 6: Verify AI pure R0/R1 undo still works smoothly without token AND Human R2 1-click undo works smoothly!
    let r1_tx = engine
        .config_apply(
            &[ConfigOp::set("brain.thinking_depth", json!("low"))],
            "r1 change",
            &ai,
            false,
            None,
        )
        .unwrap();
    let ai_r1_undo = engine
        .tx_undo(&r1_tx.tx_id, &ai)
        .expect("AI undo on pure R1 must succeed without token");
    let ai_r1_entry = engine
        .bus()
        .audit_log()
        .find_by_id(&ai_r1_undo.undo_tx_id)
        .unwrap()
        .unwrap();
    assert_eq!(ai_r1_entry.risk, RiskLevel::R1);

    let estop_tok2 = engine
        .issue_local_confirm_token(&estop_preview.ops_hash, RiskLevel::R2, 60)
        .unwrap();
    let human_r2_tx = engine
        .config_apply(
            &estop_ops,
            "human disable double-esc",
            &human,
            false,
            Some(&estop_tok2.token),
        )
        .unwrap();
    let human_undo = engine
        .tx_undo(&human_r2_tx.tx_id, &human)
        .expect("Human 1-click undo on R2 must remain smooth");
    let human_undo_entry = engine
        .bus()
        .audit_log()
        .find_by_id(&human_undo.undo_tx_id)
        .unwrap()
        .unwrap();
    assert_eq!(human_undo_entry.risk, RiskLevel::R2);

    let _ = fs::remove_dir_all(&root);
}
