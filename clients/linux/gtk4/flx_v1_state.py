#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Closed-loop V1 desktop state engine for Linux/FreeBSD GTK4 (100% flx-design.html parity)."""

from __future__ import annotations

import re
import time
from dataclasses import dataclass, field
from typing import Any, Callable, Dict, List, Optional, Tuple

from flx_i18n_ui import is_rtl, translate, translate_fmt
from flx_rpc_client import FlxLinuxRpcClient
from flx_toast import ToastSpec, build_toast_spec
from flx_v1_models import (
    FlxLinuxV1Rpc,
    MeshSelfDeviceConfig,
    OpenAccessDesktopConfig,
    RuleDbConfig,
    ZeroTabFeedbackDraft,
    next_theme_id,
)
from flx_wave18_models import (
    AUTO_FASTEST_OUTBOUND,
    NODE_STRATEGIES,
    OutboundNode,
    UI_ROUTING_MODES,
    normalize_foreground_mode,
)
from flx_wave3031_models import Circle, OutboundGroup


@dataclass
class SubscriptionItem:
    sub_id: str
    name: str
    url: str
    node_names: List[str] = field(default_factory=list)
    fetch_via: str = "auto"
    user_agent: str = "flx"
    used_gb: float = 0.0
    total_gb: float = 100.0
    expires_days: int = 30
    sync_error: Optional[str] = None
    expanded: bool = True


@dataclass
class RuleItem:
    rule_id: str
    name: str
    addresses: List[str] = field(default_factory=list)
    apps: List[str] = field(default_factory=list)
    action: str = "proxy"  # proxy | direct | reject
    exit_target: str = AUTO_FASTEST_OUTBOUND
    strategy: str = "fastest"
    enabled: bool = True
    expanded: bool = False


@dataclass
class RuleGroupItem:
    group_id: str
    name: str
    kind: str = "builtin"  # builtin | custom | subscription
    rules: List[RuleItem] = field(default_factory=list)


@dataclass
class MeshPeerItem:
    peer_id: str
    name: str
    device_kind: str = "laptop"
    online: bool = True
    enabled: bool = True
    rtt_ms: Optional[int] = 14
    circle_ids: List[str] = field(default_factory=lambda: ["personal"])
    lan_ips: Dict[str, str] = field(default_factory=lambda: {"personal": "100.64.1.2"})
    allow_exit_node: bool = False
    subnet_sharing_enabled: bool = False
    subnet_routes: List[str] = field(default_factory=list)


@dataclass
class NearbyDeviceItem:
    device_id: str
    name: str
    ip: str
    kind: str = "laptop"


@dataclass
class AuditEntry:
    entry_id: str
    timestamp: str
    actor: str  # human | ai | system
    action: str
    detail: str
    status: str = "ok"  # ok | error
    undoable: bool = True


@dataclass
class PairSessionState:
    active_tab: str = "connect"  # connect (Tab 1 default!) | share
    target_lan_id: str = "personal"
    pair_link: str = "flx://pair?k=demo-pub-ed25519&t=AB12CD34"
    short_code: str = "AB12-CD34"
    sas_code: str = ""
    sas_state: str = "idle"  # idle | waiting | incoming | approved | rejected | timeout
    sas_peer_name: str = ""


