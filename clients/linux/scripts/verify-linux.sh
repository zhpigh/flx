#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Self-contained verification gate for clients/linux (Linux + FreeBSD).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LINUX_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

bash -n "${LINUX_DIR}/scripts/install-linux.sh"
bash -n "${LINUX_DIR}/scripts/firewall-allow.sh"
bash -n "${LINUX_DIR}/scripts/build-linux-packages.sh"
bash -n "${LINUX_DIR}/scripts/verify-linux.sh"
sh -n "${LINUX_DIR}/freebsd/flx_daemon.rc"

export PYTHONDONTWRITEBYTECODE=1
python3 -O - <<'PY' "${LINUX_DIR}/gtk4/flx_wave18_models.py" "${LINUX_DIR}/gtk4/flx_feedback_sanitizer.py" "${LINUX_DIR}/gtk4/flx_feedback_sanitizer_kv.py" "${LINUX_DIR}/gtk4/flx_feedback_sanitizer_tokens.py" "${LINUX_DIR}/gtk4/flx_wave3031_models.py" "${LINUX_DIR}/gtk4/flx_wave86_l1_models.py" "${LINUX_DIR}/gtk4/flx_v1_models.py" "${LINUX_DIR}/gtk4/flx_rpc_client.py" "${LINUX_DIR}/gtk4/flx_panel.py"
import ast, pathlib, sys
for p in sys.argv[1:]:
    ast.parse(pathlib.Path(p).read_text(encoding="utf-8"), filename=p)
PY

PYTHONPATH="${LINUX_DIR}/gtk4" python3 -O - "${LINUX_DIR}" <<'PY'
import json, pathlib, sys
linux_dir = pathlib.Path(sys.argv[1])
repo_root = linux_dir.parent.parent
from flx_feedback_sanitizer import sanitize_text, verify_clean
from flx_wave18_models import (
    AUTO_FASTEST_OUTBOUND,
    LinuxFirewallGuide,
    NodePolicy,
    OutboundNode,
    PermanentPairingCode,
    RuleCondition,
    UI_ROUTING_MODES,
    filter_and_sort_nodes,
    normalize_foreground_mode,
    resolve_auto_fastest,
)
from flx_rpc_client import FlxLinuxRpcClient
from flx_wave3031_models import (
    ActiveExitSummary,
    Circle,
    FEEDBACK_SCHEMA_VERSION,
    MAX_GITHUB_URL_LEN,
    MAX_MAILTO_URL_LEN,
    OutboundGroup,
    STRICT_HOLD_REJECT_OUTBOUND,
    build_feedback_preview,
    check_feedback_consent_gate,
    resolve_wave3031_copy,
    should_show_circle_switcher,
)
from flx_wave86_l1_models import (
    ANTI_DPI_MORPH_MAX_OVERHEAD_PCT,
    CAPTURE_HAR_VERSION,
    EXPECTED_FFI_SYMBOLS,
    MULTIPATH_ROAM_TARGET_MS,
    UTUN_SELF_HEAL_ROAM_TARGET_MS,
    format_latency_ms,
    parse_l1_summary,
)
import flx_panel

def require(cond: bool, msg: str) -> None:
    if not cond:
        raise SystemExit(f"FAIL: {msg}")

require(UI_ROUTING_MODES == ("rule", "global"), "UI_ROUTING_MODES mismatch")
require(normalize_foreground_mode("direct") == "rule", "direct must normalize to rule")
require(normalize_foreground_mode("global") == "global", "global mode mismatch")

nodes = [
    OutboundNode("Traffic Reset: 29 Days Left", "127.0.0.53", 443, "vless", "XX", last_rtt_ms=5),
    OutboundNode("26.59 GB | 200 GB", "198.18.0.9", 443, "vless", "XX", last_rtt_ms=8),
    OutboundNode("JP-Tokyo-01", "203.0.113.10", 443, "vless", "JP", last_rtt_ms=42),
    OutboundNode("SG-01", "203.0.113.11", 443, "hy2", "SG", last_rtt_ms=28),
    OutboundNode("US-RuleOnly", "203.0.113.12", 443, "vless", "US", last_rtt_ms=12),
]
policies = {"US-RuleOnly": NodePolicy("US-RuleOnly", mode_override="rule_only")}
fastest = resolve_auto_fastest(nodes, policies)
require(fastest is not None and fastest.name == "SG-01", "fastest node mismatch")

