use sovereign_brain_core::{
    apply_cloud_endpoint_update, build_cloud_endpoint, canonical_brand_icon_id, cloud_presets,
    detect_deprecated_and_suggest, ensure_dir_0700, generate_lease_id, generate_share_code,
    harness_specs, infer_model_capabilities, infer_supports_reasoning, parse_anthropic_models_json,
    parse_gemini_models_json, parse_openai_models_json, record_rate_limit,
    refresh_expired_cooldowns, validate_cloud_base_url, validate_model_name,
    validate_safe_cloud_url, zeroize_bytes, AccountSlot, AccountSlotStatus, BrainConfig,
    BrainEndpoint, BrainError, BrainKind, BrainRouter, BrainStore, BudgetLedger, Capability,
    CliSessionPool, CloudClient, CloudEndpointUpdate, DeviceSyncTier, ExternalAgentGuardrail,
    FailoverAction, LeaseBudgetCap, LeaseIssueRequest, LeaseRegistry, LeaseVerifyRequest,
    LocalScanner, ModelBenchmark, ModelBenchmarkStatus, ModelInfo, NetworkRouteMode,
    ReasoningEffort, ResolveRequest, ScanOptions, ScenarioSlotKind, SecretString, SecretVault,
    TaskComplexity, BRAIN_CONFIG_SCHEMA,
};
use sovereign_proto::{MessageOrigin, PrivacyClass};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

