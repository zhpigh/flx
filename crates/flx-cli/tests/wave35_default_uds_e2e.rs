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
    let dir = std::env::temp_dir().join(format!("flx-w35-xdg-{}-{nanos}", std::process::id()));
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
