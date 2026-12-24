#!/usr/bin/env bash
set -euo pipefail

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}"

# Stage 1 real performance redline verification for flxctl.
# Checks:
#   1. Release binary size <= 4.00 MB (Wave 7 tightened lean redline; target <= 2.50 MB)
#   2. Cold-start latency (10 runs each of --version and status --offline --json) < 100 ms
#   3. Real daemon idle RSS < 25.0 MB + clean socket cleanup on SIGTERM

echo "=== Building flxctl (--profile release-cli) ==="
RUSTFLAGS="$(bash scripts/release-cli-flags.sh)" cargo build --profile release-cli -p flx-cli --bin flxctl

BIN="target/release-cli/flxctl"
if [[ ! -x "$BIN" ]]; then
    echo "ERROR: release-cli binary not found at $BIN" >&2
    exit 1
fi

python3 - "$BIN" <<'PY'
import os
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

bin_path = Path(sys.argv[1]).resolve()

# 1. Binary size (Darwin arm64 Mach-O <= 4.00 MB; Linux x86_64 full-stack v1.0 ELF <= 6.00 MB)
size_bytes = bin_path.stat().st_size
size_mb = size_bytes / (1024 * 1024)
max_mb = 4.0 if sys.platform == "darwin" else 6.0
print(f"[Metric 1] Binary size: {size_mb:.2f} MB ({size_bytes} bytes) | Redline: <= {max_mb:.2f} MB")
if size_mb > max_mb:
    print(f"FAIL: binary size {size_mb:.2f} MB > {max_mb:.2f} MB", file=sys.stderr)
    sys.exit(1)

# 2. Cold-start latency (1 warmup to avoid macOS AMFI first-link scan + 10 measured runs each)
subprocess.run([str(bin_path), "--version"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)

def measure_cmd(args, runs=10):
    samples = []
    for _ in range(runs):
        t0 = time.perf_counter()
        proc = subprocess.run(
            [str(bin_path), *args],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
        )
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        samples.append(elapsed_ms)
    samples.sort()
    median = statistics.median(samples)
    p95_idx = min(len(samples) - 1, int(round(0.95 * (len(samples) - 1))))
    p95 = samples[p95_idx]
    return median, p95, samples

ver_med, ver_p95, _ = measure_cmd(["--version"])
off_med, off_p95, _ = measure_cmd(["status", "--offline", "--json"])
print(
    f"[Metric 2a] flxctl --version (10 runs): median={ver_med:.2f} ms, p95={ver_p95:.2f} ms | Redline: < 100 ms"
)
print(
    f"[Metric 2b] flxctl status --offline --json (10 runs): median={off_med:.2f} ms, p95={off_p95:.2f} ms | Redline: < 100 ms"
)
if ver_p95 >= 100.0 or off_p95 >= 100.0:
    print("FAIL: cold-start latency exceeded 100 ms redline", file=sys.stderr)
    sys.exit(1)

# 3. Daemon idle RSS + clean socket cleanup
with tempfile.TemporaryDirectory(prefix="flx-bench-") as tmpdir:
    sock_path = Path(tmpdir) / "flx.sock"
    token_path = Path(tmpdir) / "flx.token"
    daemon = subprocess.Popen(
        [
            str(bin_path),
            "daemon",
            "--socket",
            str(sock_path),
            "--token-file",
            str(token_path),
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    try:
        # Wait for socket + token file
        deadline = time.time() + 5.0
        while time.time() < deadline:
            if sock_path.exists() and token_path.exists():
                break
            if daemon.poll() is not None:
                stderr = daemon.stderr.read().decode("utf-8", errors="replace")
                raise RuntimeError(f"daemon exited early: {stderr}")
            time.sleep(0.05)
        if not sock_path.exists():
            raise RuntimeError("daemon socket did not appear within 5s")

        # Settle briefly
        time.sleep(0.8)

        ps_bin = "/usr/bin/ps" if Path("/usr/bin/ps").exists() else "ps"
        ps_out = subprocess.check_output(
            [ps_bin, "-o", "rss=", "-p", str(daemon.pid)], text=True
        ).strip()
        rss_kb = int(ps_out)
        rss_mb = rss_kb / 1024.0
        print(f"[Metric 3] flxctl daemon idle RSS: {rss_mb:.2f} MB ({rss_kb} KB) | Redline: < 25.00 MB")
        if rss_mb >= 25.0:
            print(f"FAIL: daemon RSS {rss_mb:.2f} MB >= 25.00 MB", file=sys.stderr)
            sys.exit(1)
    finally:
        daemon.send_signal(signal.SIGTERM)
        try:
            daemon.wait(timeout=5.0)
        except subprocess.TimeoutExpired:
            daemon.kill()
            daemon.wait()

    if sock_path.exists():
        print(f"FAIL: daemon socket was not cleaned up at {sock_path}", file=sys.stderr)
        sys.exit(1)
    print("[Metric 4] Daemon graceful shutdown & UDS socket cleanup: PASS")

print("✅ Stage 1 performance redlines ALL PASSED.")
PY
