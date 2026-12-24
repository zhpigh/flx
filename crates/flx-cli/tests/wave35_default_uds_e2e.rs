//! Wave 35 P0-1 zero-mock CLI default-config startup E2E test:
//! Verifies `flxctl daemon` and `flxctl --json status` work out-of-the-box with NO `--socket`
//! or `--token-file` flags under `$XDG_RUNTIME_DIR/flx/` (`0700` dir, `0600` socket/token).

use std::fs;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

fn unique_xdg_dir() -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "f35-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

#[test]
fn p0_1_flxctl_default_config_starts_and_answers_status_without_socket_flag() {
    let bin = env!("CARGO_BIN_EXE_flxctl");
    let xdg = unique_xdg_dir();
    let expected_dir = xdg.join("flx");
    let expected_sock = expected_dir.join("flx.sock");
    let expected_tok = expected_dir.join("flx.token");

    let mut child = Command::new(bin)
        .env("XDG_RUNTIME_DIR", &xdg)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn flxctl daemon with default paths");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if expected_sock.exists() && expected_tok.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        expected_sock.exists() && expected_tok.exists(),
        "default daemon must create {} and {}",
        expected_sock.display(),
        expected_tok.display()
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&expected_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&expected_sock).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&expected_tok).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    let status_out = Command::new(bin)
        .env("XDG_RUNTIME_DIR", &xdg)
        .args(["--json", "status"])
        .output()
        .expect("run flxctl --json status with default paths");

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&xdg);

    assert!(
        status_out.status.success(),
        "flxctl --json status failed: stderr={}",
        String::from_utf8_lossy(&status_out.stderr)
    );
    let parsed: Value =
        serde_json::from_slice(&status_out.stdout).expect("parse status json envelope");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["code"], "OK");
}

#[cfg(target_os = "macos")]
#[test]
fn p1_macos_default_app_support_socket_and_legacy_fallback() {
    use std::os::unix::fs::PermissionsExt;

    let bin = env!("CARGO_BIN_EXE_flxctl");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() % 1_000_000_000)
        .unwrap_or(0);
    // Keep HOME short so `<HOME>/Library/Application Support/flx/flx.sock` stays strictly < 96 bytes.
    let fake_home = std::path::PathBuf::from(format!("/tmp/fh-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&fake_home).unwrap();
    fs::set_permissions(&fake_home, fs::Permissions::from_mode(0o700)).unwrap();

    let app_support_dir = fake_home
        .join("Library")
        .join("Application Support")
        .join("flx");
    let app_sock = app_support_dir.join("flx.sock");
    let app_tok = app_support_dir.join("flx.token");
    assert!(
        app_sock.as_os_str().len() < 100,
        "test app_sock path too long: {}",
        app_sock.display()
    );

    // 1. Default `flxctl daemon` (no --socket, no XDG_RUNTIME_DIR) binds ~/Library/Application Support/flx/
    let mut primary = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn macOS default daemon");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !(app_sock.exists() && app_tok.exists()) {
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        app_sock.exists() && app_tok.exists(),
        "macOS default daemon must create {} and {}",
        app_sock.display(),
        app_tok.display()
    );
    assert_eq!(
        fs::metadata(&app_support_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&app_sock).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(&app_tok).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let st1 = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .args(["--json", "status"])
        .output()
        .expect("status against Application Support default");
    assert!(st1.status.success());
    let p1: Value = serde_json::from_slice(&st1.stdout).unwrap();
    assert_eq!(p1["code"], "OK");

    let _ = primary.kill();
    let _ = primary.wait();
    let _ = fs::remove_file(&app_sock);
    let _ = fs::remove_file(&app_tok);

    // 2. When only legacy ~/.flx/run/flx.sock exists, client falls back to ~/.flx/run/flx.sock.
    let legacy_dir = fake_home.join(".flx").join("run");
    let legacy_sock = legacy_dir.join("flx.sock");
    let legacy_tok = legacy_dir.join("flx.token");
    let mut legacy = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .args([
            "--socket",
            legacy_sock.to_str().unwrap(),
            "--token-file",
            legacy_tok.to_str().unwrap(),
            "daemon",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn legacy ~/.flx/run daemon");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !(legacy_sock.exists() && legacy_tok.exists()) {
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(legacy_sock.exists() && legacy_tok.exists());

    let st2 = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .args(["--json", "status"])
        .output()
        .expect("status falling back to legacy ~/.flx/run");
    assert!(st2.status.success());
    let p2: Value = serde_json::from_slice(&st2.stdout).unwrap();
    assert_eq!(p2["code"], "OK");
    assert_eq!(p2["facts"]["mode"], "rule");

    // 3. When BOTH exist, ~/Library/Application Support/flx/flx.sock wins over ~/.flx/run/flx.sock.
    let mut primary2 = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn primary Application Support daemon alongside legacy");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !(app_sock.exists() && app_tok.exists()) {
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(app_sock.exists() && app_tok.exists());

    // Mutate only primary daemon to mode=global; legacy remains mode=rule.
    let mode_set = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .args([
            "--socket",
            app_sock.to_str().unwrap(),
            "--token-file",
            app_tok.to_str().unwrap(),
            "--json",
            "mode",
            "global",
        ])
        .output()
        .expect("set primary daemon to global mode");
    assert!(mode_set.status.success());

    let st3 = Command::new(bin)
        .env_remove("XDG_RUNTIME_DIR")
        .env("HOME", &fake_home)
        .args(["--json", "status"])
        .output()
        .expect("status preferring Application Support over legacy");
    let _ = primary2.kill();
    let _ = primary2.wait();
    let _ = legacy.kill();
    let _ = legacy.wait();
    let _ = fs::remove_dir_all(&fake_home);

    assert!(st3.status.success());
    let p3: Value = serde_json::from_slice(&st3.stdout).unwrap();
    assert_eq!(p3["code"], "OK");
    assert_eq!(
        p3["facts"]["mode"], "global",
        "macOS client must prefer ~/Library/Application Support/flx/flx.sock over ~/.flx/run/flx.sock"
    );
}
