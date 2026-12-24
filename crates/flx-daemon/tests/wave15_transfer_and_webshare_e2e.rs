//! Wave 15A Zero-Mock E2E Verification Suite for `flx-daemon` Transfer RPCs & One-Time PIN Web Share:
//! 1. `transfer.offer` / `transfer.resume` / `transfer.web_share` / `transfer.status` contract vectors,
//!    L-010 taint rejection, Human-only guard, RSI #06 Serialize-only & RSI #10 guards (no bare `local_path`,
//!    `dry_run` never burns one-time PINs, `#[serde(skip)]` ephemeral isolation).
//! 2. Web Share live HTTP one-time PIN download, wrong-PIN rejection, zero plaintext PIN in audit/status,
//!    `< 15 KB` embedded HTML, and immediate post-completion auto-destruct.
//! 3. Web Share 5-attempt PIN lockout circuit-breaker, idle timeout auto-destruct, and safe PIN upload.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::time::Duration;

use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, MAX_WEB_SHARE_HTML_BYTES, WEB_SHARE_HTML,
    start_daemon,
};
use flx_i18n::ResponseCode;
use flx_mesh::{TransferCarrier, TransferState, encode_hex};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn spawn_daemon(tag: &str) -> (PathBuf, PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w15a-daemon-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let sandbox = dir.join("transfers");
    fs::create_dir_all(&sandbox).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, sandbox, handle, client)
}

async fn http_raw(addr: &str, req: &[u8]) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(req).await.unwrap();
    stream.flush().await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    let split = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("valid HTTP response");
    let head = String::from_utf8_lossy(&resp[..split]).to_string();
    let body = resp[split + 4..].to_vec();
    (head, body)
}

fn assert_contract_envelope(vectors: &Value, method: &str, env_json: &Value) {
    for req_field in vectors["envelope_required_fields"].as_array().unwrap() {
        let k = req_field.as_str().unwrap();
        assert!(env_json.get(k).is_some(), "{method}: missing {k}");
    }
    let spec = &vectors["rpc_methods"][method];
    assert_eq!(
        env_json["code"].as_str().unwrap(),
        spec["expected_code"].as_str().unwrap(),
        "{method}: code mismatch in {env_json}"
    );
    let facts = &env_json["facts"];
    for fk in spec["required_fact_keys"].as_array().unwrap() {
        let k = fk.as_str().unwrap();
        assert!(facts.get(k).is_some(), "{method}: missing facts.{k}");
    }
    if let Some(nested) = spec.get("required_nested_keys").and_then(Value::as_object) {
        for (parent, keys) in nested {
            let obj = facts.get(parent).unwrap();
            for ck in keys.as_array().unwrap() {
                let k = ck.as_str().unwrap();
                assert!(obj.get(k).is_some(), "{method}: missing facts.{parent}.{k}");
            }
        }
    }
}

