#!/usr/bin/env bash
set -euo pipefail

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}"

# Full-stack live E2E verification against a real release-cli flxctl binary & running daemon (0 mocks).
# Covers 11 end-to-end chains:
#   1. status --json (two-layer envelope, monotonic state_version, 6 themes, >=200 locales, mixed_listen) + read-only sysproxy status
#   2. import (Clash YAML, Shadowrocket .conf, Surge .conf, wg-quick .conf, legacy weak-crypto warning, standard URI)
#   3. Live Mixed inbound HTTP CONNECT + SOCKS5 bidirectional data roundtrip against local echo server
#   4. AI isolated_proxy create -> live traffic roundtrip -> revoke -> verify port closed
#   5. AI 2PC Dead-Man's Switch auto-rollback + UntrustedExternal taint rejection (mode.set, killswitch.set, heal.run, liquid.policy)
#   6. flxctl heal & flxctl mesh status/peers real end-state truth
#   7. flxctl mcp real stdio subprocess (initialize + 16 tools/list + tools/call)
#   8. scripts/test-ffi-c-harness.sh real C11 Release static link & execution (panic=unwind)
#   9. Live Liquid Mesh: flxctl liquid status --json + flxctl liquid route github.com --qos ControlTunnel --json
#  10. SIGTERM graceful daemon shutdown -> socket & token cleanup, 0 leftover processes
#  11. Live release-cli flxctl relay --listen 127.0.0.1:0 -> flxctl pair create/inspect -> SIGTERM graceful shutdown (0 leftover processes)

echo "=== [Wave 8A Live E2E] Building release-cli flxctl ==="
RUSTFLAGS="$(bash scripts/release-cli-flags.sh)" cargo build --profile release-cli -p flx-cli --bin flxctl

BIN="target/release-cli/flxctl"
if [[ ! -x "$BIN" ]]; then
    echo "ERROR: release-cli binary missing at $BIN" >&2
    exit 1
fi

PY_PID=""
cleanup_trap() {
    local sig="$1"
    if [[ -n "$PY_PID" ]] && kill -0 "$PY_PID" 2>/dev/null; then
        kill -TERM "$PY_PID" 2>/dev/null || true
        wait "$PY_PID" 2>/dev/null || true
    fi
    exit $((128 + sig))
}
trap 'cleanup_trap 15' TERM
trap 'cleanup_trap 2' INT

python3 - "$BIN" <<'PY' &
import ipaddress
import json
import os
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

bin_path = Path(sys.argv[1]).resolve()
repo_root = Path.cwd().resolve()


class LoopbackEchoServer:
    def __init__(self):
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(32)
        self.port = self.sock.getsockname()[1]
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    def _serve(self):
        self.sock.settimeout(0.2)
        while not self._stop.is_set():
            try:
                conn, _ = self.sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    @staticmethod
    def _handle(conn: socket.socket):
        with conn:
            while True:
                data = conn.recv(4096)
                if not data:
                    break
                conn.sendall(data)

    def close(self):
        self._stop.set()
        try:
            self.sock.close()
        except OSError:
            pass


def run_cli(sock_path: Path, tok_path: Path, args: list[str], expect_rc: int | None = 0) -> dict:
    cmd = [
        str(bin_path),
        "--socket",
        str(sock_path),
        "--token-file",
        str(tok_path),
        "--json",
        *args,
    ]
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if expect_rc is not None and proc.returncode != expect_rc:
        raise AssertionError(
            f"CLI {' '.join(args)} exited {proc.returncode} (expected {expect_rc})\n"
            f"stdout: {proc.stdout}\nstderr: {proc.stderr}"
        )
    return json.loads(proc.stdout)


def uds_rpc(sock_path: Path, token: str, method: str, params: dict) -> dict:
    req = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
        "token": token,
        "locale": "en",
    }
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.settimeout(5.0)
        s.connect(str(sock_path))
        s.sendall((json.dumps(req) + "\n").encode("utf-8"))
        buf = b""
        while not buf.endswith(b"\n"):
            chunk = s.recv(4096)
            if not chunk:
                break
            buf += chunk
    resp = json.loads(buf.decode("utf-8"))
    return resp["result"]


def require(cond: bool, msg: str = "assertion failed") -> None:
    if not cond:
        raise SystemExit(f"FAIL: {msg}")