sorted_nodes = filter_and_sort_nodes(nodes, filter_scope="reachable", sort_mode="latency")
require([n.name for n in sorted_nodes] == ["US-RuleOnly", "SG-01", "JP-Tokyo-01"], "sorted nodes mismatch")

pair = PermanentPairingCode(uri="flx://pair?t=1", routing_tag="ab12cd34ef", pubkey_fingerprint="fp")
require(pair.permanent and pair.ttl_secs == 0 and pair.short_code == "AB12-CD34", "permanent pairing mismatch")
require(not pair.show_advanced_relay, "show_advanced_relay must default False")

cond = RuleCondition(type="api_endpoint", value="api.example.com", host="api.example.com", port=8443, path_prefix="/v1")
require(cond.to_wire() == {"type": "api_endpoint", "host": "api.example.com", "port": 8443, "path_prefix": "/v1"}, "RuleCondition wire mismatch")
require(len(LinuxFirewallGuide.for_backend("ufw").steps) == 3, "ufw firewall guide steps mismatch")
require(len(flx_panel.build_node_context_actions()) == 3, "node context actions mismatch")
require(AUTO_FASTEST_OUTBOUND == "auto:fastest", "AUTO_FASTEST_OUTBOUND mismatch")
req = FlxLinuxRpcClient().build_request("rules.test", {"target": "https://gemini.google.com/app"})
require(req["method"] == "rules.test", "rules.test request method mismatch")

# Wave 31: multi-circle hard isolation + single-circle auto-hide + VPN share default disabled
personal = Circle.default_personal()
require(not should_show_circle_switcher([personal]), "single circle must hide switcher")
require(not personal.is_vpn_share_enabled and not personal.exposes_subscription_secrets, "vpn share default must be disabled")
family = Circle.create_isolated("family", "Family", 2)
require(should_show_circle_switcher([personal, family]), "2+ circles must show switcher")
require(family.subnet_cidr != personal.subnet_cidr and family.dns_suffix == "family.flx", "circle isolation mismatch")

# Wave 31: custom outbound group + StrictHold fail-closed vs fallback_default
grp = OutboundGroup("ai-pool", "AI Pool", ("SG-01", "JP-Tokyo-01"), strategy="fastest", outage_policy="strict_hold")
require(grp.resolve_exit(nodes, "US-RuleOnly") == "SG-01", "group fastest resolution mismatch")
offline = [OutboundNode("SG-01", "203.0.113.11", 443, "hy2", "SG", last_rtt_ms=None)]
require(grp.resolve_exit(offline, "US-RuleOnly") == STRICT_HOLD_REJECT_OUTBOUND, "StrictHold must fail closed")
fb_grp = OutboundGroup("fb", "Fallback", ("SG-01",), outage_policy="fallback_default")
require(fb_grp.resolve_exit(offline, "US-RuleOnly") == "US-RuleOnly", "fallback_default mismatch")
require(not ActiveExitSummary.compute([], [personal]).capsule_visible, "empty active exits must hide capsule")
require(ActiveExitSummary.compute([grp], [personal]).capsule_visible, "active group must reveal capsule")

# Wave 30 & Wave 38: authoritative contracts/feedback-contract-vectors.json assertions
vec_data = json.loads((repo_root / "contracts/feedback-contract-vectors.json").read_text(encoding="utf-8"))
for v in vec_data["redaction_vectors"]:
    clean, cnt, verr = sanitize_text(v["raw_input"], known_hosts=v["known_terms"], max_chars=v["max_chars"])
    require(clean == v["expected_sanitized"], f"Vector {v['name']} mismatch: got={clean!r} exp={v['expected_sanitized']!r}")
    require(verr is None, f"Vector {v['name']} verify_clean failed: {verr}")
    require(sum(cnt.values()) >= v["expected_min_redactions"], f"Vector {v['name']} min redactions failed")
    pv = build_feedback_preview("bug", v["raw_input"], locale="zh-Hans", known_hosts=v["known_terms"])
    require(pv is not None and pv.redaction.verified and pv.schema_version == FEEDBACK_SCHEMA_VERSION, f"Vector {v['name']} preview failed")
    for bad in v["forbidden_substrings"]:
        require(bad not in pv.json_plaintext and bad not in pv.markdown_bundle, f"Vector {v['name']} leaked {bad}")

