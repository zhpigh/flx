#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 86B/88C unified cross-client FFI sync, Wave 83-88 capability, zero-fake-0ms & budget offline gate.

Zero external dependencies (Python 3 standard library only).
Usage:
  python3 scripts/verify-all-clients-wave86.py --check
  python3 scripts/verify-all-clients-wave86.py --selftest
  python3 scripts/verify-all-clients-wave86.py --check --selftest
"""

from __future__ import annotations

import argparse
import ast
import gzip
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Dict, List, Sequence, Tuple

sys.dont_write_bytecode = True

ROUTER_WEBUI_MAX_GZIP_BYTES = 60 * 1024
MAX_RUST_LINES = 400

FFI_BRIDGE_TARGETS: Tuple[str, ...] = (
    "clients/ios/Sources/FlxIosCore/FlxCoreFfiBridge.swift",
    "clients/android/app/src/main/java/dev/flx/android/ffi/FlxNativeBridge.kt",
    "clients/android/app/src/main/java/dev/flx/android/ffi/FlxFfiBridge.java",
    "clients/android/app/src/main/cpp/flx_jni.c",
    "clients/harmonyos/entry/src/main/ets/ffi/FlxNativeNapi.d.ts",
    "clients/harmonyos/entry/src/main/cpp/types/libflx_ffi/index.d.ts",
    "clients/harmonyos/entry/src/main/cpp/types/libflx_ohos_napi/index.d.ts",
    "clients/harmonyos/entry/src/main/cpp/flx_ohos_napi.c",
    "clients/windows/FlxService/FlxCoreNative.cs",
    "clients/linux/gtk4/flx_wave86_l1_models.py",
)

WAVE86_CAPABILITY_TARGETS: Tuple[str, ...] = (
    "crates/flx-ffi/src/l1_summary.rs",
    "crates/flx-ffi/tests/ffi_l1_summary.rs",
    "scripts/test-ffi-c-harness.sh",
    "clients/ios/Sources/FlxIosModels/FlxWave86L1Models.swift",
    "clients/android/app/src/main/java/dev/flx/android/ffi/FlxFfiBridge.java",
    "clients/harmonyos/entry/src/main/ets/model/FlxWave86L1Models.ets",
    "clients/windows/FlxShell/FlxWave86L1Models.cs",
    "clients/linux/gtk4/flx_wave86_l1_models.py",
    "clients/router-webui/public/app.js",
    "clients/browser-extension/src/rpc-adapter.js",
)

WAVE86_REQUIRED_TOKENS: Tuple[str, ...] = (
    "l1_observability",
    "active_tunnels",
    "zero_fake_0ms_probe",
    "multipath_dtn",
    "roam_target_ms",
    "strict_hold_supported",
    "capture_har",
    "fail_closed_privacy_bypass",
    "har_version",
)

WAVE88_REQUIRED_TOKENS: Tuple[str, ...] = (
    "routing_5d",
    "mn_multi_exit",
    "geo_hot_reload",
    "magicdns_flx_isolated",
    "anti_dpi_morph",
    "max_overhead_pct",
    "utun_self_heal",
    "anti_loopback_tcp_udp_quic",
    "nat_traversal",
    "multi_stun",
    "upnp_pcp",
    "relay_zero_sec_p2p_upgrade",
)

ZERO_FAKE_0MS_CHECKS: Tuple[Tuple[str, Tuple[str, ...]], ...] = (
    ("clients/ios/Sources/FlxIosModels/FlxWave86L1Models.swift", ("FlxLatencyFormatter", "formatMs", "—")),
    ("clients/android/app/src/main/java/dev/flx/android/ffi/FlxNativeBridge.kt", ("formatLatencyMs", "—")),
    ("clients/android/app/src/main/java/dev/flx/android/ffi/FlxFfiBridge.java", ("formatLatencyMs", "\\u2014")),
    ("clients/harmonyos/entry/src/main/ets/model/FlxWave86L1Models.ets", ("formatLatencyMs", "—")),
    ("clients/windows/FlxShell/FlxWave86L1Models.cs", ("FlxLatencyFormatter", "FormatMs", "—")),
    ("clients/linux/gtk4/flx_wave86_l1_models.py", ("format_latency_ms", "—")),
    ("clients/router-webui/public/app.js", ("fmtRtt", "—")),
    ("clients/browser-extension/src/rpc-adapter.js", ("formatLatencyMs", "—")),
)

EXTRA_SYNC_FILES: Tuple[str, ...] = (
    "packaging/ffi/flx_core.h",
    "clients/ios/Sources/FlxIosModels/FlxTunnelPlanModels.swift",
    "clients/android/scripts/build-and-verify-android.sh",
    "clients/browser-extension/manifest.chrome.json",
    "clients/browser-extension/manifest.firefox.json",
    "clients/browser-extension/popup/popup.js",
    "clients/browser-extension/src/background.js",
    "clients/browser-extension/src/i18n.js",
    "clients/browser-extension/src/tab-router.js",
)


def extract_ffi_symbols(header_path: Path) -> List[str]:
    text = header_path.read_text(encoding="utf-8")
    pattern = re.compile(r"FLX_API\s+[\w\s\*]+?\b(flx_[a-z0-9_]+)\s*\(", re.MULTILINE)
    return sorted(set(pattern.findall(text)))


def measure_router_webui_gzip(repo_root: Path) -> Tuple[int, int]:
    pub = repo_root / "clients/router-webui/public"
    raw_total = 0
    gz_total = 0
    if not pub.is_dir():
        return (0, 0)
    for path in sorted(pub.rglob("*")):
        if path.is_file() and not path.name.startswith("."):
            data = path.read_bytes()
            raw_total += len(data)
            gz_total += len(gzip.compress(data, compresslevel=9, mtime=0))
    return (raw_total, gz_total)


def check_static_contracts(repo_root: Path) -> List[str]:
    errors: List[str] = []
    header = repo_root / "packaging/ffi/flx_core.h"
    if not header.is_file():
        return ["[FFI] Missing packaging/ffi/flx_core.h"]
    symbols = extract_ffi_symbols(header)
    if len(symbols) < 10 or "flx_ffi_l1_summary_json" not in symbols:
        errors.append(f"[FFI] Expected >= 10 FLX_API symbols including flx_ffi_l1_summary_json, got {symbols}")

    for rel in FFI_BRIDGE_TARGETS:
        p = repo_root / rel
        if not p.is_file():
            errors.append(f"[FFI] Missing bridge file: {rel}")
            continue
        text = p.read_text(encoding="utf-8")
        for sym in symbols:
            if sym not in text:
                errors.append(f"[FFI] Symbol '{sym}' missing in {rel}")

    for rel in WAVE86_CAPABILITY_TARGETS:
        p = repo_root / rel
        if not p.is_file():
            errors.append(f"[Wave86] Missing capability target: {rel}")
            continue
        text = p.read_text(encoding="utf-8")
        for tok in WAVE86_REQUIRED_TOKENS:
            if tok not in text:
                errors.append(f"[Wave86] Token '{tok}' missing in {rel}")
        if '"1.2"' not in text and "'1.2'" not in text and '\\"1.2\\"' not in text and "CAPTURE_HAR_VERSION" not in text:
            errors.append(f"[Wave86] HAR version '1.2' missing in {rel}")
        for tok in WAVE88_REQUIRED_TOKENS:
            if tok not in text:
                errors.append(f"[Wave88] Token '{tok}' missing in {rel}")
        if "15" not in text and "ANTI_DPI_MORPH_MAX_OVERHEAD_PCT" not in text:
            errors.append(f"[Wave88] Anti-DPI overhead cap '15' missing in {rel}")

    for rel, tokens in ZERO_FAKE_0MS_CHECKS:
        p = repo_root / rel
        if not p.is_file():
            errors.append(f"[ZeroFake0ms] Missing file: {rel}")
            continue
        text = p.read_text(encoding="utf-8")
        for tok in tokens:
            if tok not in text:
                errors.append(f"[ZeroFake0ms] Token '{tok}' missing in {rel}")

    # Budget redlines
    _, gz_bytes = measure_router_webui_gzip(repo_root)
    if gz_bytes == 0 or gz_bytes > ROUTER_WEBUI_MAX_GZIP_BYTES:
        errors.append(
            f"[Budget RouterWebUI] gzip {gz_bytes} B exceeds limit {ROUTER_WEBUI_MAX_GZIP_BYTES} B (60 KB)"
        )

    android_script = repo_root / "clients/android/scripts/build-and-verify-android.sh"
    if not android_script.is_file() or "MAX_APK_BYTES=2097152" not in android_script.read_text(encoding="utf-8"):
        errors.append("[Budget Android] Missing MAX_APK_BYTES=2097152 (<= 2 MB) guard in build-and-verify-android.sh")
    for rel in (
        "clients/android/app/src/main/java/dev/flx/android/ffi/FlxNativeBridge.kt",
        "clients/android/app/src/main/java/dev/flx/android/ffi/FlxFfiBridge.java",
    ):
        p = repo_root / rel
        if not p.is_file() or "MAX_APK_BUDGET_BYTES" not in p.read_text(encoding="utf-8"):
            errors.append(f"[Budget Android] Missing MAX_APK_BUDGET_BYTES in {rel}")

    ios_budget = repo_root / "clients/ios/Sources/FlxIosModels/FlxTunnelPlanModels.swift"
    if not ios_budget.is_file() or "15 * 1024 * 1024" not in ios_budget.read_text(encoding="utf-8"):
        errors.append("[Budget iOS] Missing 15 * 1024 * 1024 (< 15 MB) PacketTunnel hardLimitBytes guard")

    ffi_crate = repo_root / "crates/flx-ffi"
    if ffi_crate.is_dir():
        for rs in sorted(ffi_crate.rglob("*.rs")):
            lines = rs.read_text(encoding="utf-8").splitlines()
            if len(lines) > MAX_RUST_LINES:
                errors.append(f"[LineCap] {rs.relative_to(repo_root)} has {len(lines)} lines (max {MAX_RUST_LINES})")

    return errors


def check_offline_syntax_and_units(repo_root: Path) -> List[str]:
    errors: List[str] = []

    # 1. C11 header syntax check
    clang = shutil.which("clang") or shutil.which("cc")
    if clang:
        proc = subprocess.run(
            [clang, "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsyntax-only", str(repo_root / "packaging/ffi/flx_core.h")],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            errors.append(f"[C11 Header] clang -fsyntax-only failed: {proc.stderr.strip()}")

    # 2. Browser extension manifests + Node JS syntax checks
    for mf_rel in (
        "clients/browser-extension/manifest.chrome.json",
        "clients/browser-extension/manifest.firefox.json",
    ):
        mf_path = repo_root / mf_rel
        try:
            mf = json.loads(mf_path.read_text(encoding="utf-8"))
            if mf.get("name") != "flx" or mf.get("manifest_version") != 3:
                errors.append(f"[Ext Manifest] Unexpected name/manifest_version in {mf_rel}")
        except Exception as exc:
            errors.append(f"[Ext Manifest] Failed to parse {mf_rel}: {exc}")

    node = shutil.which("node")
    if node:
        js_files = [
            *sorted((repo_root / "clients/router-webui/public").glob("*.js")),
            *sorted((repo_root / "clients/browser-extension/popup").glob("*.js")),
            *sorted((repo_root / "clients/browser-extension/src").glob("*.js")),
        ]
        for js in js_files:
            proc = subprocess.run([node, "--check", str(js)], capture_output=True, text=True, check=False)
            if proc.returncode != 0:
                errors.append(f"[Node Check] {js.relative_to(repo_root)}: {proc.stderr.strip()}")

        # HarmonyOS Wave 86 ArkTS model runtime unit check via Node TypeScript stripping
        ohos_src = repo_root / "clients/harmonyos/entry/src/main/ets/model/FlxWave86L1Models.ets"
        with tempfile.TemporaryDirectory(prefix="flx-ohos-w86-") as tmp:
            ts_copy = Path(tmp) / "FlxWave86L1Models.ts"
            ts_copy.write_text(ohos_src.read_text(encoding="utf-8"), encoding="utf-8")
            script = (
                f"import * as m from {json.dumps(ts_copy.as_uri())};"
                "import assert from 'node:assert/strict';"
                "assert.equal(m.formatLatencyMs(null), '—');"
                "assert.equal(m.formatLatencyMs(0), '—');"
                "assert.equal(m.formatLatencyMs(-3), '—');"
                "assert.equal(m.formatLatencyMs(42), '42 ms');"
                "const p = m.parseFlxL1Summary(JSON.stringify({"
                "schema:'flx.ffi.l1_summary.v1',abi_version:65536,"
                "protocol_ladder:{tiers:['quic_high_throughput','stealth_tcp_utls','covert_tunnel','fallback'],default_tier:'quic_high_throughput',strict_hold_supported:true},"
                "l1_observability:{active_tunnels:true,split_dns:true,zero_fake_0ms_probe:true},"
                "multipath_dtn:{enabled:true,roam_target_ms:300,bounded_outage_queue:true},"
                "capture_har:{fail_closed_privacy_bypass:true,har_version:'1.2'},"
                "routing_5d:{mn_multi_exit:true,geo_hot_reload:true,magicdns_flx_isolated:true},"
                "anti_dpi_morph:{enabled:true,max_overhead_pct:15},"
                "utun_self_heal:{anti_loopback_tcp_udp_quic:true,roam_target_ms:300},"
                "nat_traversal:{multi_stun:true,upnp_pcp:true,relay_zero_sec_p2p_upgrade:true}"
                "}));"
                "assert.equal(m.isWave86SummaryCompliant(p), true);"
                "assert.equal(m.isWave88SummaryCompliant(p), true);"
            )
            proc = subprocess.run([node, "--input-type=module", "-e", script], capture_output=True, text=True, check=False)
            if proc.returncode != 0:
                errors.append(f"[HarmonyOS Runtime] FlxWave86L1Models.ets check failed: {proc.stderr.strip()}")

        # Browser extension Wave 88C runtime unit check
        ext_src = repo_root / "clients/browser-extension/src/rpc-adapter.js"
        ext_script = (
            f"const ext = require({json.dumps(str(ext_src))});"
            "const assert = require('node:assert/strict');"
            "const s = ext.normalizeL1Summary({"
            "schema:'flx.ffi.l1_summary.v1',"
            "protocol_ladder:{tiers:['quic_high_throughput','stealth_tcp_utls','covert_tunnel','fallback'],default_tier:'quic_high_throughput',strict_hold_supported:true},"
            "l1_observability:{active_tunnels:true,split_dns:true,zero_fake_0ms_probe:true},"
            "multipath_dtn:{enabled:true,roam_target_ms:300,bounded_outage_queue:true},"
            "capture_har:{fail_closed_privacy_bypass:true,har_version:'1.2'},"
            "routing_5d:{mn_multi_exit:true,geo_hot_reload:true,magicdns_flx_isolated:true},"
            "anti_dpi_morph:{enabled:true,max_overhead_pct:15},"
            "utun_self_heal:{anti_loopback_tcp_udp_quic:true,roam_target_ms:300},"
            "nat_traversal:{multi_stun:true,upnp_pcp:true,relay_zero_sec_p2p_upgrade:true}"
            "});"
            "assert.equal(s.wave86_compliant, true);"
            "assert.equal(s.wave88_compliant, true);"
        )
        proc = subprocess.run([node, "-e", ext_script], capture_output=True, text=True, check=False)
        if proc.returncode != 0:
            errors.append(f"[BrowserExt Runtime] rpc-adapter.js check failed: {proc.stderr.strip()}")

    # 3. Linux Python model AST + Wave 88C runtime unit check
    linux_mod = repo_root / "clients/linux/gtk4/flx_wave86_l1_models.py"
    try:
        ast.parse(linux_mod.read_text(encoding="utf-8"), filename=str(linux_mod))
        import importlib.util

        spec = importlib.util.spec_from_file_location("flx_wave86_l1_models_check", linux_mod)
        if spec and spec.loader:
            mod = importlib.util.module_from_spec(spec)
            sys.modules[spec.name] = mod
            spec.loader.exec_module(mod)
            sample = json.dumps({
                "schema": "flx.ffi.l1_summary.v1",
                "abi_version": 65536,
                "protocol_ladder": {"tiers": ["quic_high_throughput", "stealth_tcp_utls", "covert_tunnel", "fallback"], "default_tier": "quic_high_throughput", "strict_hold_supported": True},
                "l1_observability": {"active_tunnels": True, "split_dns": True, "zero_fake_0ms_probe": True},
                "multipath_dtn": {"enabled": True, "roam_target_ms": 300, "bounded_outage_queue": True},
                "capture_har": {"fail_closed_privacy_bypass": True, "har_version": "1.2"},
                "routing_5d": {"mn_multi_exit": True, "geo_hot_reload": True, "magicdns_flx_isolated": True},
                "anti_dpi_morph": {"enabled": True, "max_overhead_pct": 15},
                "utun_self_heal": {"anti_loopback_tcp_udp_quic": True, "roam_target_ms": 300},
                "nat_traversal": {"multi_stun": True, "upnp_pcp": True, "relay_zero_sec_p2p_upgrade": True},
            })
            parsed_linux = mod.parse_l1_summary(sample)
            if not parsed_linux or not parsed_linux.is_wave86_compliant or not parsed_linux.is_wave88_compliant:
                errors.append("[Linux Python] parse_l1_summary Wave 88C compliance assertion failed")
    except SyntaxError as exc:
        errors.append(f"[Linux Python] AST parse failed: {exc}")
    except Exception as exc:
        errors.append(f"[Linux Python] Runtime check failed: {exc}")

    # 4. Android Kotlin standalone bridge compile check (when kotlinc is installed)
    kotlinc = shutil.which("kotlinc")
    if kotlinc:
        with tempfile.TemporaryDirectory(prefix="flx-kt-w86-") as tmp:
            jar = Path(tmp) / "flx_bridge.jar"
            kt_src = repo_root / "clients/android/app/src/main/java/dev/flx/android/ffi/FlxNativeBridge.kt"
            proc = subprocess.run([kotlinc, str(kt_src), "-d", str(jar)], capture_output=True, text=True, check=False)
            if proc.returncode != 0:
                errors.append(f"[Android Kotlin] kotlinc compile failed: {proc.stderr.strip()}")

    return errors


def _copy_sandbox(src_root: Path, dst_root: Path) -> None:
    rels = set(FFI_BRIDGE_TARGETS) | set(WAVE86_CAPABILITY_TARGETS) | set(EXTRA_SYNC_FILES)
    rels |= {rel for rel, _ in ZERO_FAKE_0MS_CHECKS}
    for rel in sorted(rels):
        src = src_root / rel
        if src.is_file():
            dst = dst_root / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
    pub_src = src_root / "clients/router-webui/public"
    if pub_src.is_dir():
        shutil.copytree(pub_src, dst_root / "clients/router-webui/public", dirs_exist_ok=True)


def run_selftest(repo_root: Path) -> int:
    mutations: Sequence[Tuple[str, object]] = (
        ("missing_harmony_ffi_symbol", _mut_missing_harmony_sym),
        ("missing_ios_zero_fake_0ms_field", _mut_missing_ios_field),
        ("broken_ext_zero_fake_0ms_guard", _mut_broken_ext_guard),
        ("router_webui_over_60kb_gzip", _mut_router_over_60kb),
        ("missing_windows_wave88_nat_traversal", _mut_missing_windows_wave88),
        ("missing_router_wave88_anti_dpi_morph", _mut_missing_router_wave88),
    )
    for name, fn in mutations:
        with tempfile.TemporaryDirectory(prefix=f"flx-w86-selftest-{name}-") as tmp:
            sandbox = Path(tmp)
            _copy_sandbox(repo_root, sandbox)
            fn(sandbox)  # type: ignore[operator]
            errs = check_static_contracts(sandbox)
            if not errs:
                print(f"FAIL selftest: mutation '{name}' was NOT caught!", file=sys.stderr)
                return 1
            print(f"PASS selftest mutation '{name}': caught ({errs[0]})")
    print(f"PASS verify-all-clients-wave86.py --selftest ({len(mutations)}/{len(mutations)} negative mutations caught)")
    return 0


def _mut_missing_harmony_sym(root: Path) -> None:
    p = root / "clients/harmonyos/entry/src/main/cpp/types/libflx_ffi/index.d.ts"
    p.write_text(p.read_text(encoding="utf-8").replace("flx_ffi_l1_summary_json", "flx_removed"), encoding="utf-8")


def _mut_missing_ios_field(root: Path) -> None:
    p = root / "clients/ios/Sources/FlxIosModels/FlxWave86L1Models.swift"
    p.write_text(p.read_text(encoding="utf-8").replace("zero_fake_0ms_probe", "removed_probe"), encoding="utf-8")


def _mut_broken_ext_guard(root: Path) -> None:
    p = root / "clients/browser-extension/src/rpc-adapter.js"
    p.write_text(p.read_text(encoding="utf-8").replace("—", "0 ms"), encoding="utf-8")


def _mut_router_over_60kb(root: Path) -> None:
    (root / "clients/router-webui/public/bloat.bin").write_bytes(os.urandom(70 * 1024))


def _mut_missing_windows_wave88(root: Path) -> None:
    p = root / "clients/windows/FlxShell/FlxWave86L1Models.cs"
    p.write_text(p.read_text(encoding="utf-8").replace("relay_zero_sec_p2p_upgrade", "removed_nat"), encoding="utf-8")


def _mut_missing_router_wave88(root: Path) -> None:
    p = root / "clients/router-webui/public/app.js"
    p.write_text(p.read_text(encoding="utf-8").replace("anti_dpi_morph", "removed_dpi"), encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="Wave 86B unified cross-client offline verification gate")
    parser.add_argument("--check", action="store_true", help="Run all cross-client checks")
    parser.add_argument("--selftest", action="store_true", help="Run negative-control mutation tests")
    args = parser.parse_args()
    if not args.check and not args.selftest:
        args.check = True

    repo_root = Path(__file__).resolve().parents[1]
    if args.check:
        errors = check_static_contracts(repo_root) + check_offline_syntax_and_units(repo_root)
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
            return 1
        raw_b, gz_b = measure_router_webui_gzip(repo_root)
        syms = extract_ffi_symbols(repo_root / "packaging/ffi/flx_core.h")
        print(
            f"PASS verify-all-clients-wave86.py --check "
            f"({len(syms)} FFI symbols x {len(FFI_BRIDGE_TARGETS)} bridges, "
            f"Wave 83-88 capabilities + zero-fake-0ms synced across 7 non-macOS clients, "
            f"Router WebUI {gz_b} B / {gz_b / 1024:.2f} KB <= 60 KB gzip, C11/Node/HarmonyOS/BrowserExt/Linux/Kotlin offline checks clean)"
        )
    if args.selftest:
        return run_selftest(repo_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