def http_connect_echo(proxy_host: str, proxy_port: int, target_port: int, payload: bytes):
    with socket.create_connection((proxy_host, proxy_port), timeout=5.0) as s:
        s.settimeout(5.0)
        req = (
            f"CONNECT 127.0.0.1:{target_port} HTTP/1.1\r\n"
            f"Host: 127.0.0.1:{target_port}\r\n\r\n"
        ).encode("ascii")
        s.sendall(req)
        hdr = b""
        while b"\r\n\r\n" not in hdr:
            chunk = s.recv(1024)
            if not chunk:
                raise SystemExit("FAIL: EOF during HTTP CONNECT response")
            hdr += chunk
        status_line = hdr.split(b"\r\n", 1)[0].decode("ascii", errors="replace")
        require(" 200" in status_line, f"HTTP CONNECT failed: {status_line}")
        s.sendall(payload)
        got = b""
        while len(got) < len(payload):
            chunk = s.recv(len(payload) - len(got))
            if not chunk:
                raise SystemExit("FAIL: EOF during HTTP CONNECT echo")
            got += chunk
        require(got == payload, f"HTTP CONNECT echo mismatch: {got!r} != {payload!r}")


def socks5_echo(proxy_host: str, proxy_port: int, target_port: int, payload: bytes):
    with socket.create_connection((proxy_host, proxy_port), timeout=5.0) as s:
        s.settimeout(5.0)
        s.sendall(b"\x05\x01\x00")
        auth = s.recv(2)
        require(auth == b"\x05\x00", f"SOCKS5 greeting failed: {auth!r}")
        req = b"\x05\x01\x00\x01" + socket.inet_aton("127.0.0.1") + struct.pack("!H", target_port)
        s.sendall(req)
        rep = b""
        while len(rep) < 10:
            chunk = s.recv(10 - len(rep))
            if not chunk:
                raise SystemExit("FAIL: EOF during SOCKS5 reply")
            rep += chunk
        require(rep[0] == 0x05 and rep[1] == 0x00, f"SOCKS5 CONNECT failed: {rep!r}")
        s.sendall(payload)
        got = b""
        while len(got) < len(payload):
            chunk = s.recv(len(payload) - len(got))
            if not chunk:
                raise SystemExit("FAIL: EOF during SOCKS5 echo")
            got += chunk
        require(got == payload, f"SOCKS5 echo mismatch: {got!r} != {payload!r}")


def parse_host_port(addr: str) -> tuple[str, int]:
    host, port_s = addr.rsplit(":", 1)
    return host.strip("[]"), int(port_s)


def _handle_term(signum, _frame):
    raise SystemExit(128 + signum)


signal.signal(signal.SIGTERM, _handle_term)
signal.signal(signal.SIGINT, _handle_term)

