use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[test]
fn cli_pair_create_inspect_and_negative_controls() {
    let out = Command::new(flxctl_bin())
        .args([
            "pair",
            "create",
            "--relay",
            "https://relay.flx.example:443",
            "--ttl-secs",
            "300",
            "--json",
        ])
        .output()
        .expect("run flxctl pair create");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let env: Value = serde_json::from_slice(&out.stdout).expect("valid JSON envelope");
    assert_eq!(env["ok"], true);
    assert_eq!(env["code"], "OK");
    assert_eq!(env["step_id"], "pair.create");
    assert_eq!(env["facts"]["zero_audit_plaintext"], true);
    let uri = env["facts"]["uri"].as_str().expect("uri string");
    let tok_fp = env["facts"]["token_fingerprint_sha256"]
        .as_str()
        .expect("fingerprint");
    assert!(uri.starts_with("flx://pair?relay="));
    assert_eq!(tok_fp.len(), 64);
    assert_eq!(env["facts"]["auth_domain_separated"], true);

    let raw_tok = uri
        .split('&')
        .find_map(|kv| kv.strip_prefix("token="))
        .expect("token param");

    // Inspect valid URI -> must succeed and NEVER echo plaintext token
    let insp = Command::new(flxctl_bin())
        .args(["pair", "inspect", uri, "--json"])
        .output()
        .expect("run flxctl pair inspect");
    assert!(insp.status.success());
    let insp_stdout = String::from_utf8_lossy(&insp.stdout);
    assert!(
        !insp_stdout.contains(raw_tok),
        "inspect output leaked plaintext token"
    );
    let insp_env: Value = serde_json::from_str(&insp_stdout).expect("valid inspect JSON");
    assert_eq!(insp_env["ok"], true);
    assert_eq!(insp_env["code"], "OK");
    assert_eq!(insp_env["facts"]["valid"], true);
    assert_eq!(insp_env["facts"]["token_fingerprint_sha256"], tok_fp);
    assert_eq!(
        insp_env["facts"]["relay_url"],
        "https://relay.flx.example:443"
    );

    // Negative control: expired or malformed URI exits with code 2 & INVALID_ARGUMENT
    let bad = Command::new(flxctl_bin())
        .args(["pair", "inspect", "http://evil.example/pair", "--json"])
        .output()
        .expect("run invalid pair inspect");
    assert_eq!(bad.status.code(), Some(2));
    let bad_env: Value = serde_json::from_slice(&bad.stdout).expect("valid error JSON");
    assert_eq!(bad_env["ok"], false);
    assert_eq!(bad_env["code"], "INVALID_ARGUMENT");
}

#[cfg(unix)]
#[test]
fn cli_relay_starts_accepts_tcp_and_exits_cleanly_on_sigterm() {
    let mut child = Command::new(flxctl_bin())
        .args([
            "relay",
            "--listen",
            "127.0.0.1:0",
            "--resume-grace-secs",
            "5",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn flxctl relay");

    let stdout = child.stdout.take().expect("piped stdout");
    let mut reader = BufReader::new(stdout);
    let mut ready_line = String::new();
    reader
        .read_line(&mut ready_line)
        .expect("read ready JSON line");
    let ready: Value = serde_json::from_str(&ready_line).expect("parse ready JSON");
    assert_eq!(ready["ok"], true);
    assert_eq!(ready["code"], "OK");
    assert_eq!(ready["step_id"], "relay.listen");
    assert_eq!(ready["facts"]["zero_disk_persistence"], true);
    assert_eq!(ready["facts"]["plaintext_token_stored"], false);
    let addr = ready["facts"]["listen_addr"].as_str().expect("listen_addr");

    // Verify relay TCP port is genuinely listening
    let conn = TcpStream::connect_timeout(&addr.parse().unwrap(), Duration::from_secs(2))
        .expect("connect to live flxctl relay");
    drop(conn);

    // Send SIGTERM via POSIX kill utility (zero unsafe code!)
    let kill_rc = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .expect("send SIGTERM");
    assert!(kill_rc.success());

    let status = child.wait().expect("wait relay exit");
    assert!(status.success(), "expected exit 0 on SIGTERM, got {status}");
}
