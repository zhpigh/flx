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
python3 - <<'PY' "${LINUX_DIR}/gtk4/flx_wave18_models.py" "${LINUX_DIR}/gtk4/flx_wave3031_models.py" "${LINUX_DIR}/gtk4/flx_rpc_client.py" "${LINUX_DIR}/gtk4/flx_panel.py"
import ast, pathlib, sys
for p in sys.argv[1:]:
    ast.parse(pathlib.Path(p).read_text(encoding="utf-8"), filename=p)
PY

PYTHONPATH="${LINUX_DIR}/gtk4" python3 - <<'PY'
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

# Wave 30: sovereign.feedback.v1 redaction + 3-route URLs + consent fail-closed
sample_tok = "ghp_" + "1234567890abcdefghij"
sample_path = "/Users/" + "alice_dev/docs/cfg"
sample_pem = "-----BEGIN " + "PRIVATE KEY-----\nMIIEvAIBADAN\n-----END " + "PRIVATE KEY-----"
raw_fb = f"Failed https://sub.secret.example/s?t=1 vless://550e8400-e29b-41d4-a716-446655440000@hk.private.net:443 Bearer eyJhbGciOiJIUzI1NiJ9.p.s password=TopSecret42 {sample_tok} 203.0.113.42 {sample_path} {sample_pem} 中文脱敏"
prev = build_feedback_preview("bug", raw_fb, locale="zh-Hans", known_hosts=("hk.private.net",))
require(prev is not None and prev.schema_version == FEEDBACK_SCHEMA_VERSION, "feedback preview schema mismatch")
require(prev.redaction.verified and prev.redaction.total_redactions >= 7, "feedback redaction count mismatch")
for leaked in ("sub.secret.example", "vless://", "TopSecret42", sample_tok, "203.0.113.42", "alice_dev", "hk.private.net", "MIIEvAIBADAN"):
    require(leaked not in prev.json_plaintext and leaked not in prev.markdown_bundle, f"leaked {leaked}")
require("中文脱敏" in prev.sanitized_summary, "CJK text must survive redaction")
require(len(prev.github_issue_url) <= MAX_GITHUB_URL_LEN and len(prev.mailto_url) <= MAX_MAILTO_URL_LEN, "URL cap exceeded")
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
print("PASS clients/linux Python unit assertions (Wave 18B + Wave 30 + Wave 31)")
PY

bash "${LINUX_DIR}/scripts/build-linux-packages.sh" --check-only
echo "PASS clients/linux/scripts/verify-linux.sh"
