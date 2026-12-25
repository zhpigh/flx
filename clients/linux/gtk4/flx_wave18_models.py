#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 18B canonical models and business logic for flx Linux / FreeBSD desktop client.

Strictly aligned with macOS core and `contracts/rpc-contract-vectors.json`:
- Pure 2-mode foreground switch (`rule` | `global`); `direct` stays a per-rule action.
- Pinned `Auto Select (Fastest)` (`auto:fastest`) skipping airport info placeholder nodes.
- Decoupled node sorting and filtering; zero bare trash icons (hover `...` + context menu).
- 4-layer rules (`anti_self_lockout`, `node_policy`, `user_rule`, `global_default`) +
  5+ condition types including `api_endpoint` and `process_and_target` + per-node `allow_only` / `direct_bypass`.
- Permanent per-device pairing code (`ttl_secs=0`, `pair.regenerate`, first-time approval,
  relay URL hidden by default), 3-state device lifecycle, subscription sovereignty
  (`nodes_only` / `full` / `reject`, summary-only default), and OS firewall guide + retest.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Dict, Iterable, List, Optional, Sequence, Tuple

UI_ROUTING_MODES: Tuple[str, ...] = ("rule", "global", "direct")
NODE_STRATEGIES: Tuple[str, ...] = ("fastest", "failover", "random")
AUTO_FASTEST_OUTBOUND = "auto:fastest"
RULE_CONDITION_TYPES: Tuple[str, ...] = (
    "service_pack",
    "app_process",
    "domain_suffix",
    "ip_cidr",
    "api_endpoint",
    "process_and_target",
)
MATCHED_LAYERS: Tuple[str, ...] = (
    "anti_self_lockout",
    "node_policy",
    "user_rule",
    "global_default",
)
NODE_POLICY_MODES: Tuple[str, ...] = ("follow_global", "force_global", "rule_only")
MESH_DEVICE_STATES: Tuple[str, ...] = ("pending_approval", "connected", "disconnected")
SUBSCRIPTION_SHARE_DECISIONS: Tuple[str, ...] = ("nodes_only", "full", "reject")

_PLACEHOLDER_KEYWORDS: Tuple[str, ...] = (
    "traffic reset", "expire date", "expiration", "remaining", "days left",
    "next reset", "reset date", "剩余流量", "流量剩余", "套餐到期",
    "到期时间", "过期时间", "距离下次重置", "下次重置", "官网", "重置",
    "永久域名", "最新地址", "公告", "续费", "有效期", "节点更新",
)


def normalize_foreground_mode(raw: Optional[str]) -> str:
    val = (raw or "").strip().lower()
    if val in UI_ROUTING_MODES:
        return val
    return "rule"


def is_placeholder_server(server: str) -> bool:
    s = (server or "").strip().lower()
    if not s or s == "localhost" or s.endswith(".localhost"):
        return True
    if s in ("::", "::1", "[::]", "[::1]"):
        return True
    parts = s.split(".")
    if len(parts) == 4 and all(p.isdigit() for p in parts):
        octets = [int(p) for p in parts]
        if all(0 <= o <= 255 for o in octets):
            if octets[0] in (0, 127):
                return True
            if octets[0] == 198 and octets[1] in (18, 19):
                return True
    return False


def is_placeholder_name(name: str) -> bool:
    lower = (name or "").strip().lower()
    if not lower:
        return False
    if any(kw in lower for kw in _PLACEHOLDER_KEYWORDS):
        return True
    compact = "".join(ch for ch in lower if not ch.isspace())
    return any(tok in compact for tok in ("gb|", "tb|", "mb|", "gb/", "tb/", "mb/"))


def is_placeholder_node(name: str, server: str, port: int, is_builtin: bool = False, is_info_node: bool = False) -> bool:
    if is_builtin:
        return False
    lower = (name or "").strip().lower()
    if lower in ("direct", "reject"):
        return False
    return is_info_node or port <= 0 or is_placeholder_server(server) or is_placeholder_name(name)


@dataclass(frozen=True)
class OutboundNode:
    name: str
    server: str
    port: int
    protocol: str
    region_iso: str
    group: str = "default"
    last_rtt_ms: Optional[int] = None
    is_builtin: bool = False
    is_info_node: bool = False

    @property
    def is_info_placeholder(self) -> bool:
        return is_placeholder_node(self.name, self.server, self.port, self.is_builtin, self.is_info_node)


@dataclass(frozen=True)
class RuleCondition:
    type: str
    value: str
    host: Optional[str] = None
    port: Optional[int] = None
    path_prefix: Optional[str] = None
    process: Optional[str] = None
    target_host: Optional[str] = None
    include_children: Optional[bool] = None

    def to_wire(self) -> Dict[str, Any]:
        t = self.type.strip().lower()
        if t == "service_pack":
            return {"type": "service_pack", "id": self.value}
        if t == "app_process":
            return {"type": "app_process", "name_or_bundle": self.value, "include_children": self.include_children is not False}
        if t == "ip_cidr":
            return {"type": "ip_cidr", "cidr": self.value}
        if t == "api_endpoint":
            out: Dict[str, Any] = {"type": "api_endpoint", "host": self.host or self.value}
            if self.port is not None:
                out["port"] = self.port
            if self.path_prefix:
                out["path_prefix"] = self.path_prefix
            return out
        if t == "process_and_target":
            return {"type": "process_and_target", "process": self.process or self.value, "target_host": self.target_host or ""}
        return {"type": "domain_suffix", "domain": self.value}