for v in vec_data["utf8_cjk_vectors"]:
    if "summary" in v:
        pv = build_feedback_preview("bug", v["summary"], locale="zh-Hans", known_hosts=v["known_terms"])
        require(pv is not None and pv.redaction.verified, f"CJK vector {v['name']} failed")
        for req_s in v["expected_contains"]:
            require(req_s in pv.sanitized_summary, f"CJK vector {v['name']} missing {req_s}")
        for bad in v["forbidden_substrings"]:
            require(bad not in pv.json_plaintext and bad not in pv.markdown_bundle, f"CJK vector {v['name']} leaked {bad}")
    elif "repeat_phrase" in v:
        pv = build_feedback_preview("bug", v["repeat_phrase"] * v["repeat_count"], locale="zh-Hans", known_hosts=v["known_terms"])
        require(pv is not None and pv.redaction.verified, f"CJK overlong {v['name']} failed")
        require(len(pv.sanitized_summary) <= v["expected_max_summary_chars"], "CJK summary cap exceeded")
        require(len(pv.github_issue_url) <= v["expected_github_url_max_len"] and not pv.github_issue_url.endswith("%"), "GitHub URL cap/escape invalid")
        require(len(pv.mailto_url) <= v["expected_mailto_url_max_len"] and not pv.mailto_url.endswith("%"), "Mailto URL cap/escape invalid")

# Wave 35 extended secrets & fail-closed verify_clean negative controls
extra_raw = (
    "wireguard://k@1.2.3.4:51820 https%3A%2F%2Fsub.evil.example%2Fsub%3Ftoken%3Ds9 "
    "AKIAIOSFODNN7EXAMPLE xoxb-1234567890-abcdef github_pat_1234567890abcdef "
    "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyIn0.sig_secret_99 Basic dXNlcjpwYXNz "
    "+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA "
    "2001:db8::42 /users/MixedUser/cfg -----begin rsa key-----\nUNCLOSED"
)
prev = build_feedback_preview("bug", extra_raw, locale="zh-Hans", known_hosts=("hk.private.net",))
require(prev is not None and prev.redaction.verified, "Wave 35 extended preview must verify clean")
for leaked in (
    "wireguard://", "sub.evil.example", "AKIAIOSFODNN7EXAMPLE", "xoxb-1234567890",
    "github_pat_1234567890", "sig_secret_99", "dXNlcjpwYXNz",
    "+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "2001:db8::42", "MixedUser", "UNCLOSED",
):
    require(leaked not in prev.json_plaintext and leaked not in prev.markdown_bundle, f"leaked {leaked}")
for unclean in (
    '{"summary":"https://evil.example/x"}',
    '{"summary":"https%3A%2F%2Fevil.example%2Fx"}',
    '{"summary":"-----BEGIN ' + 'OPENSSH PRIVATE KEY-----"}',
    '{"summary":"password=secret123"}',
    '{"summary":"203.0.113.9"}',
    '{"summary":"+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}',
    '{"summary":"AKIAIOSFODNN7EXAMPLE"}',
):
    require(verify_clean(unclean) is not None, f"verify_clean failed open on {unclean}")

ok_no, code_no = check_feedback_consent_gate(False, "anonymous-relay", prev)
require((not ok_no) and "ConsentRequired" in code_no, "user_consented=False must fail closed")
ok_yes, _ = check_feedback_consent_gate(True, "anonymous-relay", prev)
require(ok_yes, "consented preview must succeed")
require(resolve_wave3031_copy("zh-Hans")["feedback_title"] == "主权脱敏反馈", "zh-Hans copy mismatch")
require(flx_panel.build_feedback_panel_model("en", prev, False)["submit_enabled"] is False, "panel must block unconsented submit")
require(flx_panel.build_circle_switcher_model([personal], "personal")["visible"] is False, "panel must hide single-circle switcher")
client = FlxLinuxRpcClient()
for m in ("circle.list", "circle.set_vpn_share", "group.upsert", "route.active_exits", "feedback.preview", "feedback.submit"):
    require(client.build_request(m, {})["method"] == m, f"RPC method mismatch: {m}")
