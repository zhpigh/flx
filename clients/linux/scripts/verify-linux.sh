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
python3 - <<'PY' "${LINUX_DIR}/gtk4/flx_wave18_models.py" "${LINUX_DIR}/gtk4/flx_rpc_client.py" "${LINUX_DIR}/gtk4/flx_panel.py"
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
print("PASS clients/linux Python unit assertions")
PY

bash "${LINUX_DIR}/scripts/build-linux-packages.sh" --check-only
echo "PASS clients/linux/scripts/verify-linux.sh"