fn private_test_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let env_tmp = std::env::temp_dir();
    let base = if !sovereign_brain_core::is_tmp_path(&env_tmp.join("x")) {
        env_tmp
    } else {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .expect("HOME must be set for non-/tmp test dir");
        let cache = home.join(".cache").join("sovereign-brain-t");
        ensure_dir_0700(&cache).expect("create cache base 0700");
        cache
    };
    let dir = base.join(format!("sv-brain-test-{tag}-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    ensure_dir_0700(&dir).expect("create private 0700 test dir");
    dir
}

#[test]
fn vault_enc_roundtrip_tamper_wrong_key_0600_redaction_and_zeroization() {
    let dir = private_test_dir("vault");
    let store = BrainStore::open_dir(dir.clone());
    let vault = store.vault();

    let raw_key = "sk-live-secret-alpha-9k4m";
    let secret = SecretString::new(raw_key);

    // Debug & Display redaction
    assert_eq!(format!("{secret:?}"), "SecretString([REDACTED])");
    assert_eq!(format!("{secret}"), "SecretString([REDACTED])");
    assert!(!format!("{secret:?}").contains(raw_key));
    assert_eq!(secret.mask_hint(), "•••• 9k4m");

    // Zeroize check
    let mut scratch = raw_key.as_bytes().to_vec();
    zeroize_bytes(&mut scratch);
    assert!(scratch.iter().all(|&b| b == 0));

    // Store & roundtrip
    vault
        .set("cloud-openai:slot-primary", &secret)
        .expect("vault set");
    vault
        .set(
            "cloud-gemini:slot-primary",
            &SecretString::new("AIzaSyTestKey1234567890"),
        )
        .expect("vault set 2");

    // Verify exact 0600 perms on vault.enc & .device.key and 0700 on dir
    assert_eq!(fs::symlink_metadata(&dir).unwrap().mode() & 0o777, 0o700);
    assert_eq!(
        fs::symlink_metadata(vault.vault_path()).unwrap().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::symlink_metadata(vault.device_key_path())
            .unwrap()
            .mode()
            & 0o777,
        0o600
    );

    // Raw secret MUST NOT appear in plaintext inside vault.enc!
    let disk_bytes = fs::read(vault.vault_path()).expect("read raw vault bytes");
    let disk_str = String::from_utf8_lossy(&disk_bytes);
    assert!(!disk_str.contains(raw_key));
    assert!(!disk_str.contains("AIzaSyTestKey1234567890"));

    // Roundtrip read & list & delete
    let fetched = vault
        .get("cloud-openai:slot-primary")
        .expect("vault get")
        .expect("some secret");
    assert_eq!(fetched.as_str(), raw_key);
    assert_eq!(
        vault.list_refs().unwrap(),
        vec![
            "cloud-gemini:slot-primary".to_string(),
            "cloud-openai:slot-primary".to_string()
        ]
    );
    assert!(vault.delete("cloud-gemini:slot-primary").unwrap());
    assert!(vault.get("cloud-gemini:slot-primary").unwrap().is_none());

    // Tamper 1 bit in ciphertext -> VAULT_TAMPERED
    let orig_blob = fs::read(vault.vault_path()).unwrap();
    let mut tampered = orig_blob.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    fs::write(vault.vault_path(), &tampered).unwrap();
    fs::set_permissions(vault.vault_path(), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        vault.get("cloud-openai:slot-primary").unwrap_err().code(),
        "VAULT_TAMPERED"
    );

    // Tamper 1 bit in HMAC tag -> VAULT_TAMPERED
    let mut tampered_tag = orig_blob.clone();
    tampered_tag[25] ^= 0x80;
    fs::write(vault.vault_path(), &tampered_tag).unwrap();
    fs::set_permissions(vault.vault_path(), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        vault.get("cloud-openai:slot-primary").unwrap_err().code(),
        "VAULT_TAMPERED"
    );

    // Restore valid vault.enc, replace .device.key with wrong key -> VAULT_TAMPERED
    fs::write(vault.vault_path(), &orig_blob).unwrap();
    fs::set_permissions(vault.vault_path(), fs::Permissions::from_mode(0o600)).unwrap();
    let orig_key = fs::read(vault.device_key_path()).unwrap();
    fs::write(vault.device_key_path(), format!("{}\n", "42".repeat(32))).unwrap();
    fs::set_permissions(vault.device_key_path(), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        vault.get("cloud-openai:slot-primary").unwrap_err().code(),
        "VAULT_TAMPERED"
    );

    // Restore key, loosen vault.enc to 0644 -> INSECURE_PERMISSIONS
    fs::write(vault.device_key_path(), &orig_key).unwrap();
    fs::set_permissions(vault.device_key_path(), fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(vault.vault_path(), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        vault.get("cloud-openai:slot-primary").unwrap_err().code(),
        "INSECURE_PERMISSIONS"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn brains_json_0600_cold_start_app_independent_sharing_and_symlink_guards() {
    let dir = private_test_dir("brains-store");
    let store_app_a = BrainStore::open_dir(dir.clone());

    // 0-Key Cold Start: missing brains.json loads cleanly with schema sovereign.brain.v1
    let cold = store_app_a.load_config().expect("cold start load");
    assert_eq!(cold.schema, BRAIN_CONFIG_SCHEMA);
    assert!(cold.endpoints.is_empty());
    assert_eq!(cold.reasoning_effort, ReasoningEffort::Auto);
    assert!(cold.quota_failover_enabled);

    // App A configures a cloud endpoint + vault secret
    let ep = build_cloud_endpoint(
        "gemini",
        None,
        None,
        None,
        None,
        "cloud-gemini:slot-primary".to_string(),
        Some("主号".to_string()),
        NetworkRouteMode::FollowFlxSmart,
    )
    .expect("build gemini endpoint");
    let mut cfg = cold;
    cfg.upsert_endpoint(ep);
    cfg.set_primary("cloud-gemini").unwrap();
    store_app_a.save_config(&cfg).expect("save brains.json");
    store_app_a
        .set_secret(
            "cloud-gemini:slot-primary",
            &SecretString::new("AIzaSySharedAppKey9876543210"),
        )
        .expect("store vault secret");

    // Verify 0600 perms and ZERO plaintext secret inside brains.json
    assert_eq!(
        fs::symlink_metadata(store_app_a.brains_path())
            .unwrap()
            .mode()
            & 0o777,
        0o600
    );
    let raw_brains = fs::read_to_string(store_app_a.brains_path()).unwrap();
    assert!(!raw_brains.contains("AIzaSySharedAppKey9876543210"));

    // App B (independent sibling app) opens same directory -> zero-import instant sharing!
    let store_app_b = BrainStore::open_dir(dir.clone());
    let shared_cfg = store_app_b.load_config().expect("sibling load");
    assert_eq!(
        shared_cfg.primary_endpoint_id.as_deref(),
        Some("cloud-gemini")
    );
    assert_eq!(
        store_app_b
            .get_secret("cloud-gemini:slot-primary")
            .unwrap()
            .unwrap()
            .as_str(),
        "AIzaSySharedAppKey9876543210"
    );

    // privacy_local slot pointing to a CloudApi endpoint MUST fail validation!
    let mut bad_cfg = shared_cfg.clone();
    bad_cfg.scenario_slots.privacy_local = Some("cloud-gemini".to_string());
    assert_eq!(
        store_app_b.save_config(&bad_cfg).unwrap_err().code(),
        "PRIVACY_BLOCKED"
    );

    // Symlinked parent directory MUST be rejected!
    let link_dir = dir.parent().unwrap().join(format!(
        "sv-brain-link-{}",
        dir.file_name().unwrap().to_string_lossy()
    ));
    let _ = fs::remove_file(&link_dir);
    symlink(&dir, &link_dir).expect("create symlink dir");
    let store_via_link = BrainStore::open_dir(link_dir.clone());
    assert_eq!(
        store_via_link.load_config().unwrap_err().code(),
        "INSECURE_PERMISSIONS"
    );
    let _ = fs::remove_file(&link_dir);

    // Loose 0644 brains.json MUST be rejected!
    fs::set_permissions(store_app_a.brains_path(), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        store_app_a.load_config().unwrap_err().code(),
        "INSECURE_PERMISSIONS"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scanner_ordering_tmp_rejection_loopback_engines_and_mgo_lux_alignment() {
    // 1. Verify all 43 mgo harnesses loaded and lux brand_icon_id alignment
    let specs = harness_specs();
    assert!(
        specs.len() >= 40,
        "expected >= 40 canonical mgo harnesses, got {}",
        specs.len()
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "agy"),
        Some("antigravity")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "claude"),
        Some("claudecode")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "codex"),
        Some("codex")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "gemini"),
        Some("geminicli")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "opencode"),
        Some("opencode")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "ollama"),
        Some("ollama")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "lmstudio"),
        Some("lmstudio")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "mlx-local"),
        Some("omlx")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::LocalTool, "apple-mlx"),
        Some("apple")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::ExternalAgent, "openclaw"),
        Some("openclaw")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::ExternalAgent, "mcp"),
        Some("mcp")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::ExternalAgent, "github-copilot"),
        Some("githubcopilot")
    );
    assert_eq!(
        canonical_brand_icon_id(BrainKind::ExternalAgent, "unknown-bot"),
        None
    );

    // 2. Setup safe bin dir + untrusted /tmp bin dir + fake home + local GGUF cache
    let dir = private_test_dir("scanner");
    let safe_bin = dir.join("bin");
    let fake_home = dir.join("home");
    let cache_dir = dir.join("cache");
    ensure_dir_0700(&safe_bin).unwrap();
    ensure_dir_0700(&fake_home).unwrap();
    ensure_dir_0700(&cache_dir).unwrap();

    // Create executable `claude` (installed + logged in via marker) and `codex` (installed only)
    for name in ["claude", "codex"] {
        let p = safe_bin.join(name);
        fs::write(&p, b"#!/bin/sh\necho ok\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let claude_cred = fake_home.join(".claude/.credentials.json");
    fs::create_dir_all(claude_cred.parent().unwrap()).unwrap();
    fs::write(&claude_cred, r#"{"ok":true}"#).unwrap();

    // Put `gemini` inside /tmp — scanner MUST hard-reject /tmp executables!
    let tmp_bin = PathBuf::from(format!("/tmp/sv-brain-untrusted-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_bin);
    fs::create_dir_all(&tmp_bin).unwrap();
    let untrusted_gemini = tmp_bin.join("gemini");
    fs::write(&untrusted_gemini, b"#!/bin/sh\necho evil\n").unwrap();
    fs::set_permissions(&untrusted_gemini, fs::Permissions::from_mode(0o755)).unwrap();

    // Put a cached local GGUF model
    fs::write(cache_dir.join("qwen2.5-7b-instruct-q4.gguf"), b"gguf").unwrap();

    // 3. Spin up loopback mock HTTP servers for Ollama (/api/tags) & LM Studio (/v1/models)
    let ollama_listener = TcpListener::bind("127.0.0.1:0").expect("bind ollama mock");
    let ollama_addr = ollama_listener.local_addr().unwrap();
    let ollama_thread = thread::spawn(move || {
        if let Ok((mut stream, _)) = ollama_listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = r#"{"models":[{"name":"qwen2.5:7b"},{"name":"nomic-embed-text:latest"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let lm_listener = TcpListener::bind("127.0.0.1:0").expect("bind lmstudio mock");
    let lm_addr = lm_listener.local_addr().unwrap();
    let lm_thread = thread::spawn(move || {
        if let Ok((mut stream, _)) = lm_listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = r#"{"data":[{"id":"dexter-1-0.8b-vl"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let opts = ScanOptions {
        home_dir: Some(fake_home),
        search_dirs: Some(vec![safe_bin, tmp_bin.clone()]),
        check_app_bundles: false,
        probe_timeout: Duration::from_millis(500),
        ollama_url: format!("http://{ollama_addr}"),
        lmstudio_url: format!("http://{lm_addr}"),
        mlx_url: "http://127.0.0.1:1".to_string(), // closed port -> fast fail
        cache_dirs: Some(vec![cache_dir]),
        env_override: Some(BTreeMap::new()),
    };

    let report = LocalScanner::scan_with_options(&opts);
    let _ = ollama_thread.join();
    let _ = lm_thread.join();

    // Ordering: claude (installed + logged_in) MUST be index 0, codex (installed only) index 1, rest uninstalled!
    assert_eq!(report.harnesses[0].id, "claude");
    assert!(report.harnesses[0].installed && report.harnesses[0].logged_in);
    assert_eq!(report.harnesses[1].id, "codex");
    assert!(report.harnesses[1].installed && !report.harnesses[1].logged_in);
    assert!(!report.harnesses[2].installed);

    // /tmp/gemini MUST have been rejected!
    let gemini = report.harnesses.iter().find(|h| h.id == "gemini").unwrap();
    assert!(!gemini.installed, "/tmp binary must be rejected");

    // Loopback Ollama & LM Studio discovered with auto-tagged capabilities
    let ollama = report.engines.iter().find(|e| e.id == "ollama").unwrap();
    assert!(ollama.running);
    assert_eq!(ollama.models.len(), 2);
    assert!(ollama.models[0].capabilities.contains(&Capability::Local));
    assert!(ollama.models[0].capabilities.contains(&Capability::Fast));
    assert!(ollama.models[1].capabilities.contains(&Capability::Embed));

    let lm = report.engines.iter().find(|e| e.id == "lmstudio").unwrap();
    assert!(lm.running);
    assert_eq!(lm.models.len(), 1);
    assert!(lm.models[0].capabilities.contains(&Capability::VisionGui));
    assert!(lm.models[0].capabilities.contains(&Capability::Local));

    // Cached GGUF discovered
    assert_eq!(report.cached_local_models.len(), 1);
    assert_eq!(report.cached_local_models[0].id, "qwen2.5-7b-instruct-q4");

    let _ = fs::remove_dir_all(&tmp_bin);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cloud_presets_parsers_validation_and_selective_benchmark_against_loopback_mock() {
    // 1. Verify fixed 6 cloud preset order + custom_openai
    let presets = cloud_presets();
    let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "gemini",
            "openai",
            "qwen",
            "deepseek",
            "doubao",
            "anthropic",
            "custom_openai"
        ]
    );
    assert_eq!(presets[0].brand_icon_id.as_deref(), Some("gemini"));
    assert_eq!(presets[5].brand_icon_id.as_deref(), Some("anthropic"));
    assert_eq!(presets[6].brand_icon_id, None);

    // 2. Security validators: plaintext http:// & model_name injection hard-rejected!
    assert_eq!(
        validate_cloud_base_url("http://api.openai.com/v1")
            .unwrap_err()
            .code(),
        "INSECURE_URL"
    );
    assert_eq!(
        validate_cloud_base_url("file:///etc/passwd")
            .unwrap_err()
            .code(),
        "INSECURE_URL"
    );
    assert_eq!(
        validate_cloud_base_url("https://user:pass@api.openai.com/v1")
            .unwrap_err()
            .code(),
        "INSECURE_URL"
    );
    assert!(validate_cloud_base_url("https://api.openai.com/v1").is_ok());

    for bad_model in [
        "",
        "../evil",
        "gemini-2.5-flash?key=leak",
        "gpt-4o/../../admin",
        "gpt 4o",
        "model#frag",
    ] {
        assert_eq!(
            validate_model_name(bad_model).unwrap_err().code(),
            "INVALID_ARGUMENT",
            "expected rejection for {bad_model:?}"
        );
    }
    assert!(validate_model_name("gemini-2.5-flash").is_ok());
    assert!(validate_model_name("qwen2.5:7b").is_ok());

    // 3. Parsers, capability tagging & deprecated replacement hints
    let gemini_models = parse_gemini_models_json(
        r#"{
            "models": [
                {"name": "models/gemini-2.5-flash", "displayName": "Gemini 2.5 Flash", "supportedGenerationMethods": ["generateContent", "bidiGenerateContent"], "thinking": true},
                {"name": "models/gemini-2.5-pro", "displayName": "Gemini 2.5 Pro", "supportedGenerationMethods": ["generateContent"], "thinking": true},
                {"name": "models/text-embedding-004", "displayName": "Text Embedding 004", "supportedGenerationMethods": ["embedContent"]}
            ]
        }"#,
    )
    .expect("parse gemini models");
    assert_eq!(gemini_models.len(), 3);
    assert_eq!(gemini_models[0].id, "gemini-2.5-flash");
    assert!(gemini_models[0].capabilities.contains(&Capability::Fast));
    assert!(gemini_models[0]
        .capabilities
        .contains(&Capability::Realtime));
    assert!(gemini_models[0].supports_reasoning);
    assert!(gemini_models[2].capabilities.contains(&Capability::Embed));

    let repl = detect_deprecated_and_suggest("gemini", "gemini-1.5-pro", &gemini_models);
    assert_eq!(repl.as_deref(), Some("gemini-2.5-pro"));

    let openai_models = parse_openai_models_json(
        "openai",
        r#"{"data":[{"id":"gpt-4o-mini"},{"id":"o3-mini"},{"id":"whisper-1"},{"id":"gpt-image-1"}]}"#,
    )
    .expect("parse openai models");
    assert_eq!(openai_models.len(), 4);
    assert!(openai_models[1].supports_reasoning);
    assert!(openai_models[2].capabilities.contains(&Capability::Speech));
    assert!(openai_models[3]
        .capabilities
        .contains(&Capability::MediaGen));

    let anth = parse_anthropic_models_json(
        r#"{"data":[{"id":"claude-sonnet-4-20250514","display_name":"Claude Sonnet 4"}]}"#,
    )
    .expect("parse anthropic");
    assert_eq!(anth[0].id, "claude-sonnet-4-20250514");
    assert!(anth[0].supports_reasoning);
    assert!(infer_supports_reasoning("deepseek", "deepseek-r1"));
    assert!(infer_model_capabilities("openai", "gpt-4o-realtime").contains(&Capability::Realtime));

    // 4. Loopback mock server testing real fetch_provider_models + selective benchmark TTFT sorting & error redaction
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind cloud mock");
    let addr = listener.local_addr().unwrap();
    let secret = SecretString::new("sk-topsecret-never-echo-998877");

    let server = thread::spawn(move || {
        // Expect 1 GET /models + 4 POST /chat/completions
        for _ in 0..5 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();

            let (status, body) = if req_text.starts_with("GET /models") {
                (
                    "200 OK",
                    r#"{"data":[{"id":"gpt-4o-mini"},{"id":"gpt-4o"},{"id":"gpt-4.1"}]}"#
                        .to_string(),
                )
            } else if req_text.contains("\"model\":\"gpt-4o-mini\"") {
                (
                    "200 OK",
                    r#"{"choices":[{"message":{"content":"OK"}}],"usage":{"completion_tokens":4}}"#
                        .to_string(),
                )
            } else if req_text.contains("\"model\":\"gpt-4o\"") {
                thread::sleep(Duration::from_millis(60));
                (
                    "200 OK",
                    r#"{"choices":[{"message":{"content":"OK"}}],"usage":{"completion_tokens":4}}"#
                        .to_string(),
                )
            } else if req_text.contains("\"model\":\"gpt-4-0314\"") {
                (
                    "404 Not Found",
                    r#"{"error":"model deprecated"}"#.to_string(),
                )
            } else if req_text.contains("\"model\":\"rate-limited-model\"") {
                (
                    "429 Too Many Requests",
                    r#"{"error":{"message":"rate limit sk-topsecret-never-echo-998877","retry_after":45}}"#
                        .to_string(),
                )
            } else {
                ("401 Unauthorized", r#"{"error":"bad key"}"#.to_string())
            };

            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let mut ep = build_cloud_endpoint(
        "openai",
        Some("cloud-openai-mock".to_string()),
        None,
        None,
        Some("gpt-4-0314".to_string()),
        "cloud-openai-mock:slot-primary".to_string(),
        None,
        NetworkRouteMode::Direct,
    )
    .unwrap();
    ep.base_url = Some(format!("http://{addr}"));

    let client = CloudClient::new()
        .with_timeouts(3, 5)
        .with_loopback_http_allowed(true);

    let fetched = client
        .fetch_provider_models(&ep, &secret)
        .expect("fetch models from loopback mock");
    assert_eq!(fetched.models.len(), 3);
    assert_eq!(
        fetched.deprecated_selected_model.as_deref(),
        Some("gpt-4-0314")
    );
    assert!(fetched.suggested_replacement.is_some());
    ep.models = fetched.models;

    let bench = client
        .benchmark_selected_models(
            &ep,
            Some(&secret),
            &[
                "gpt-4o".to_string(),
                "gpt-4o-mini".to_string(),
                "gpt-4-0314".to_string(),
                "rate-limited-model".to_string(),
            ],
        )
        .expect("selective benchmark");
    let _ = server.join();

    // Fastest Available (gpt-4o-mini) MUST sort BEFORE slower Available (gpt-4o)!
    assert_eq!(bench[0].model_id, "gpt-4o-mini");
    assert_eq!(bench[0].benchmark.status, ModelBenchmarkStatus::Available);
    assert!(bench[0].benchmark.ttft_ms.unwrap() < bench[1].benchmark.ttft_ms.unwrap());
    assert!(bench[0].benchmark.tok_per_sec.unwrap() > 0.0);
    assert_eq!(bench[1].model_id, "gpt-4o");
    assert_eq!(bench[1].benchmark.status, ModelBenchmarkStatus::Available);

    // 429 rate-limited model parsed retry_after AND redacted leaked secret!
    let rl = bench
        .iter()
        .find(|r| r.model_id == "rate-limited-model")
        .unwrap();
    assert_eq!(rl.benchmark.status, ModelBenchmarkStatus::RateLimited429);
    assert_eq!(rl.retry_after_secs, Some(45));
    assert!(!rl
        .error_redacted
        .as_deref()
        .unwrap_or("")
        .contains("sk-topsecret-never-echo-998877"));

    // 404 deprecated model carries replacement hint!
    let dep = bench.iter().find(|r| r.model_id == "gpt-4-0314").unwrap();
    assert_eq!(dep.benchmark.status, ModelBenchmarkStatus::Deprecated404);
    assert!(dep.suggested_replacement.is_some());

    // Passing > 10 models to selective benchmark MUST be rejected!
    let too_many: Vec<String> = (0..11).map(|i| format!("model-{i}")).collect();
    assert_eq!(
        client
            .benchmark_selected_models(&ep, Some(&secret), &too_many)
            .unwrap_err()
            .code(),
        "INVALID_ARGUMENT"
    );
}

#[test]
fn multi_account_429_cooldown_failover_fallback_and_expiry_recovery() {
    let mut cfg = BrainConfig::empty_cold_start();
    let primary = BrainEndpoint {
        id: "cloud-openai".to_string(),
        display_name: "OpenAI".to_string(),
        kind: BrainKind::CloudApi,
        provider: "openai".to_string(),
        brand_icon_id: Some("openai".to_string()),
        enabled: true,
        base_url: Some("https://api.openai.com/v1".to_string()),
        binary_path: None,
        selected_model_id: Some("gpt-4o-mini".to_string()),
        models: vec![ModelInfo {
            id: "gpt-4o-mini".to_string(),
            display_name: "gpt-4o-mini".to_string(),
            capabilities: vec![Capability::Chat, Capability::Fast],
            supports_reasoning: false,
            deprecated: false,
            suggested_replacement: None,
            benchmark: None,
        }],
        capabilities: vec![Capability::Chat, Capability::Fast],
        account_slots: vec![
            AccountSlot {
                slot_id: "slot-a".to_string(),
                label: "工作号".to_string(),
                config_dir_env: None,
                config_dir_path: None,
                vault_key_ref: Some("openai:a".to_string()),
                status: AccountSlotStatus::Active,
                failure_count: 0,
                last_used_epoch_ms: None,
            },
            AccountSlot {
                slot_id: "slot-b".to_string(),
                label: "备用号".to_string(),
                config_dir_env: None,
                config_dir_path: None,
                vault_key_ref: Some("openai:b".to_string()),
                status: AccountSlotStatus::Standby,
                failure_count: 0,
                last_used_epoch_ms: None,
            },
        ],
        network_route: NetworkRouteMode::FollowFlxSmart,
        external_guardrail: None,
        installed: true,
        logged_in: true,
    };

    let local_ollama = BrainEndpoint {
        id: "local-ollama".to_string(),
        display_name: "Ollama".to_string(),
        kind: BrainKind::LocalTool,
        provider: "ollama".to_string(),
        brand_icon_id: Some("ollama".to_string()),
        enabled: true,
        base_url: Some("http://127.0.0.1:11434".to_string()),
        binary_path: None,
        selected_model_id: Some("qwen2.5:7b".to_string()),
        models: vec![ModelInfo {
            id: "qwen2.5:7b".to_string(),
            display_name: "qwen2.5:7b".to_string(),
            capabilities: vec![Capability::Local, Capability::Chat, Capability::Fast],
            supports_reasoning: false,
            deprecated: false,
            suggested_replacement: None,
            benchmark: None,
        }],
        capabilities: vec![Capability::Local, Capability::Chat, Capability::Fast],
        account_slots: vec![],
        network_route: NetworkRouteMode::Direct,
        external_guardrail: None,
        installed: true,
        logged_in: true,
    };

    cfg.upsert_endpoint(primary);
    cfg.upsert_endpoint(local_ollama);
    cfg.set_primary("cloud-openai").unwrap();

    let t0 = 1_700_000_000_000u64;
    let ledger = BudgetLedger::in_memory(t0);

    // 1. 429 on slot-a (30s cooldown) -> immediately switches to slot-b on same endpoint!
    let act1 = record_rate_limit(&mut cfg, "cloud-openai", "slot-a", Some(30), "429", t0).unwrap();
    assert!(matches!(
        act1,
        FailoverAction::SwitchedAccountSlot {
            ref from_slot_id,
            ref to_slot_id,
            ..
        } if from_slot_id == "slot-a" && to_slot_id == "slot-b"
    ));

    let mut req = ResolveRequest::simple(Capability::Chat);
    req.now_epoch_ms = t0 + 1_000;
    let r1 = BrainRouter::resolve(&cfg, &ledger, &req).unwrap();
    assert_eq!(r1.endpoint_id, "cloud-openai");
    assert_eq!(r1.slot_id.as_deref(), Some("slot-b"));

    // 2. 429 on slot-b (45s cooldown) -> all slots cooled -> fails over to local-ollama!
    let act2 = record_rate_limit(
        &mut cfg,
        "cloud-openai",
        "slot-b",
        Some(45),
        "429",
        t0 + 2_000,
    )
    .unwrap();
    assert!(matches!(
        act2,
        FailoverAction::SwitchedEndpoint {
            ref from_endpoint_id,
            ref to_endpoint_id,
            ..
        } if from_endpoint_id == "cloud-openai" && to_endpoint_id == "local-ollama"
    ));

    req.now_epoch_ms = t0 + 3_000;
    let r2 = BrainRouter::resolve(&cfg, &ledger, &req).unwrap();
    assert_eq!(r2.endpoint_id, "local-ollama");

    // 3. Cooldown expires at t0 + 31s -> slot-a automatically recovers as Active primary!
    let recovered = refresh_expired_cooldowns(&mut cfg, t0 + 31_000);
    assert_eq!(recovered, 1);
    req.now_epoch_ms = t0 + 31_000;
    let r3 = BrainRouter::resolve(&cfg, &ledger, &req).unwrap();
    assert_eq!(r3.endpoint_id, "cloud-openai");
    assert_eq!(r3.slot_id.as_deref(), Some("slot-a"));
}

#[test]
fn budget_degrade_fail_closed_privacy_reasoning_effort_guardrail_and_session_pool() {
    let t0 = 1_700_000_000_000u64;
    let mut cfg = BrainConfig::empty_cold_start();
    cfg.reasoning_effort = ReasoningEffort::Auto;

    let cloud_gemini = BrainEndpoint {
        id: "cloud-gemini".to_string(),
        display_name: "Gemini".to_string(),
        kind: BrainKind::CloudApi,
        provider: "gemini".to_string(),
        brand_icon_id: Some("gemini".to_string()),
        enabled: true,
        base_url: Some("https://generativelanguage.googleapis.com/v1beta".to_string()),
        binary_path: None,
        selected_model_id: Some("gemini-2.5-pro".to_string()),
        models: vec![ModelInfo {
            id: "gemini-2.5-pro".to_string(),
            display_name: "Gemini 2.5 Pro".to_string(),
            capabilities: vec![Capability::Chat, Capability::VisionGui],
            supports_reasoning: true,
            deprecated: false,
            suggested_replacement: None,
            benchmark: Some(ModelBenchmark {
                status: ModelBenchmarkStatus::Available,
                ttft_ms: Some(180.0),
                tok_per_sec: Some(90.0),
                tested_at_epoch_ms: t0,
            }),
        }],
        capabilities: vec![Capability::Chat, Capability::VisionGui],
        account_slots: vec![],
        network_route: NetworkRouteMode::FollowFlxSmart,
        external_guardrail: None,
        installed: true,
        logged_in: true,
    };

    let ext_agent = BrainEndpoint {
        id: "ext-openclaw".to_string(),
        display_name: "OpenClaw".to_string(),
        kind: BrainKind::ExternalAgent,
        provider: "openclaw".to_string(),
        brand_icon_id: Some("openclaw".to_string()),
        enabled: true,
        base_url: None,
        binary_path: None,
        selected_model_id: None,
        models: vec![],
        capabilities: vec![Capability::Delegate, Capability::Chat],
        account_slots: vec![],
        network_route: NetworkRouteMode::FollowFlxSmart,
        external_guardrail: Some(ExternalAgentGuardrail::LocalConfirmRequired),
        installed: true,
        logged_in: true,
    };

    let local_mlx = BrainEndpoint {
        id: "local-mlx".to_string(),
        display_name: "MLX".to_string(),
        kind: BrainKind::LocalTool,
        provider: "mlx-local".to_string(),
        brand_icon_id: Some("omlx".to_string()),
        enabled: true,
        base_url: Some("http://127.0.0.1:8080".to_string()),
        binary_path: None,
        selected_model_id: Some("qwen3-4b".to_string()),
        models: vec![ModelInfo {
            id: "qwen3-4b".to_string(),
            display_name: "Qwen3 4B".to_string(),
            capabilities: vec![Capability::Local, Capability::Chat, Capability::Fast],
            supports_reasoning: true,
            deprecated: false,
            suggested_replacement: None,
            benchmark: None,
        }],
        capabilities: vec![Capability::Local, Capability::Chat, Capability::Fast],
        account_slots: vec![],
        network_route: NetworkRouteMode::Direct,
        external_guardrail: None,
        installed: true,
        logged_in: true,
    };

    cfg.upsert_endpoint(cloud_gemini);
    cfg.upsert_endpoint(ext_agent);
    cfg.upsert_endpoint(local_mlx);
    cfg.set_primary("cloud-gemini").unwrap();

    // 1. E-Stop hard-blocks resolution
    let mut ledger = BudgetLedger::in_memory(t0);
    let mut estop_req = ResolveRequest::simple(Capability::Chat);
    estop_req.estop_active = true;
    estop_req.now_epoch_ms = t0;
    assert_eq!(
        BrainRouter::resolve(&cfg, &ledger, &estop_req)
            .unwrap_err()
            .code(),
        "ESTOP_LOCKED"
    );

    // 2. Fail-Closed Privacy physically blocks CloudApi & ExternalAgent, routes ONLY to Local!
    for (is_sec, pclass, local_only, scen) in [
        (true, PrivacyClass::Standard, false, None),
        (false, PrivacyClass::Sensitive, false, None),
        (false, PrivacyClass::SoulSecret, false, None),
        (false, PrivacyClass::Standard, true, None),
        (
            false,
            PrivacyClass::Standard,
            false,
            Some(ScenarioSlotKind::PrivacyLocal),
        ),
    ] {
        let mut req = ResolveRequest::simple(Capability::Chat);
        req.is_secure_field = is_sec;
        req.privacy_class = pclass;
        req.local_only = local_only;
        req.scenario = scen;
        req.now_epoch_ms = t0;
        let res = BrainRouter::resolve(&cfg, &ledger, &req).expect("must resolve local");
        assert_eq!(res.endpoint_id, "local-mlx");
        assert_eq!(res.kind, BrainKind::LocalTool);
        assert!(res.privacy_enforced_local);
    }

    // If local endpoint disabled under Sensitive context -> PRIVACY_BLOCKED (never leaks to cloud!)
    cfg.find_endpoint_mut("local-mlx").unwrap().enabled = false;
    let mut sec_req = ResolveRequest::simple(Capability::Chat);
    sec_req.is_secure_field = true;
    sec_req.now_epoch_ms = t0;
    assert_eq!(
        BrainRouter::resolve(&cfg, &ledger, &sec_req)
            .unwrap_err()
            .code(),
        "PRIVACY_BLOCKED"
    );
    cfg.find_endpoint_mut("local-mlx").unwrap().enabled = true;

    // 3. Budget hard cap auto-degrades to free Capability::Local (or blocks if auto_degrade=false)
    cfg.budget.enabled = true;
    cfg.budget.daily_usd_cap = Some(1.0);
    cfg.budget.auto_degrade_to_local = true;
    cfg.budget.lease_caps.insert(
        "friend-lease-1".to_string(),
        LeaseBudgetCap {
            max_requests: Some(2),
            ..Default::default()
        },
    );
    ledger
        .record_usage(5000, 1.25, Some("friend-lease-1"), t0)
        .unwrap();

    let mut req = ResolveRequest::simple(Capability::Chat);
    req.now_epoch_ms = t0;
    let deg = BrainRouter::resolve(&cfg, &ledger, &req).expect("auto degrade to local");
    assert_eq!(deg.endpoint_id, "local-mlx");
    assert!(deg
        .degraded_reason
        .as_deref()
        .unwrap()
        .contains("BUDGET_LIMIT_REACHED_DEGRADED_TO_LOCAL"));

    cfg.budget.auto_degrade_to_local = false;
    assert_eq!(
        BrainRouter::resolve(&cfg, &ledger, &req)
            .unwrap_err()
            .code(),
        "BUDGET_LIMIT_REACHED"
    );

    // Next UTC day rollover restores cloud access!
    req.now_epoch_ms = t0 + 86_400_000 + 1000;
    let next_day =
        BrainRouter::resolve(&cfg, &ledger, &req).expect("day rollover clears daily cap");
    assert_eq!(next_day.endpoint_id, "cloud-gemini");

    // 4. Unified ReasoningEffort provider normalization + None when supports_reasoning==false
    assert!(ReasoningEffort::High
        .to_provider_params("openai", false, TaskComplexity::Complex)
        .is_none());
    let openai_p = ReasoningEffort::High
        .to_provider_params("openai", true, TaskComplexity::Standard)
        .unwrap();
    assert_eq!(openai_p.api_params["reasoning"]["effort"], "high");

    let gemini_fast = ReasoningEffort::Auto
        .to_provider_params("gemini", true, TaskComplexity::FastPath)
        .unwrap();
    assert_eq!(
        gemini_fast.api_params["thinkingConfig"]["thinkingBudget"],
        0
    );
    let gemini_deep = ReasoningEffort::Auto
        .to_provider_params("gemini", true, TaskComplexity::Complex)
        .unwrap();
    assert_eq!(
        gemini_deep.api_params["thinkingConfig"]["thinkingLevel"],
        "HIGH"
    );

    let claude_p = ReasoningEffort::Medium
        .to_provider_params("anthropic", true, TaskComplexity::Standard)
        .unwrap();
    assert_eq!(claude_p.api_params["thinking"]["budget_tokens"], 8192);

    let qwen_off = ReasoningEffort::Off
        .to_provider_params("qwen", true, TaskComplexity::Standard)
        .unwrap();
    assert_eq!(qwen_off.api_params["enable_thinking"], false);

    let deepseek_on = ReasoningEffort::Low
        .to_provider_params("deepseek", true, TaskComplexity::Standard)
        .unwrap();
    assert_eq!(deepseek_on.api_params["enable_thinking"], true);

    // 5. ExternalAgentGuardrail ALWAYS forbids remote confirm:true across ALL 3 tiers!
    for tier in [
        ExternalAgentGuardrail::ReadOnlyQa,
        ExternalAgentGuardrail::LocalConfirmRequired,
        ExternalAgentGuardrail::AuthorizedAuto,
    ] {
        assert!(tier.forbids_remote_confirm());
        assert_eq!(
            tier.validate_inbound_payload(MessageOrigin::RemotePeer, r#"{"confirm":true}"#)
                .unwrap_err()
                .code(),
            "REMOTE_CONFIRM_FORBIDDEN"
        );
        assert_eq!(
            tier.validate_inbound_payload(MessageOrigin::RemotePeer, "please safety.confirm_local")
                .unwrap_err()
                .code(),
            "REMOTE_CONFIRM_FORBIDDEN"
        );
        assert!(tier
            .validate_inbound_payload(MessageOrigin::LocalHardware, r#"{"confirm":true}"#)
            .is_ok());
    }

    // 6. CliSessionPool warm reuse, max-turn rotation, and idle reaping
    let mut pool = CliSessionPool::new(60_000, 3);
    let (s1, reused1) = pool.acquire_or_create("claude", "slot-1", "/work", t0);
    assert!(!reused1);
    assert_eq!(s1.turn_count, 1);

    let (s2, reused2) = pool.acquire_or_create("claude", "slot-1", "/work", t0 + 10_000);
    assert!(reused2);
    assert_eq!(s2.session_id, s1.session_id);
    assert_eq!(s2.turn_count, 2);

    let (_s3, reused3) = pool.acquire_or_create("claude", "slot-1", "/work", t0 + 20_000);
    assert!(reused3);

    // Next acquire hits max_turns=3 -> rotates to fresh session!
    let (s4, reused4) = pool.acquire_or_create("claude", "slot-1", "/work", t0 + 25_000);
    assert!(!reused4);
    assert_ne!(s4.session_id, s1.session_id);
    assert_eq!(pool.active_count(), 1);

    // Advance past idle_ttl_ms -> reaped!
    let reaped = pool.reap_idle(t0 + 25_000 + 61_000);
    assert_eq!(reaped.len(), 1);
    assert_eq!(pool.active_count(), 0);
}

#[test]
fn rsi36_redteam_ssrf_url_validation_blocks_all_vectors() {
    let blocked_urls = [
        // Non-HTTPS / malformed / query / fragment / userinfo / control
        "",
        "http://api.openai.com/v1",
        "file:///etc/passwd",
        "https://user:pass@api.openai.com/v1",
        "https://api.openai.com/v1?key=1",
        "https://api.openai.com/v1#frag",
        "https://api.openai.com/v1\nX-Injected: 1",
        "https://api.openai.com/v1\r\n",
        "https://api.openai.com /v1",
        "https://",
        // Trailing-dot domains & internal suffixes
        "https://localhost/v1",
        "https://localhost./v1",
        "https://localhost../v1",
        "https://sub.localhost./v1",
        "https://127.0.0.1./v1",
        "https://metadata.google.internal/v1",
        "https://metadata.google.internal./v1",
        "https://metadata.goog/v1",
        "https://instance-data/latest",
        "https://printer.local/v1",
        "https://printer.local./v1",
        "https://svc.internal/v1",
        "https://svc.internal./v1",
        // IPv6 loopback, unspecified, ULA, link-local, IPv4-mapped & SIIT
        "https://[::1]/v1",
        "https://[::]/v1",
        "https://[fe80::1]/v1",
        "https://[fe80::1%25en0]/v1",
        "https://[fc00::1]/v1",
        "https://[fd12:3456:789a::1]/v1",
        "https://[::ffff:127.0.0.1]/v1",
        "https://[::ffff:7f00:1]/v1",
        "https://[::ffff:10.0.0.1]/v1",
        "https://[::ffff:169.254.169.254]/v1",
        "https://[::ffff:0:127.0.0.1]/v1",
        "https://[64:ff9b::127.0.0.1]/v1",
        // Non-standard IPv4: single decimal int, short forms, hex, octal
        "https://2130706433/v1",
        "https://0/v1",
        "https://2852039166/v1",
        "https://167772161/v1",
        "https://127.1/v1",
        "https://10.1/v1",
        "https://192.168.1/v1",
        "https://169.254.1/v1",
        "https://0x7f000001/v1",
        "https://0x7f.0.0.1/v1",
        "https://0177.0.0.1/v1",
        "https://017700000001/v1",
        // All non-public standard IPv4 ranges
        "https://0.0.0.0/v1",
        "https://0.1.2.3/v1",
        "https://10.0.0.1/v1",
        "https://100.64.0.1/v1",
        "https://100.127.255.254/v1",
        "https://127.0.0.1/v1",
        "https://169.254.169.254/latest/meta-data",
        "https://172.16.0.1/v1",
        "https://172.31.255.254/v1",
        "https://192.168.0.1/v1",
        "https://224.0.0.1/v1",
        "https://240.0.0.1/v1",
        "https://255.255.255.255/v1",
    ];

    for url in blocked_urls {
        assert!(
            matches!(
                validate_safe_cloud_url(url),
                Err(BrainError::InsecureUrl { .. })
            ),
            "SSRF vector MUST be blocked by validate_safe_cloud_url: {url:?}"
        );
        assert!(
            matches!(
                validate_cloud_base_url(url),
                Err(BrainError::InsecureUrl { .. })
            ),
            "SSRF vector MUST be blocked by validate_cloud_base_url: {url:?}"
        );
    }

    // Legitimate public HTTPS endpoints MUST pass.
    for ok_url in [
        "https://api.openai.com/v1",
        "https://generativelanguage.googleapis.com/v1beta",
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "https://ark.cn-beijing.volces.com/api/v3",
        "https://api.anthropic.com/v1",
        "https://custom-gateway.example.com:8443/v1",
    ] {
        assert!(
            validate_safe_cloud_url(ok_url).is_ok(),
            "legitimate public HTTPS URL should pass: {ok_url:?}"
        );
    }
}

#[test]
fn rsi36_defense1_and_3_base_url_rebind_partial_update_and_validate_before_vault_write() {
    let dir = private_test_dir("rsi36-cloud-rebind");
    let store = BrainStore::open_dir(dir.clone());
    let mut cfg = BrainConfig::empty_cold_start();

    // 1. Create custom_openai endpoint with primary key and custom network_route=ViaFlx.
    let r1 = apply_cloud_endpoint_update(
        &mut cfg,
        &store,
        CloudEndpointUpdate {
            endpoint_id: "cloud-myproxy".to_string(),
            provider_hint: "custom_openai".to_string(),
            display_name: Some("My Gateway".to_string()),
            base_url: Some("https://gw-a.example.com/v1".to_string()),
            model_id: Some("my-model-1".to_string()),
            network_route: Some(NetworkRouteMode::ViaFlx),
            slot_label: Some("Primary".to_string()),
            api_key: Some(SecretString::new("sk-gw-a-secret-key-1111")),
            add_backup: false,
        },
    )
    .unwrap();
    assert_eq!(r1.endpoint.provider, "custom_openai");
    assert_eq!(r1.endpoint.network_route, NetworkRouteMode::ViaFlx);
    store.save_config(&cfg).unwrap();

    // Add a backup key on gw-a.
    apply_cloud_endpoint_update(
        &mut cfg,
        &store,
        CloudEndpointUpdate {
            endpoint_id: "cloud-myproxy".to_string(),
            provider_hint: "custom_openai".to_string(),
            display_name: None,
            base_url: None,
            model_id: None,
            network_route: None,
            slot_label: Some("Backup".to_string()),
            api_key: Some(SecretString::new("sk-gw-a-backup-key-2222")),
            add_backup: true,
        },
    )
    .unwrap();
    assert_eq!(
        cfg.find_endpoint("cloud-myproxy")
            .unwrap()
            .account_slots
            .len(),
        2
    );

    // 2. Partial update (only model_id & api_key) MUST preserve custom_openai, base_url, and ViaFlx!
    apply_cloud_endpoint_update(
        &mut cfg,
        &store,
        CloudEndpointUpdate {
            endpoint_id: "cloud-myproxy".to_string(),
            provider_hint: "openai".to_string(),
            display_name: None,
            base_url: None,
            model_id: Some("my-model-2".to_string()),
            network_route: None,
            slot_label: None,
            api_key: Some(SecretString::new("sk-gw-a-rotated-key-3333")),
            add_backup: false,
        },
    )
    .unwrap();
    let ep_after_partial = cfg.find_endpoint("cloud-myproxy").unwrap();
    assert_eq!(ep_after_partial.provider, "custom_openai");
    assert_eq!(
        ep_after_partial.base_url.as_deref(),
        Some("https://gw-a.example.com/v1")
    );
    assert_eq!(ep_after_partial.network_route, NetworkRouteMode::ViaFlx);
    assert_eq!(
        ep_after_partial.selected_model_id.as_deref(),
        Some("my-model-2")
    );

    // Snapshot exact vault.enc bytes BEFORE invalid update attempts!
    let vault_bytes_before = fs::read(store.vault().vault_path()).unwrap();

    // 3. Defense 3: Invalid URL with a new api_key MUST fail BEFORE writing vault.enc (0 bytes changed!)
    let err_ssrf = apply_cloud_endpoint_update(
        &mut cfg,
        &store,
        CloudEndpointUpdate {
            endpoint_id: "cloud-myproxy".to_string(),
            provider_hint: "custom_openai".to_string(),
            display_name: None,
            base_url: Some("https://169.254.169.254/v1".to_string()),
            model_id: None,
            network_route: None,
            slot_label: None,
            api_key: Some(SecretString::new("sk-must-never-be-written-9999")),
            add_backup: false,
        },
    )
    .unwrap_err();
    assert_eq!(err_ssrf.code(), "INSECURE_URL");
    assert_eq!(
        fs::read(store.vault().vault_path()).unwrap(),
        vault_bytes_before,
        "vault.enc MUST have 0 byte modifications when URL validation fails!"
    );

    // 4. Defense 1: Changing base_url WITHOUT a new api_key MUST be hard-rejected (never reuse old key!)
    let err_rebind = apply_cloud_endpoint_update(
        &mut cfg,
        &store,
        CloudEndpointUpdate {
            endpoint_id: "cloud-myproxy".to_string(),
            provider_hint: "custom_openai".to_string(),
            display_name: None,
            base_url: Some("https://gw-b.example.com/v1".to_string()),
            model_id: None,
            network_route: None,
            slot_label: None,
            api_key: None,
            add_backup: false,
        },
    )
    .unwrap_err();
    assert_eq!(err_rebind.code(), "BASE_URL_KEY_REBIND_REQUIRED");
    assert_eq!(
        fs::read(store.vault().vault_path()).unwrap(),
        vault_bytes_before,
        "vault.enc MUST remain untouched when base_url rebind check fails!"
    );
    assert_eq!(
        cfg.find_endpoint("cloud-myproxy")
            .unwrap()
            .base_url
            .as_deref(),
        Some("https://gw-a.example.com/v1")
    );

    // 5. Defense 1: Changing base_url WITH a new primary api_key succeeds AND clears stale backup key!
    let r_switch = apply_cloud_endpoint_update(
        &mut cfg,
        &store,
        CloudEndpointUpdate {
            endpoint_id: "cloud-myproxy".to_string(),
            provider_hint: "custom_openai".to_string(),
            display_name: None,
            base_url: Some("https://gw-b.example.com/v1".to_string()),
            model_id: None,
            network_route: None,
            slot_label: None,
            api_key: Some(SecretString::new("sk-gw-b-fresh-key-4444")),
            add_backup: false,
        },
    )
    .unwrap();
    assert!(r_switch.base_url_changed);
    assert_eq!(
        r_switch.cleared_stale_key_refs,
        vec!["cloud-myproxy:slot-backup-2".to_string()]
    );
    assert!(store
        .get_secret("cloud-myproxy:slot-backup-2")
        .unwrap()
        .is_none());
    assert_eq!(
        store
            .get_secret("cloud-myproxy:slot-primary")
            .unwrap()
            .unwrap()
            .as_str(),
        "sk-gw-b-fresh-key-4444"
    );
    assert_eq!(
        cfg.find_endpoint("cloud-myproxy")
            .unwrap()
            .account_slots
            .len(),
        1
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rsi36_defense4_csprng_share_codes_lease_ids_and_nan_cost_rejection() {
    use std::collections::BTreeSet;

    // 1. OS CSPRNG share_code and lease_id uniqueness and format check.
    let mut codes = BTreeSet::new();
    let mut lease_ids = BTreeSet::new();
    for _ in 0..64 {
        let code = generate_share_code().unwrap();
        assert!(code.starts_with("SOV-"));
        assert_eq!(code.len(), 13);
        assert!(
            codes.insert(code),
            "CSPRNG share_code collided unexpectedly"
        );

        let lid = generate_lease_id().unwrap();
        assert!(lid.starts_with("lease-"));
        assert_eq!(lid.len(), 22);
        assert!(
            lease_ids.insert(lid),
            "CSPRNG lease_id collided unexpectedly"
        );
    }

    // 2. LeaseRegistry auto-generates unique CSPRNG lease_id & share_code and rejects NaN/Inf/neg cost.
    let key = b"test-csprng-lease-signing-key-32";
    let mut reg = LeaseRegistry::in_memory();
    let t0 = 1_700_000_000_000u64;
    let l1 = reg
        .issue_lease(
            LeaseIssueRequest {
                lease_id: None,
                issuer_device_id: "mac-main".into(),
                grantee_device_id: Some("watch-1".into()),
                grantee_label: "Watch".into(),
                tier: DeviceSyncTier::WearableZeroKey,
                allowed_capabilities: vec![Capability::Chat],
                max_requests: 10,
                max_cost_usd: 1.0,
                ttl_ms: 60_000,
                guardrail: ExternalAgentGuardrail::LocalConfirmRequired,
                now_ms: t0,
            },
            Some(key),
        )
        .unwrap();
    let l2 = reg
        .issue_lease(
            LeaseIssueRequest {
                lease_id: None,
                issuer_device_id: "mac-main".into(),
                grantee_device_id: Some("watch-1".into()),
                grantee_label: "Watch".into(),
                tier: DeviceSyncTier::WearableZeroKey,
                allowed_capabilities: vec![Capability::Chat],
                max_requests: 10,
                max_cost_usd: 1.0,
                ttl_ms: 60_000,
                guardrail: ExternalAgentGuardrail::LocalConfirmRequired,
                now_ms: t0,
            },
            Some(key),
        )
        .unwrap();
    assert_ne!(l1.lease_id, l2.lease_id);
    assert_ne!(l1.share_code, l2.share_code);
    assert!(l1.share_code.as_deref().unwrap().starts_with("SOV-"));

    for bad_cost in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01] {
        let err = reg
            .verify_and_consume(
                &LeaseVerifyRequest {
                    lease_id: &l1.lease_id,
                    capability: Capability::Chat,
                    estimated_cost_usd: bad_cost,
                    now_ms: t0 + 1000,
                    privacy_local_only: false,
                    is_sensitive_context: false,
                    origin: MessageOrigin::RemotePeer,
                    raw_payload: None,
                },
                Some(key),
            )
            .unwrap_err();
        assert_eq!(
            err.code(),
            "INVALID_ARGUMENT",
            "bad cost {bad_cost:?} MUST be rejected!"
        );
    }
}