# P0-2: circle.add_bridge exact AddBridgeDto contract
captured_bridge = {}
def _capture_call(method, params, locale=None):
    captured_bridge["method"] = method
    captured_bridge["params"] = params
    return {"ok": True, "code": "OK"}
client.call = _capture_call  # type: ignore[method-assign]
client.circle_add_bridge("personal", "mac-01", "family", "nas-01", 443)
require(captured_bridge["method"] == "circle.add_bridge", "circle_add_bridge method mismatch")
bp = captured_bridge["params"]
for req_k, exp_v in (("src_circle", "personal"), ("src_peer", "mac-01"), ("dst_circle", "family"), ("dst_peer", "nas-01"), ("dst_port", 443)):
    require(bp.get(req_k) == exp_v, f"circle_add_bridge {req_k} mismatch: {bp}")
for bad_k in ("source_circle_id", "target_circle_id", "allowed_ports"):
    require(bad_k not in bp, f"stale key {bad_k} in circle_add_bridge")
pkg_src = (linux_dir / "scripts/build-linux-packages.sh").read_text(encoding="utf-8")
require("\nName=flx\n" in pkg_src and "Name=Flx" not in pkg_src, ".desktop Name must be lowercase flx")
panel_src = (linux_dir / "gtk4/flx_panel.py").read_text(encoding="utf-8")
require('title="flx"' in panel_src and 'title="Flx' not in panel_src, "GTK4 window title must be lowercase flx")
# Wave 86B: flx_ffi_l1_summary_json model parity & zero fake 0ms latency guard
require(len(EXPECTED_FFI_SYMBOLS) == 10 and "flx_ffi_l1_summary_json" in EXPECTED_FFI_SYMBOLS, "Linux FFI symbol table mismatch")
require(format_latency_ms(None) == "—" and format_latency_ms(0) == "—" and format_latency_ms(-5) == "—", "Linux zero-fake-0ms guard failed")
require(format_latency_ms(28) == "28 ms", "Linux positive latency formatting failed")
w86_sample = json.dumps({
    "schema": "flx.ffi.l1_summary.v1",
    "abi_version": 65536,
    "protocol_ladder": {"tiers": ["quic_high_throughput", "stealth_tcp_utls", "covert_tunnel", "fallback"], "default_tier": "quic_high_throughput", "strict_hold_supported": True},
    "l1_observability": {"active_tunnels": True, "split_dns": True, "zero_fake_0ms_probe": True},
    "multipath_dtn": {"enabled": True, "roam_target_ms": MULTIPATH_ROAM_TARGET_MS, "bounded_outage_queue": True},
    "capture_har": {"fail_closed_privacy_bypass": True, "har_version": CAPTURE_HAR_VERSION},
    "routing_5d": {"mn_multi_exit": True, "geo_hot_reload": True, "magicdns_flx_isolated": True},
    "anti_dpi_morph": {"enabled": True, "max_overhead_pct": ANTI_DPI_MORPH_MAX_OVERHEAD_PCT},
    "utun_self_heal": {"anti_loopback_tcp_udp_quic": True, "roam_target_ms": UTUN_SELF_HEAL_ROAM_TARGET_MS},
    "nat_traversal": {"multi_stun": True, "upnp_pcp": True, "relay_zero_sec_p2p_upgrade": True},
})
w86_parsed = parse_l1_summary(w86_sample)
require(w86_parsed is not None and w86_parsed.is_wave86_compliant, "Linux Wave 86 L1Summary compliance failed")
require(w86_parsed.is_wave88_compliant, "Linux Wave 88C L1Summary compliance failed")
w86_panel = flx_panel.build_l1_summary_panel_model(w86_parsed, 0)
require(w86_panel["compliant"] and w86_panel["wave88_compliant"] and w86_panel["latency_label"] == "—", "Linux Wave 88C panel model mismatch")