@dataclass(frozen=True)
class NodePolicy:
    node_name: str
    mode_override: str = "follow_global"
    allow_only: Tuple[RuleCondition, ...] = ()
    direct_bypass: Tuple[RuleCondition, ...] = ()

    def to_wire(self) -> Dict[str, Any]:
        return {
            "mode_override": self.mode_override if self.mode_override in NODE_POLICY_MODES else "follow_global",
            "allow_only": [c.to_wire() for c in self.allow_only],
            "direct_bypass": [c.to_wire() for c in self.direct_bypass],
        }


@dataclass(frozen=True)
class PermanentPairingCode:
    uri: str
    routing_tag: str
    pubkey_fingerprint: str
    ttl_secs: int = 0
    permanent: bool = True
    relay_auto_selected: bool = True
    show_advanced_relay: bool = False

    @property
    def short_code(self) -> str:
        clean = "".join(ch for ch in self.routing_tag.upper() if ch.isalnum())[:8]
        return f"{clean[:4]}-{clean[4:]}" if len(clean) > 4 else clean


@dataclass(frozen=True)
class MeshPeer:
    peer_id: str
    display_name: str
    virtual_ip: str
    medium: str
    rtt_ms: Optional[int]
    lifecycle_state: str  # pending_approval | connected | disconnected
    ownership: str        # mine | other
    shares_egress: bool = True


@dataclass(frozen=True)
class SubscriptionShareSummary:
    group: str
    node_count: int
    region_tags: Tuple[str, ...]
    url_hidden: bool = True
    auto_sync_own_devices: bool = True


@dataclass(frozen=True)
class LinuxFirewallGuide:
    backend: str  # ufw | firewalld | nftables | pf
    steps: Tuple[str, ...] = field(default_factory=tuple)

    @staticmethod
    def for_backend(backend: str) -> "LinuxFirewallGuide":
        b = backend.lower()
        if b == "ufw":
            return LinuxFirewallGuide("ufw", (
                "1. Run: sudo ufw allow 51820/udp comment 'flx mesh p2p'",
                "2. Run: sudo ufw allow 5353/udp comment 'flx lan mdns'",
                "3. Click 'Retest Connectivity' to verify P2P reachability.",
            ))
        if b == "firewalld":
            return LinuxFirewallGuide("firewalld", (
                "1. Run: sudo firewall-cmd --permanent --add-port=51820/udp --add-port=5353/udp",
                "2. Run: sudo firewall-cmd --reload",
                "3. Click 'Retest Connectivity' to verify P2P reachability.",
            ))
        if b == "pf":
            return LinuxFirewallGuide("pf", (
                "1. Add pass in/out quick proto udp to port { 51820, 5353 } in /etc/pf.conf",
                "2. Reload with: sudo pfctl -f /etc/pf.conf",
                "3. Click 'Retest Connectivity' to verify P2P reachability.",
            ))
        return LinuxFirewallGuide("nftables", (
            "1. Apply clients/linux/nftables/flx-tproxy.nft with sudo nft -f /etc/flx/flx-tproxy.nft",
            "2. Ensure UDP 51820 & 5353 are permitted on your LAN interface.",
            "3. Click 'Retest Connectivity' to verify P2P reachability.",
        ))


def resolve_auto_fastest(
    nodes: Sequence[OutboundNode],
    policies: Dict[str, NodePolicy],
) -> Optional[OutboundNode]:
    eligible = [
        n for n in nodes
        if not n.is_builtin
        and not n.is_info_placeholder
        and policies.get(n.name, NodePolicy(n.name)).mode_override != "rule_only"
    ]
    if not eligible:
        return None
    measured = [n for n in eligible if n.last_rtt_ms is not None and n.last_rtt_ms > 0]
    if measured:
        return min(measured, key=lambda n: n.last_rtt_ms or 10**9)
    return eligible[0]


def filter_and_sort_nodes(
    nodes: Iterable[OutboundNode],
    filter_scope: str = "all",
    filter_value: Optional[str] = None,
    query: Optional[str] = None,
    sort_mode: str = "default",
) -> List[OutboundNode]:
    items = [n for n in nodes if not n.is_builtin and not n.is_info_placeholder]
    if filter_scope == "reachable":
        items = [n for n in items if n.last_rtt_ms is not None and n.last_rtt_ms > 0]
    elif filter_scope == "region" and filter_value:
        items = [n for n in items if n.region_iso.lower() == filter_value.lower()]
    elif filter_scope == "protocol" and filter_value:
        items = [n for n in items if n.protocol.lower() == filter_value.lower()]

    if query and query.strip():
        needle = query.strip().lower()
        items = [
            n for n in items
            if needle in n.name.lower() or needle in n.region_iso.lower() or needle in n.protocol.lower()
        ]

    if sort_mode == "latency":
        items.sort(key=lambda n: (n.last_rtt_ms if n.last_rtt_ms is not None else 10**9, n.name))
    elif sort_mode == "name":
        items.sort(key=lambda n: n.name.lower())
    elif sort_mode == "region":
        items.sort(key=lambda n: (n.region_iso.lower(), n.last_rtt_ms if n.last_rtt_ms is not None else 10**9))
    return items