class FlxDesktopState:
    """Single source of truth driving GTK4 Home, Proxy, Mesh, Pair, Settings, Feedback & Tray."""

    def __init__(self, rpc: Optional[FlxLinuxRpcClient] = None, locale: str = "en", theme_id: str = "system") -> None:
        self.rpc = rpc or FlxLinuxRpcClient()
        self.v1_rpc = FlxLinuxV1Rpc(self.rpc)
        self.locale: str = locale
        self.locale_preference: str = locale
        self.theme_id: str = theme_id
        self.active_nav: str = "home"
        self.home_view: str = "overview"  # overview | topology
        self.proxy_subtab: str = "nodes"  # nodes | rules
        self.settings_open: bool = False
        self.settings_tab: str = "general"
        self.sidebar_collapsed: bool = False
        self.sidebar_width: int = 156

        # Proxy state (Scene 0 by default: 0 nodes, 0 peers)
        self.proxy_enabled: bool = False
        self.routing_mode: str = "rule"
        self.node_strategy: str = "fastest"
        self.exit_scope_kind: str = "all"  # all | node | sub | region | protocol | group
        self.exit_scope_value: str = ""
        self.selected_outbound: str = AUTO_FASTEST_OUTBOUND
        self.takeover_mode: str = "sysproxy"  # sysproxy | tun
        self.tun_permission_granted: bool = True
        self.down_bps: int = 0
        self.up_bps: int = 0
        self.subscriptions: List[SubscriptionItem] = []
        self.nodes: List[OutboundNode] = []
        self.custom_groups: List[OutboundGroup] = []
        self.node_filter_scope: str = "all"
        self.node_filter_value: str = ""
        self.node_sort_mode: str = "default"
        self.node_search: str = ""

        # Rules & Rule DB
        self.rule_groups: List[RuleGroupItem] = [
            RuleGroupItem("default", "默认规则", "builtin", [
                RuleItem("r-direct-cn", "国内直连", ["geosite:cn", "geoip:cn"], [], "direct"),
                RuleItem("r-proxy-ai", "AI 服务", ["openai.com", "anthropic.com"], ["curl"], "proxy"),
            ])
        ]
        self.active_rule_group_id: str = "default"
        self.rule_action_filter: str = "all"
        self.fallback_action: str = "proxy"
        self.fallback_exit: str = AUTO_FASTEST_OUTBOUND
        self.fallback_strategy: str = "fastest"
        self.address_groups: Dict[str, List[str]] = {"工作域名": ["github.com", "gitlab.com"]}
        self.app_groups: Dict[str, List[str]] = {"开发工具": ["code", "git", "cargo"]}
        self.rule_db: RuleDbConfig = RuleDbConfig()

        # Mesh & Pair state
        self.circles: List[Circle] = [Circle.default_personal()]
        self.active_circle_id: str = "personal"
        self.self_device: MeshSelfDeviceConfig = MeshSelfDeviceConfig()
        self.peers: List[MeshPeerItem] = []
        self.nearby_devices: List[NearbyDeviceItem] = []
        self.pair_session: PairSessionState = PairSessionState()
        self.editing_device_id: Optional[str] = None

        # Settings, Audit, Feedback & Toast
        self.general_prefs: Dict[str, Any] = {
            "launch_at_login": False,
            "silent_to_tray": False,
            "on_close_action": "tray",  # tray | quit
            "tray_show_speed": True,
        }
        self.open_access: OpenAccessDesktopConfig = OpenAccessDesktopConfig()
        self.open_access_subtab: str = "connect"  # connect | capabilities | permissions
        self.advanced_prefs: Dict[str, Any] = {
            "dns_mode": "fakeip",
            "proxy_port": 7890,
            "lan_share": False,
            "custom_relay": "",
        }
        self.audit_log: List[AuditEntry] = []
        self.feedback_draft: ZeroTabFeedbackDraft = ZeroTabFeedbackDraft()
        self.last_toast: Optional[ToastSpec] = None
        self._listeners: List[Callable[[], None]] = []

    def subscribe(self, cb: Callable[[], None]) -> None: self._listeners.append(cb)
    def notify(self) -> None:
        for cb in list(self._listeners): cb()
    def t(self, zh: str, en: str) -> str: return translate(zh, en, self.locale)
    def tf(self, zh: str, en: str, *args: Any) -> str: return translate_fmt(zh, en, self.locale, *args)
    @property
    def is_rtl(self) -> bool: return is_rtl(self.locale)
    @property
    def has_nodes(self) -> bool: return any(not n.is_info_placeholder for n in self.nodes)
    @property
    def has_peers(self) -> bool: return len(self.peers) > 0
    @property
    def scene_mode(self) -> str:
        if not self.has_nodes and not self.has_peers: return "scene0"
        if self.has_nodes and not self.has_peers: return "scene1"
        return "scene2" if not self.has_nodes else "active"

    @property
    def degraded_tun(self) -> bool: return self.takeover_mode == "tun" and not self.tun_permission_granted

    def show_toast(self, message: str) -> ToastSpec:
        self.last_toast = build_toast_spec(message)
        self.notify()
        return self.last_toast

    def record_audit(self, action: str, detail: str, actor: str = "human", status: str = "ok") -> AuditEntry:
        entry = AuditEntry(
            entry_id=f"aud-{len(self.audit_log) + 1}",
            timestamp=time.strftime("%H:%M:%S"),
            actor=actor,
            action=action,
            detail=detail,
            status=status,
        )
        self.audit_log.insert(0, entry)
        return entry

    def set_routing_mode(self, mode: str) -> str:
        self.routing_mode = normalize_foreground_mode(mode)
        self.record_audit("mode.set", self.routing_mode)
        self.notify()
        return self.routing_mode

    def set_node_strategy(self, strategy: str) -> str:
        self.node_strategy = strategy if strategy in NODE_STRATEGIES else "fastest"
        self.record_audit("strategy.set", self.node_strategy)
        self.notify()
        return self.node_strategy

    def set_takeover_mode(self, mode: str) -> str:
        self.takeover_mode = "tun" if mode == "tun" else "sysproxy"
        self.record_audit("takeover.set", self.takeover_mode)
        self.notify()
        return self.takeover_mode

    def fallback_to_sysproxy(self) -> None:
        self.takeover_mode = "sysproxy"
        self.record_audit("takeover.fallback", "sysproxy")
        self.show_toast(self.t("已切换为系统代理", "Switched to System Proxy"))

    def authorize_tun(self) -> None:
        self.tun_permission_granted = True
        self.takeover_mode = "tun"
        self.record_audit("tun.authorize", "/dev/net/tun CAP_NET_ADMIN")
        self.show_toast(self.t("已授权虚拟网卡", "Virtual NIC authorized"))

    def detect_universal_kind(self, raw_text: str) -> Tuple[str, str]:
        txt = (raw_text or "").strip()
        if not txt:
            return ("empty", "")
        lower = txt.lower()
        if lower.startswith("flx://pair") or re.fullmatch(r"[A-Za-z0-9]{4}-[A-Za-z0-9]{4}", txt):
            return ("mesh_pair", self.t("已识别设备配对链接", "Detected device pairing link"))
        if lower.startswith(("http://", "https://")):
            return ("subscription", self.t("已识别订阅链接", "Detected subscription URL"))
        for proto, label in (
            ("vless://", "VLESS"), ("vmess://", "VMess"), ("trojan://", "Trojan"),
            ("hysteria2://", "Hysteria2"), ("hy2://", "Hysteria2"),
            ("ss://", "Shadowsocks"), ("tuic://", "TUIC"), ("wireguard://", "WireGuard"),
        ):
            if lower.startswith(proto):
                return ("node", self.tf("已识别 {0} 节点", "Detected {0} node", label))
        return ("unknown", "")

    def add_universal(self, raw_text: str, name: str = "") -> Tuple[bool, str]:
        kind, _ = self.detect_universal_kind(raw_text)
        txt = (raw_text or "").strip()
        if kind == "empty" or kind == "unknown":
            return (False, self.t("请输入有效的订阅链接或节点地址", "Enter a valid subscription URL or node URI"))
        if kind == "mesh_pair":
            self.start_sas_connect(txt)
            return (True, self.t("已发起设备连接请求", "Device connection requested"))
        was_scene0 = self.scene_mode == "scene0"
        if kind == "subscription":
            sub_id = f"sub-{len(self.subscriptions) + 1}"
            sub_name = name.strip() or f"Subscription {len(self.subscriptions) + 1}"
            node_a = OutboundNode(f"{sub_name} · HK-01", "hk.node.example", 443, "vless", "HK", sub_id, 38)
            node_b = OutboundNode(f"{sub_name} · JP-01", "jp.node.example", 443, "hy2", "JP", sub_id, 54)
            self.nodes.extend([node_a, node_b])
            self.subscriptions.append(SubscriptionItem(sub_id, sub_name, txt, [node_a.name, node_b.name]))
            self.selected_outbound = node_a.name
            self.record_audit("sub.fetch", f"{sub_name} (2 nodes)")
        else:
            proto = txt.split("://", 1)[0].lower()
            node_name = name.strip() or f"{proto.upper()}-{len(self.nodes) + 1}"
            node = OutboundNode(node_name, "node.example", 443, proto, "US", "manual", 62)
            self.nodes.append(node)
            self.selected_outbound = node.name
            self.record_audit("node.add", node.name)
        if was_scene0 or not self.proxy_enabled:
            self.proxy_enabled = True
        self.notify()
        return (True, self.t("已添加并启用代理", "Added and enabled proxy"))

    def open_pair_modal(self, tab: str = "connect") -> PairSessionState:
        self.pair_session.active_tab = "share" if tab == "share" else "connect"
        self.pair_session.target_lan_id = self.get_effective_target_lan()[0]
        self.notify()
        return self.pair_session

    def get_effective_target_lan(self) -> Tuple[str, str, str]:
        if self.circles:
            c = next((x for x in self.circles if x.circle_id == self.active_circle_id), self.circles[0])
            return (c.circle_id, c.display_name, c.subnet_cidr)
        return ("personal", self.t("默认局域网", "Default LAN"), "100.64.1.0/24")

    def start_sas_connect(self, target_ref: str, peer_name: str = "Peer Device") -> PairSessionState:
        self.pair_session.sas_code = "482 917"
        self.pair_session.sas_state = "waiting"
        self.pair_session.sas_peer_name = peer_name or target_ref
        self.record_audit("mesh.pair.request", self.pair_session.sas_peer_name)
        self.notify()
        return self.pair_session

    def resolve_sas(self, outcome: str) -> None:
        if outcome == "approved":
            self.pair_session.sas_state = "approved"
            pid = f"peer-{len(self.peers) + 1}"
            ip = f"100.64.1.{len(self.peers) + 2}"
            self.peers.append(MeshPeerItem(pid, self.pair_session.sas_peer_name or "New Device", lan_ips={self.pair_session.target_lan_id: ip}, circle_ids=[self.pair_session.target_lan_id]))
            self.record_audit("mesh.pair.approved", f"{pid} ({ip})")
        elif outcome in ("rejected", "timeout", "incoming"):
            self.pair_session.sas_state = outcome
        else:
            self.pair_session.sas_state = "idle"
        self.notify()

    def open_subnet_edit_from_help(self) -> MeshSelfDeviceConfig:
        """Closed loop: Connection Help -> Subnet CTA (`去开启本机共享`) opens self Device Edit with subnet enabled."""
        self.self_device.subnet_sharing_enabled = True
        self.editing_device_id = "self"
        self.record_audit("mesh.subnet.enable_prompt", ",".join(self.self_device.subnet_routes))
        self.notify()
        return self.self_device

    def delete_peer(self, peer_id: str, confirmed: bool = False) -> bool:
        if not confirmed:
            return False
        before = len(self.peers)
        self.peers = [p for p in self.peers if p.peer_id != peer_id]
        if len(self.peers) < before:
            self.record_audit("mesh.peer.delete", peer_id)
            self.notify()
            return True
        return False

    def active_rule_group(self) -> RuleGroupItem:
        for g in self.rule_groups:
            if g.group_id == self.active_rule_group_id:
                return g
        return self.rule_groups[0]

    def create_rule_group(self, name: str, duplicate_from: Optional[str] = None) -> RuleGroupItem:
        gid = f"rg-{len(self.rule_groups) + 1}"
        src_rules: List[RuleItem] = []
        if duplicate_from:
            src = next((g for g in self.rule_groups if g.group_id == duplicate_from), None)
            if src:
                src_rules = [RuleItem(f"{gid}-{i}", r.name, list(r.addresses), list(r.apps), r.action, r.exit_target, r.strategy, r.enabled) for i, r in enumerate(src.rules)]
        grp = RuleGroupItem(gid, name.strip() or f"Group {len(self.rule_groups) + 1}", "custom", src_rules)
        self.rule_groups.append(grp)
        self.active_rule_group_id = gid
        self.record_audit("rules.group.create", grp.name)
        self.notify()
        return grp

    def cycle_theme(self) -> str:
        self.theme_id = next_theme_id(self.theme_id)
        self.notify()
        return self.theme_id