#[tokio::test]
async fn wave15_transfer_rpcs_contract_vectors_and_rsi06_rsi10_guards() {
    assert!(WEB_SHARE_HTML.len() < MAX_WEB_SHARE_HTML_BYTES);
    let v: Value = serde_json::from_str(
        &fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../contracts/rpc-contract-vectors.json"),
        )
        .unwrap(),
    )
    .unwrap();

    let carriers: Vec<Value> = TransferCarrier::ALL
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .collect();
    assert_eq!(
        v["enums"]["TransferCarrier"]["canonical_wire"],
        Value::Array(carriers)
    );
    let states: Vec<Value> = TransferState::ALL
        .iter()
        .map(|s| serde_json::to_value(s).unwrap())
        .collect();
    assert_eq!(
        v["enums"]["TransferState"]["canonical_wire"],
        Value::Array(states)
    );

    let (dir, sandbox, handle, client) = spawn_daemon("contracts").await;
    fs::write(sandbox.join("contract_share.bin"), b"sovereign-payload").unwrap();
    symlink(
        sandbox.join("missing_target.bin"),
        sandbox.join("dangling.bin"),
    )
    .unwrap();

    // 1. Default status: Web Share MUST be OFF by default.
    let st0 = serde_json::to_value(client.call("transfer.status", json!({})).await).unwrap();
    assert_contract_envelope(&v, "transfer.status", &st0);
    assert_eq!(st0["facts"]["web_share"]["active"], json!(false));

    // 2. RSI #10: Reject bare host `local_path` on offer/web_share + dangling symlink + traversal.
    for method in ["transfer.offer", "transfer.web_share"] {
        let r = client
            .call(
                method,
                json!({ "local_path": "/etc/passwd", "actor_kind": "human" }),
            )
            .await;
        assert_eq!(r.code, ResponseCode::InvalidArgument);
    }
    for rel in ["dangling.bin", "doc_\u{202E}gpj.exe", "../etc/passwd"] {
        let r = client
            .call(
                "transfer.offer",
                json!({ "rel_path": rel, "actor_kind": "human" }),
            )
            .await;
        assert_eq!(r.code, ResponseCode::InvalidArgument, "rel={rel:?}");
    }

    // 3. L-010 taint & Human-only rejections from rpc-contract-vectors.json
    for method in ["transfer.offer", "transfer.resume", "transfer.web_share"] {
        let spec = &v["rpc_methods"][method];
        let taint = client
            .call(method, spec["taint_rejection_params"].clone())
            .await;
        assert_eq!(
            serde_json::to_value(taint.code).unwrap(),
            spec["taint_expected_code"]
        );
    }
    let ws_ai = client
        .call(
            "transfer.web_share",
            v["rpc_methods"]["transfer.web_share"]["ai_rejection_params"].clone(),
        )
        .await;
    assert_eq!(ws_ai.code, ResponseCode::Unauthorized);

    // 4. Positive contract parity for offer -> resume (cross-carrier) -> web_share dry_run
    for method in ["transfer.offer", "transfer.resume", "transfer.web_share"] {
        let env = serde_json::to_value(
            client
                .call(method, v["rpc_methods"][method]["request_params"].clone())
                .await,
        )
        .unwrap();
        assert_contract_envelope(&v, method, &env);
        if method == "transfer.resume" {
            assert_eq!(env["facts"]["resume_plan"]["carrier"], json!("lan_wifi"));
            assert_eq!(env["facts"]["resume_plan"]["missing_chunks"], json!([1, 2]));
        }
        if method == "transfer.web_share" {
            assert_eq!(env["facts"]["web_share"]["active"], json!(false));
        }
    }

    // 5. RSI #06 & RSI #10 static source guard on web_share.rs + web_share_ui.rs
    let ws_src =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/web_share.rs"))
            .unwrap();
    let ui_src =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/web_share_ui.rs"))
            .unwrap();
    let lines: Vec<&str> = ui_src.lines().collect();
    for ty in ["pub enum WebShareMode", "pub struct WebShareStatusView"] {
        let idx = lines.iter().position(|l| l.contains(ty)).unwrap();
        assert!(
            !lines[idx.saturating_sub(4)..idx]
                .iter()
                .any(|l| l.contains("Deserialize")),
            "RSI #06 violation: {ty} must not derive Deserialize"
        );
    }
    assert!(
        ws_src.contains("#[serde(skip)]"),
        "RSI #10 ephemeral skip required"
    );

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave15_web_share_one_time_pin_download_wrong_pin_and_auto_destruct_e2e() {
    let (dir, sandbox, handle, client) = spawn_daemon("ws-download").await;
    let payload: Vec<u8> = (0..(512 * 1024usize))
        .map(|i| ((i * 7) ^ (i >> 5)) as u8)
        .collect();
    fs::write(sandbox.join("clip.bin"), &payload).unwrap();

    let started = client
        .call(
            "transfer.web_share",
            json!({
                "action": "start",
                "mode": "download",
                "rel_path": "clip.bin",
                "idle_timeout_secs": 60,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(started.code, ResponseCode::Ok);
    let addr = started.facts["listen_addr"].as_str().unwrap().to_string();
    let port = started.facts["port"].as_u64().unwrap();
    let pin = started.facts["pin"].as_str().unwrap().to_string();
    assert_ne!(port, 0);
    assert_ne!(port, 53317);
    assert_eq!(pin.len(), 6);
    assert!(pin.bytes().all(|b| b.is_ascii_digit()));
    assert!(started.facts["html_bytes"].as_u64().unwrap() < MAX_WEB_SHARE_HTML_BYTES as u64);

    // L-014: Zero plaintext PIN in audit log or transfer.status!
    let audit = client.call("audit.list", json!({})).await;
    let audit_str = serde_json::to_string(&audit.facts).unwrap();
    assert!(
        !audit_str.contains(&pin),
        "plaintext PIN leaked into audit log!"
    );
    let status = client.call("transfer.status", json!({})).await;
    let status_str = serde_json::to_string(&status.facts).unwrap();
    assert!(
        !status_str.contains(&pin),
        "plaintext PIN leaked into transfer.status!"
    );

    // RSI #10: dry_run MUST NOT burn or rotate the live one-time PIN!
    let dry = client
        .call(
            "transfer.web_share",
            json!({
                "action": "start",
                "mode": "download",
                "rel_path": "clip.bin",
                "dry_run": true,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(dry.code, ResponseCode::Ok);
    assert_eq!(dry.facts["web_share"]["active"], json!(true));

    // GET / serves < 15 KB zero-dep HTML with security headers.
    let (h_idx, b_idx) = http_raw(&addr, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
    assert!(h_idx.starts_with("HTTP/1.1 200 OK"));
    assert!(h_idx.contains("X-Frame-Options: DENY"));
    assert!(b_idx.len() < MAX_WEB_SHARE_HTML_BYTES);

    // Wrong PIN MUST be rejected with 403 Forbidden.
    let wrong_pin = if pin == "000000" { "999999" } else { "000000" };
    let wrong_req =
        format!("GET /download HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {wrong_pin}\r\n\r\n");
    let (h_bad, _) = http_raw(&addr, wrong_req.as_bytes()).await;
    assert!(h_bad.starts_with("HTTP/1.1 403 Forbidden"), "got {h_bad}");

    // Correct PIN streams exact file bytes and immediately self-destructs listener!
    let ok_req = format!("GET /download HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {pin}\r\n\r\n");
    let (h_ok, body_ok) = http_raw(&addr, ok_req.as_bytes()).await;
    assert!(h_ok.starts_with("HTTP/1.1 200 OK"), "got {h_ok}");
    assert_eq!(body_ok, payload);

    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(
        TcpStream::connect(&addr).await.is_err(),
        "Web Share port MUST be closed immediately after transfer completion"
    );
    let post = client.call("transfer.status", json!({})).await;
    assert_eq!(post.facts["web_share"]["active"], json!(false));
    assert_eq!(
        post.facts["web_share"]["destroy_reason"],
        json!("transfer_completed")
    );

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave15_web_share_pin_lockout_idle_timeout_and_upload_e2e() {
    let (dir, sandbox, handle, client) = spawn_daemon("ws-lockout").await;
    fs::write(sandbox.join("small.bin"), b"lockout-test").unwrap();

    // 1. 5 wrong PIN attempts trigger circuit-breaker lockout & auto-destruct.
    let s1 = client
        .call(
            "transfer.web_share",
            json!({ "action": "start", "mode": "download", "rel_path": "small.bin", "actor_kind": "human" }),
        )
        .await;
    let addr1 = s1.facts["listen_addr"].as_str().unwrap().to_string();
    let pin1 = s1.facts["pin"].as_str().unwrap().to_string();
    let bad1 = if pin1 == "111111" { "222222" } else { "111111" };
    for attempt in 1..=5 {
        let req = format!("GET /download HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {bad1}\r\n\r\n");
        let (hdr, _) = http_raw(&addr1, req.as_bytes()).await;
        if attempt < 5 {
            assert!(hdr.starts_with("HTTP/1.1 403 Forbidden"));
        } else {
            assert!(hdr.starts_with("HTTP/1.1 423 Locked"));
        }
    }
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(TcpStream::connect(&addr1).await.is_err());

    // 2. Idle timeout auto-destructs listening port and PIN verifier.
    let s2 = client
        .call(
            "transfer.web_share",
            json!({ "action": "start", "mode": "download", "rel_path": "small.bin", "idle_timeout_secs": 1, "actor_kind": "human" }),
        )
        .await;
    let addr2 = s2.facts["listen_addr"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_millis(1350)).await;
    assert!(TcpStream::connect(&addr2).await.is_err());
    let st2 = client.call("transfer.status", json!({})).await;
    assert_eq!(
        st2.facts["web_share"]["destroy_reason"],
        json!("idle_timeout")
    );

    // 3. Upload mode rejects traversal filename, accepts safe upload, verifies BLAKE3, self-destructs.
    let s3 = client
        .call(
            "transfer.web_share",
            json!({ "action": "start", "mode": "upload", "actor_kind": "human" }),
        )
        .await;
    let addr3 = s3.facts["listen_addr"].as_str().unwrap().to_string();
    let pin3 = s3.facts["pin"].as_str().unwrap().to_string();

    let bad_up = format!(
        "POST /upload HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {pin3}\r\nX-Flx-Filename: ../escape.bin\r\nContent-Length: 3\r\n\r\nabc"
    );
    let (h_trav, _) = http_raw(&addr3, bad_up.as_bytes()).await;
    assert!(h_trav.starts_with("HTTP/1.1 400 Bad Request"));

    let up_body = b"sovereign-web-share-upload-payload";
    let ok_up = format!(
        "POST /upload HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {pin3}\r\nX-Flx-Filename: inbox/photo.bin\r\nContent-Length: {}\r\n\r\n",
        up_body.len()
    );
    let mut raw_up = ok_up.into_bytes();
    raw_up.extend_from_slice(up_body);
    let (h_up, b_up) = http_raw(&addr3, &raw_up).await;
    assert!(h_up.starts_with("HTTP/1.1 200 OK"), "got {h_up}");
    let up_json: Value = serde_json::from_slice(&b_up).unwrap();
    assert_eq!(
        up_json["blake3"],
        json!(encode_hex(blake3::hash(up_body).as_bytes()))
    );
    assert_eq!(fs::read(sandbox.join("inbox/photo.bin")).unwrap(), up_body);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(TcpStream::connect(&addr3).await.is_err());

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