# V1 design tokens, 3-nav desktop shell, pushed 6-tab Settings, Zero-Tab Feedback & V1 RPCs
from flx_v1_models import (
    FlxLinuxV1Rpc,
    MeshSelfDeviceConfig,
    OpenAccessDesktopConfig,
    RemoteRuleSet,
    THEME_LABELS_ZH,
    V1_RELEASE_SCOPE,
    ZeroTabFeedbackDraft,
    next_theme_id,
    theme_tooltip,
    theme_tooltip_zh,
)
require(flx_panel.THEME_IDS == ("system", "light", "dark"), "Linux V1 theme IDs mismatch")
require(THEME_LABELS_ZH == {"system": "系统", "light": "浅色", "dark": "深色"}, "Linux V1 theme labels mismatch")
from pathlib import Path
from flx_i18n_packs import STANDARD_LANGUAGE_CODES, configure_for_tests, fetch_pack_sync
import tempfile
require(len(STANDARD_LANGUAGE_CODES) == 30, "Linux must expose all 30 FLX_LANG_OPTS options")
with tempfile.TemporaryDirectory(prefix="flx-linux-i18n-") as tmp_i18n:
    configure_for_tests(Path(tmp_i18n), ["http://127.0.0.1:1/unreachable"])
    require(not fetch_pack_sync("fr", timeout=0.3), "Unreachable pack fetch must silently fail")
    require(theme_tooltip("dark", "fr") == "Theme: Dark", "Failed dynamic pack must silently fall back to English")
    packs_dir = Path("design/i18n/packs").resolve()
    configure_for_tests(Path(tmp_i18n), [packs_dir.as_uri()])
    require(fetch_pack_sync("ja"), "Dynamic ja pack must load from design/i18n/packs")
    require(theme_tooltip_zh("system") == "主题：系统" and theme_tooltip_zh("light") == "主题：浅色" and theme_tooltip_zh("dark") == "主题：深色", "Linux theme tooltip zh mismatch")
    require(theme_tooltip("system", "en") == "Theme: System" and theme_tooltip("light", "en") == "Theme: Light" and theme_tooltip("dark", "en") == "Theme: Dark", "Linux theme tooltip en mismatch")
    require("主题：" not in theme_tooltip("system", "en") and theme_tooltip("dark", "ja") == "テーマ：ダーク", "Linux non-Chinese tooltip must not leak Chinese prefix")
    configure_for_tests()