echo = LoopbackEchoServer()
try:
  with tempfile.TemporaryDirectory(prefix="flx-e2e-live-") as tmp:
    tmpdir = Path(tmp)
    sock_path = tmpdir / "flx.sock"
    tok_path = tmpdir / "flx.token"
    profile_path = tmpdir / "profile.json"

    daemon = subprocess.Popen(
        [
            str(bin_path),
            "daemon",
            "--socket",
            str(sock_path),
            "--token-file",
            str(tok_path),
            "--profile",
            str(profile_path),
            "--confirm-ms",
            "600",
            "--mixed-listen",
            "127.0.0.1:0",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )

    try:
        deadline = time.time() + 8.0
        while time.time() < deadline:
            if sock_path.exists() and tok_path.exists() and tok_path.stat().st_size > 0:
                break
            if daemon.poll() is not None:
                err = daemon.stderr.read().decode("utf-8", errors="replace")
                raise RuntimeError(f"daemon exited prematurely: {err}")
            time.sleep(0.05)
        require(sock_path.exists() and tok_path.exists(), "daemon socket/token did not appear")
        token = tok_path.read_text(encoding="utf-8").strip()

        # --- Check 1: status --json & read-only sysproxy status ---
        st = run_cli(sock_path, tok_path, ["status"])
        require(st["ok"] is True and st["code"] == "OK", f"status failed: {st}")
        require("active_locale" in st and "message_key" in st and "message" in st, "status missing envelope keys")
        v0 = st["facts"]["state_version"]
        require(isinstance(v0, int), "state_version not int")
        require(len(st["facts"]["available_themes"]) == 6, "expected 6 available_themes")
        require(st["facts"]["supported_locales_count"] >= 200, "supported_locales_count < 200")
        mixed_listen = st["facts"]["mixed_listen"]
        require(isinstance(mixed_listen, str) and mixed_listen.startswith("127.0.0.1:"), f"bad mixed_listen: {mixed_listen}")
        mixed_host, mixed_port = parse_host_port(mixed_listen)
        require(mixed_port > 0, "mixed_port must be > 0")
        sp = run_cli(sock_path, tok_path, ["sysproxy", "status"])
        require(sp["ok"] is True and sp["facts"]["managed_active"] is False, f"sysproxy status failed: {sp}")
        print(
            f"[Check 1/11] status --json + read-only sysproxy PASS "
            f"(v={v0}, themes=6, locales={st['facts']['supported_locales_count']}, mixed={mixed_listen})"
        )

        # --- Check 2: import all 6 real formats ---
        clash_file = tmpdir / "clash.yaml"
        clash_file.write_text(
            "proxies:\n"
            "  - name: Clash-SS-HK\n"
            "    type: ss\n"
            "    server: hk-clash.example.com\n"
            "    port: 8388\n"
            "    cipher: aes-256-gcm\n"
            "    password: demo-clash-password\n",
            encoding="utf-8",
        )
        shadowrocket_file = tmpdir / "shadowrocket.conf"
        shadowrocket_file.write_text(
            "[General]\nbypass-system = true\n\n[Proxy]\n"
            "SR-Trojan = trojan, sr.example.com, 443, password=demo-sr-pw, sni=sr.example.com\n",
            encoding="utf-8",
        )
        surge_file = tmpdir / "surge.conf"
        surge_file.write_text(
            "[General]\nipv6 = true\n\n[Proxy]\n"
            "Surge-Hy2 = hysteria2, surge.example.com, 443, password=demo-hy2-pw, sni=surge.example.com\n"
            "\n[Rule]\nDOMAIN-SUFFIX,example.org,Surge-Hy2\nFINAL,DIRECT\n",
            encoding="utf-8",
        )
        wg_file = tmpdir / "wg-quick.conf"
        wg_file.write_text(
            "[Interface]\n"
            "PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\n"
            "Address = 10.66.0.2/32\n\n"
            "[Peer]\n"
            "PublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\n"
            "AllowedIPs = 0.0.0.0/0\n"
            "Endpoint = wg.example.com:51820\n",
            encoding="utf-8",
        )
        legacy_file = tmpdir / "legacy.conf"
        legacy_file.write_text(
            "[PPTP]\nname = Legacy-PPTP-Warn\nserver = pptp.example.com\npassword = old-pw\n",
            encoding="utf-8",
        )
        vless_uri = (
            "vless://550e8400-e29b-41d4-a716-446655440000@vless.example.com:443"
            "?security=tls&sni=vless.example.com&type=ws&path=%2Fws#URI-VLESS-Edge"
        )

        prev_ver = v0
        for label, src in [
            ("clash_yaml", str(clash_file)),
            ("shadowrocket_conf", str(shadowrocket_file)),
            ("surge_conf", str(surge_file)),
            ("wg_quick_conf", str(wg_file)),
            ("legacy_warn", str(legacy_file)),
            ("standard_uri", vless_uri),
        ]:
            imp = run_cli(sock_path, tok_path, ["import", src])
            require(imp["ok"] is True, f"import {label} failed: {imp}")
            ver = imp["facts"]["state_version"]
            require(ver > prev_ver, f"state_version did not increase for {label}")
            prev_ver = ver
            if label == "legacy_warn":
                warns = imp["facts"].get("legacy_warnings", [])
                require(len(warns) >= 1, f"expected legacy weak-crypto warning, got {imp}")

        nodes_env = run_cli(sock_path, tok_path, ["nodes"])
        node_names = {n["name"] for n in nodes_env["facts"]["nodes"]}
        for expected in [
            "Clash-SS-HK",
            "SR-Trojan",
            "Surge-Hy2",
            "Legacy-PPTP-Warn",
            "URI-VLESS-Edge",
        ]:
            require(expected in node_names, f"missing imported node {expected} in {node_names}")
        print(f"[Check 2/11] import 6 formats (Clash/SR/Surge/wg-quick/legacy-warn/URI) PASS (nodes={len(node_names)})")

        # --- Check 3: Live Mixed inbound HTTP CONNECT + SOCKS5 roundtrip ---
        http_connect_echo(mixed_host, mixed_port, echo.port, b"wave6a-live-http-connect-echo!")
        socks5_echo(mixed_host, mixed_port, echo.port, b"wave6a-live-socks5-echo-payload!")
        print(f"[Check 3/11] Live Mixed inbound HTTP CONNECT + SOCKS5 roundtrip PASS (mixed={mixed_listen} -> echo={echo.port})")

        # --- Check 4: AI isolated_proxy create -> live traffic -> revoke -> verify closed ---
        iso = run_cli(
            sock_path,
            tok_path,
            ["isolated-proxy", "create", "--outbound", "direct", "--ttl", "60", "--actor", "ai"],
        )
        require(iso["ok"] is True, f"isolated-proxy create failed: {iso}")
        proxy_id = iso["facts"]["proxy"]["proxy_id"]
        iso_addr = iso["facts"]["proxy"]["listen_addr"]
        iso_host, iso_port = parse_host_port(iso_addr)
        http_connect_echo(iso_host, iso_port, echo.port, b"wave6a-isolated-proxy-live-data!")
        rev = run_cli(sock_path, tok_path, ["isolated-proxy", "revoke", proxy_id])
        require(rev["ok"] is True, f"isolated-proxy revoke failed: {rev}")
        time.sleep(0.15)
        closed_ok = False
        try:
            with socket.create_connection((iso_host, iso_port), timeout=1.0):
                pass
        except OSError:
            closed_ok = True
        require(closed_ok, f"isolated proxy {iso_addr} remained open after revoke")
        print(f"[Check 4/11] AI isolated_proxy live traffic + revoke close verify PASS ({proxy_id} @ {iso_addr})")

        # --- Check 5: AI 2PC Dead-Man's Switch auto-rollback + UntrustedExternal taint rejection ---
        propose = run_cli(sock_path, tok_path, ["mode", "global", "--actor", "ai"])
        require(propose["code"] == "APPROVAL_REQUIRED", f"expected APPROVAL_REQUIRED, got {propose}")
        tx_id = propose["facts"]["pending_tx"]["tx_id"]
        require(bool(tx_id), "missing pending tx_id")
        time.sleep(0.95)
        after_rb = run_cli(sock_path, tok_path, ["status"])
        require(after_rb["facts"]["mode"] == "rule", f"2PC failed to auto-rollback: {after_rb['facts']}")
        require(after_rb["facts"].get("pending_tx") is None, "pending_tx not cleared after rollback")

        for method, params in [
            ("mode.set", {"mode": "global", "actor_kind": "ai", "actor_id": "ext", "trust": "untrusted_external"}),
            ("killswitch.set", {"armed": False, "actor_kind": "ai", "actor_id": "ext", "trust": "untrusted_external"}),
            ("heal.run", {"target": f"127.0.0.1:{echo.port}", "actor_kind": "ai", "actor_id": "ext", "trust": "untrusted_external"}),
            ("liquid.policy", {"share_egress": "off", "actor_kind": "ai", "actor_id": "ext", "trust": "untrusted_external"}),
        ]:
            res = uds_rpc(sock_path, token, method, params)
            require(res["code"] == "UNAUTHORIZED", f"expected UNAUTHORIZED for untrusted {method}, got {res}")
        print(f"[Check 5/11] AI 2PC Dead-Man's Switch rollback ({tx_id}) + UntrustedExternal taint guard PASS")

        # --- Check 6: flxctl heal & flxctl mesh status/peers ---
        heal_env = run_cli(sock_path, tok_path, ["heal", f"127.0.0.1:{echo.port}"])
        require(heal_env["ok"] is True, f"heal failed: {heal_env}")
        mesh_st = run_cli(sock_path, tok_path, ["mesh", "status"])
        require(mesh_st["ok"] is True, f"mesh status failed: {mesh_st}")
        mesh_obj = mesh_st["facts"]["mesh"]
        vip = ipaddress.ip_address(mesh_obj["local_virtual_ip"])
        require(vip in ipaddress.ip_network("100.64.0.0/10"), f"unexpected mesh VIP: {vip}")
        require("overall_truth" in mesh_obj, "mesh status missing overall_truth")
        mesh_peers = run_cli(sock_path, tok_path, ["mesh", "peers"])
        require(mesh_peers["ok"] is True, f"mesh peers failed: {mesh_peers}")
        print(
            f"[Check 6/11] flxctl heal + mesh status/peers PASS "
            f"(mesh_vip={mesh_obj['local_virtual_ip']}, node_id={mesh_obj['local_node_id'][:12]}..., truth={mesh_obj['overall_truth']})"
        )

        # --- Check 7: flxctl mcp real stdio subprocess (21 tools) ---
        mcp_proc = subprocess.Popen(
            [
                str(bin_path),
                "--socket",
                str(sock_path),
                "--token-file",
                str(tok_path),
                "mcp",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            def mcp_call(req_obj: dict) -> dict:
                require(bool(mcp_proc.stdin and mcp_proc.stdout), "MCP stdio streams unavailable")
                mcp_proc.stdin.write(json.dumps(req_obj) + "\n")
                mcp_proc.stdin.flush()
                line = mcp_proc.stdout.readline()
                require(bool(line), "EOF from MCP stdio server")
                return json.loads(line)

            init_resp = mcp_call({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
            require("serverInfo" in init_resp["result"], "MCP initialize missing serverInfo")
            list_resp = mcp_call({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
            tools = list_resp["result"]["tools"]
            require(len(tools) == 21, f"expected 21 MCP tools, got {len(tools)}")
            call_resp = mcp_call({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {"name": "flx_status", "arguments": {}},
            })
            require(call_resp["result"].get("isError") is not True, f"flx_status MCP error: {call_resp}")
            liq_mcp = mcp_call({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {"name": "flx_liquid_route", "arguments": {"target": "github.com", "qos_class": "ControlTunnel"}},
            })
            require(liq_mcp["result"].get("isError") is not True, f"flx_liquid_route MCP error: {liq_mcp}")
            require(
                liq_mcp["result"]["structuredContent"]["facts"]["decision"]["qos_class"] == "control_tunnel",
                f"unexpected qos_class: {liq_mcp}",
            )
            print(f"[Check 7/11] flxctl mcp real stdio subprocess PASS (tools={len(tools)})")
        finally:
            if mcp_proc.stdin:
                mcp_proc.stdin.close()
            try:
                mcp_proc.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                mcp_proc.kill()
                mcp_proc.wait(timeout=5.0)

        # --- Check 8: Real C11 flx-ffi static link & execution harness ---
        ffi = subprocess.run(
            ["bash", "scripts/test-ffi-c-harness.sh"],
            cwd=str(repo_root),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        require(ffi.returncode == 0, f"FFI C11 harness failed:\n{ffi.stdout}\n{ffi.stderr}")
        print("[Check 8/11] scripts/test-ffi-c-harness.sh real C11 Release static link & run PASS")

        # --- Check 9: Live Liquid Mesh CLI status + route (two-layer envelope verification) ---
        liq_st = run_cli(sock_path, tok_path, ["liquid", "status"])
        require(liq_st["ok"] is True and liq_st["code"] == "OK", f"liquid status failed: {liq_st}")
        require("active_locale" in liq_st and "message_key" in liq_st and "message" in liq_st, "liquid status missing envelope")
        require(liq_st["facts"]["liquid"]["end_state_truth"] == "verified", f"liquid end_state_truth: {liq_st}")
        require(liq_st["facts"]["liquid"]["share_egress"] == "auto", f"liquid share_egress: {liq_st}")

        liq_rt = run_cli(sock_path, tok_path, ["liquid", "route", "github.com", "--qos", "ControlTunnel"])
        require(liq_rt["ok"] is True and liq_rt["code"] == "OK", f"liquid route failed: {liq_rt}")
        require("active_locale" in liq_rt and "message_key" in liq_rt and "message" in liq_rt, "liquid route missing envelope")
        dec = liq_rt["facts"]["decision"]
        require(dec["target"] == "github.com", f"target mismatch: {dec}")
        require(dec["qos_class"] == "control_tunnel", f"qos_class mismatch: {dec}")
        require(dec["selected_kind"] == "local_direct", f"selected_kind mismatch: {dec}")
        require(dec["end_state_truth"] == "verified", f"end_state_truth mismatch: {dec}")
        require(isinstance(dec["alternatives_considered"], list), "alternatives_considered must be list")
        print(
            f"[Check 9/11] Live Liquid Mesh status + route (github.com ControlTunnel -> {dec['selected_kind']}) PASS"
        )

    finally:
        # --- Check 10: SIGTERM graceful shutdown -> socket/token cleanup + 0 leftover processes ---
        pid = daemon.pid
        daemon.send_signal(signal.SIGTERM)
        try:
            rc = daemon.wait(timeout=5.0)
        except subprocess.TimeoutExpired:
            daemon.kill()
            daemon.wait()
            raise SystemExit("FAIL: daemon did not exit within 5s after SIGTERM")

    require(rc == 0, f"daemon exited with non-zero rc={rc} on SIGTERM")
    require(not sock_path.exists(), f"socket file left behind at {sock_path}")
    require(not tok_path.exists(), f"token file left behind at {tok_path}")
    try:
        os.kill(pid, 0)
        raise SystemExit(f"FAIL: daemon process {pid} still alive after SIGTERM")
    except ProcessLookupError:
        pass
    print("[Check 10/11] SIGTERM graceful shutdown + socket/token cleanup + 0 leftover processes PASS")

    # --- Check 11: Live Release flxctl relay + flxctl pair create/inspect + SIGTERM graceful exit ---
    relay_proc = subprocess.Popen(
        [str(bin_path), "relay", "--listen", "127.0.0.1:0", "--resume-grace-secs", "5", "--json"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    relay_pid = relay_proc.pid
    try:
        require(relay_proc.stdout is not None, "relay stdout missing")
        ready_line = relay_proc.stdout.readline()
        require(bool(ready_line), "flxctl relay emitted no ready JSON line")
        ready = json.loads(ready_line)
        require(ready["ok"] is True and ready["code"] == "OK", f"relay ready failed: {ready}")
        require(ready["facts"]["zero_disk_persistence"] is True, "relay zero_disk_persistence mismatch")
        require(ready["facts"]["plaintext_token_stored"] is False, "relay plaintext_token_stored mismatch")
        relay_addr = ready["facts"]["listen_addr"]
        r_host, r_port = parse_host_port(relay_addr)
        require(r_port > 0, "relay port must be > 0")
        with socket.create_connection((r_host, r_port), timeout=2.0):
            pass

        pair_create = subprocess.run(
            [str(bin_path), "pair", "create", "--relay", f"tcp://{relay_addr}", "--ttl-secs", "120", "--json"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=True,
        )
        created = json.loads(pair_create.stdout)
        require(created["ok"] is True and created["code"] == "OK", f"pair create failed: {created}")
        pair_uri = created["facts"]["uri"]
        tok_fp = created["facts"]["token_fingerprint_sha256"]
        require(pair_uri.startswith("flx://pair?relay=") and len(tok_fp) == 64, f"bad pair uri/fp: {created}")
        require(created["facts"]["auth_domain_separated"] is True, "auth_domain_separated must be True")
        raw_tok = [kv.split("=", 1)[1] for kv in pair_uri.split("&") if kv.startswith("token=")][0]

        pair_inspect = subprocess.run(
            [str(bin_path), "pair", "inspect", pair_uri, "--json"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=True,
        )
        require(raw_tok not in pair_inspect.stdout, "pair inspect leaked plaintext token")
        inspected = json.loads(pair_inspect.stdout)
        require(inspected["ok"] is True and inspected["facts"]["valid"] is True, f"pair inspect failed: {inspected}")
        require(inspected["facts"]["token_fingerprint_sha256"] == tok_fp, "token_fingerprint_sha256 mismatch")
        require(inspected["facts"]["relay_url"] == f"tcp://{relay_addr}", "relay_url mismatch")
    finally:
        relay_proc.send_signal(signal.SIGTERM)
        try:
            relay_rc = relay_proc.wait(timeout=5.0)
        except subprocess.TimeoutExpired:
            relay_proc.kill()
            relay_proc.wait()
            raise SystemExit("FAIL: flxctl relay did not exit within 5s after SIGTERM")

    require(relay_rc == 0, f"flxctl relay exited non-zero rc={relay_rc} on SIGTERM")
    try:
        os.kill(relay_pid, 0)
        raise SystemExit(f"FAIL: flxctl relay process {relay_pid} still alive after SIGTERM")
    except ProcessLookupError:
        pass
    print(f"[Check 11/11] Live release-cli flxctl relay ({relay_addr}) + pair create/inspect + SIGTERM 0-leftover PASS")
finally:
    echo.close()
print("✅ All 11 Wave 8A live full-stack E2E checks PASSED (0 mocks).")
PY
PY_PID=$!
wait "$PY_PID"