require(next_theme_id("system") == "light" and next_theme_id("light") == "dark" and next_theme_id("dark") == "system", "Linux theme cycle mismatch")
require("跟随系统" not in panel_src and "跟随系统" not in (linux_dir / "gtk4/flx_v1_models.py").read_text(encoding="utf-8"), "Forbidden legacy label 跟随系统 in Linux GTK4")
css_dark = flx_panel.build_gtk_css("dark")
css_light = flx_panel.build_gtk_css("light")
require("#0A0A0A" in css_dark and "#131313" in css_dark and "#171717" in css_dark and "0.5px" in css_dark and "box-shadow: none" in css_dark and ".flx-theme-seg" in css_dark, "Linux dark CSS V1 mismatch")
require("#ECECEC" in css_light and "#F8F8F8" in css_light and "#FFFFFF" in css_light and "0.5px" in css_light, "Linux light CSS V1 mismatch")
shell_m = flx_panel.build_desktop_shell_model()
require(shell_m["primary_nav"] == ["home", "proxy", "mesh"] and shell_m["footer_nav"] == ["feedback", "settings"], "Linux V1 nav mismatch")
require(shell_m["theme_switcher"]["has_divider_above"] is False and shell_m["theme_switcher"]["mode"] == "segmented_3" and len(shell_m["theme_switcher"]["items"]) == 3, "Linux sidebar theme switcher expanded mismatch")
shell_collapsed = flx_panel.build_desktop_shell_model(theme_id="dark", sidebar_collapsed=True)
require(shell_collapsed["theme_switcher"]["has_divider_above"] is False and shell_collapsed["theme_switcher"]["mode"] == "cycle_icon" and shell_collapsed["theme_switcher"]["next_theme"] == "system", "Linux sidebar theme switcher collapsed mismatch")
require(len(shell_m["settings_tabs"]) == 6 and len(shell_m["home_summary"]) == 4 and len(shell_m["tray_menu"]) >= 8, "Linux V1 shell counts mismatch")
require(not V1_RELEASE_SCOPE["show_builtin_ai"] and not V1_RELEASE_SCOPE["show_live_conns"], "Linux V1 scope flags mismatch")
fb_draft = ZeroTabFeedbackDraft(text="test")
require(fb_draft.can_submit, "ZeroTabFeedbackDraft submit mismatch")
v1_rpc = FlxLinuxV1Rpc(client)
require(v1_rpc.build_ruleset_upsert(RemoteRuleSet("r1", "Game", "https://ex/g.mrs"))["method"] == "ruleset.upsert", "ruleset.upsert mismatch")
require(v1_rpc.build_sub_fetch("https://sub.ex", "Main", "proxy", "clash")["params"]["fetch_via"] == "proxy", "sub.fetch fetch_via mismatch")
require(v1_rpc.build_mesh_device_update(MeshSelfDeviceConfig(shields_up=True, allow_exit_node=True))["params"]["shields_up"] is True, "mesh.device_update shields_up mismatch")
require(v1_rpc.build_backup_export("pw", "/tmp/a.flxbackup")["method"] == "backup.export", "backup.export mismatch")
require(v1_rpc.build_open_access_set(OpenAccessDesktopConfig(stdio_enabled=True, http_enabled=True))["method"] == "open_access.set", "open_access.set mismatch")
print("PASS clients/linux Python unit assertions (Wave 18B + Wave 30 + Wave 31 + Wave 38 + Wave 86B + Wave 88C + V1 + Brand)")
PY

bash "${LINUX_DIR}/scripts/build-linux-packages.sh" --check-only

# Wave 52 Defect #1: automated .deb hygiene verification & negative-control tests
# (0 macOS AppleDouble ._*/.DS_Store, 0 xattr PAX headers, 100% root/root 0:0 ownership, relative --out support)
DEB_VERIFY_DIR="$(mktemp -d "${TMPDIR:-/tmp}/flx-deb-verify.XXXXXX")"
trap 'rm -rf "${DEB_VERIFY_DIR}"' EXIT
STUB_BIN="${DEB_VERIFY_DIR}/flxctl"
printf '#!/bin/sh\necho "flxctl 0.1.0 verify stub"\n' > "${STUB_BIN}"
chmod 0755 "${STUB_BIN}"

(
    cd "${DEB_VERIFY_DIR}"
    bash "${LINUX_DIR}/scripts/build-linux-packages.sh" \
        --format deb --arch arm64 --version 0.1.0 \
        --bin "./flxctl" --out "./rel-out" >/dev/null
)

DEB_FILE="${DEB_VERIFY_DIR}/rel-out/flx_0.1.0_arm64.deb"
if [[ ! -f "${DEB_FILE}" ]]; then
    echo "FAIL: relative --out did not produce ${DEB_FILE}" >&2
    exit 1
fi

DEB_EXTRACT="${DEB_VERIFY_DIR}/extract"
mkdir -p "${DEB_EXTRACT}"
(cd "${DEB_EXTRACT}" && ar x "${DEB_FILE}")
tar -tvzf "${DEB_EXTRACT}/control.tar.gz" >/dev/null
tar -tvzf "${DEB_EXTRACT}/data.tar.gz" >/dev/null

if command -v dpkg-deb >/dev/null 2>&1; then
    dpkg-deb --info "${DEB_FILE}" >/dev/null
    DEB_DPKG_CONTENTS="$(dpkg-deb --contents "${DEB_FILE}")"
    if printf '%s\n' "${DEB_DPKG_CONTENTS}" | grep -Eq '(^|/)\._|(^|/)\.DS_Store'; then
        echo "FAIL: dpkg-deb --contents detected AppleDouble or .DS_Store entry" >&2
        exit 1
    fi
    if ! printf '%s\n' "${DEB_DPKG_CONTENTS}" | awk 'NF > 0 { n++; if ($2 != "root/root") exit 1 } END { if (n == 0) exit 1 }'; then
        echo "FAIL: dpkg-deb --contents detected empty archive or non-root/root ownership" >&2
        exit 1
    fi
fi

python3 -O - "${DEB_EXTRACT}/control.tar.gz" "${DEB_EXTRACT}/data.tar.gz" "${DEB_VERIFY_DIR}" <<'PY'
import io
import pathlib
import sys
import tarfile

ctrl_tar, data_tar, tmp_root = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])


def audit_deb_tarball(path: str) -> list[str]:
    errs: list[str] = []
    with tarfile.open(path, "r:gz") as tf:
        members = tf.getmembers()
        if not members:
            return [f"{path}: empty archive"]
        for m in members:
            parts = [p for p in m.name.replace("\\", "/").split("/") if p not in ("", ".")]
            if any(p.startswith("._") or p == ".DS_Store" for p in parts):
                errs.append(f"{path}: forbidden macOS metadata entry {m.name!r}")
            if m.uid != 0 or m.gid != 0:
                errs.append(f"{path}: non-zero uid/gid ({m.uid}/{m.gid}) on {m.name!r}")
            if m.uname not in ("root", "") or m.gname not in ("root", ""):
                errs.append(f"{path}: non-root uname/gname ({m.uname!r}/{m.gname!r}) on {m.name!r}")
            for k in m.pax_headers:
                if "xattr" in k.lower() or "apple" in k.lower():
                    errs.append(f"{path}: forbidden PAX xattr header {k!r} on {m.name!r}")
    return errs


for tar_path in (ctrl_tar, data_tar):
    issues = audit_deb_tarball(tar_path)
    if issues:
        raise SystemExit("FAIL .deb hygiene audit:\n" + "\n".join(issues))

# Negative control 1: tainted ._control AppleDouble member must be rejected
bad_apple = tmp_root / "neg_appledouble.tar.gz"
with tarfile.open(bad_apple, "w:gz") as tf:
    ti = tarfile.TarInfo("./._control")
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.size = 4
    tf.addfile(ti, io.BytesIO(b"junk"))
if not any("._control" in e for e in audit_deb_tarball(str(bad_apple))):
    raise SystemExit("FAIL negative control: AppleDouble ._control was not caught")

# Negative control 2: non-root host ownership must be rejected
bad_owner = tmp_root / "neg_nonroot.tar.gz"
with tarfile.open(bad_owner, "w:gz") as tf:
    ti = tarfile.TarInfo("./control")
    ti.uid = 501
    ti.gid = 20
    ti.uname = "devuser"
    ti.gname = "staff"
    ti.size = 4
    tf.addfile(ti, io.BytesIO(b"ctrl"))
owner_errs = audit_deb_tarball(str(bad_owner))
if not any("uid/gid" in e for e in owner_errs) or not any("uname/gname" in e for e in owner_errs):
    raise SystemExit(f"FAIL negative control: non-root ownership was not caught: {owner_errs}")

# Negative control 3: macOS LIBARCHIVE xattr PAX header must be rejected
bad_xattr = tmp_root / "neg_xattr.tar.gz"
with tarfile.open(bad_xattr, "w:gz", format=tarfile.PAX_FORMAT) as tf:
    ti = tarfile.TarInfo("./control")
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.pax_headers = {"LIBARCHIVE.xattr.com.apple.provenance": "abc"}
    ti.size = 4
    tf.addfile(ti, io.BytesIO(b"ctrl"))
if not any("PAX xattr" in e for e in audit_deb_tarball(str(bad_xattr))):
    raise SystemExit("FAIL negative control: LIBARCHIVE.xattr PAX header was not caught")

print("PASS .deb hygiene & negative-control audit (0 ._*/.DS_Store, 0 xattr, 100% root/root 0:0)")
PY

echo "PASS clients/linux/scripts/verify-linux.sh"
