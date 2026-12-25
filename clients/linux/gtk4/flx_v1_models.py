#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""V1 models, desktop navigation, tray menu, Linux permissions & V1 RPC helpers for flx GTK4."""

from __future__ import annotations

import os
import time
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Sequence, Tuple

from flx_i18n_packs import get_cached_pack, normalize_concrete_code
from flx_i18n_ui import translate, translate_fmt
from flx_rpc_client import FlxLinuxRpcClient
from flx_wave18_models import AUTO_FASTEST_OUTBOUND, NODE_STRATEGIES, OutboundNode
from flx_wave86_l1_models import format_latency_ms

YOUKUN_MOTION_DURATION_MS = 420
YOUKUN_MOTION_THROTTLE_S = 1.2


class YoukunLinuxMotionController:
    """SSOT 420ms Youkun click micro-motion for Wayland/X11/StatusNotifierItem tray."""

    def __init__(self) -> None:
        self._last_trigger_monotonic = -YOUKUN_MOTION_THROTTLE_S

    @staticmethod
    def is_reduce_motion_enabled() -> bool:
        return os.environ.get("FLX_REDUCE_MOTION") == "1" or os.environ.get("GTK_ENABLE_ANIMATIONS") == "0"

    def try_trigger(self, now: Optional[float] = None) -> bool:
        if self.is_reduce_motion_enabled():
            return False
        ts = time.monotonic() if now is None else now
        if (ts - self._last_trigger_monotonic) < YOUKUN_MOTION_THROTTLE_S:
            return False
        self._last_trigger_monotonic = ts
        return True

V1_RELEASE_SCOPE: Dict[str, bool] = {
    "show_builtin_ai": False,
    "show_live_conns": False,
    "show_v2_devices": False,
    "show_traffic_takeover_toggle": True,
    "open_access_http_only": False,
}

DESKTOP_PRIMARY_NAV: Tuple[str, ...] = ("home", "proxy", "mesh")
DESKTOP_FOOTER_NAV: Tuple[str, ...] = ("feedback", "settings")
V1_SETTINGS_TABS: Tuple[str, ...] = (
    "general",
    "open_access",
    "permissions",
    "logs",
    "advanced",
    "about",
)
SUB_FETCH_VIA_OPTIONS: Tuple[str, ...] = ("auto", "direct", "proxy")
SUB_USER_AGENT_OPTIONS: Tuple[str, ...] = ("flx", "clash", "shadowrocket")
BACKUP_FILE_EXTENSION = "flxbackup"

THEME_LABELS_ZH: Dict[str, str] = {"system": "系统", "light": "浅色", "dark": "深色"}
THEME_LABELS_EN: Dict[str, str] = {"system": "System", "light": "Light", "dark": "Dark"}
THEME_ICON_KEYS: Dict[str, str] = {"system": "monitor", "light": "sun", "dark": "moon"}


def theme_label(theme_id: str, locale: str = "en") -> str:
    """Localized theme label (built-in `zh-CN` + `en`; other 27 languages load dynamically with silent `en` fallback)."""
    canon = normalize_concrete_code(locale)
    if canon == "zh-CN":
        return THEME_LABELS_ZH.get(theme_id, "系统")
    if canon != "en":
        pack = get_cached_pack(canon)
        if pack and isinstance(pack.get("theme"), dict):
            val = pack["theme"].get(theme_id)
            if isinstance(val, str) and val:
                return val
    return THEME_LABELS_EN.get(theme_id, "System")


def theme_tooltip(theme_id: str, locale: str = "en") -> str:
    """Localized theme tooltip with localized prefix (zero Chinese leak in non-Chinese locales)."""
    canon = normalize_concrete_code(locale)
    lbl = theme_label(theme_id, locale)
    if canon == "zh-CN":
        return f"主题：{lbl}"
    if canon != "en":
        pack = get_cached_pack(canon)
        if pack and isinstance(pack.get("theme"), dict):
            tpl = pack["theme"].get("tooltip")
            if isinstance(tpl, str) and "{0}" in tpl:
                return tpl.replace("{0}", lbl)
    return f"Theme: {lbl}"


def theme_label_zh(theme_id: str) -> str:
    return theme_label(theme_id, "zh-Hans")


def theme_tooltip_zh(theme_id: str) -> str:
    return theme_tooltip(theme_id, "zh-Hans")


def next_theme_id(theme_id: str) -> str:
    if theme_id == "system":
        return "light"
    if theme_id == "light":
        return "dark"
    return "system"


def build_sidebar_theme_switcher_model(
    theme_id: str = "system", sidebar_collapsed: bool = False, locale: str = "en"
) -> Dict[str, Any]:
    """Approved frameless-above sidebar bottom quick theme switcher (zero horizontal divider line)."""
    active = theme_id if theme_id in THEME_LABELS_ZH else "system"
    return {
        "active_theme": active,
        "active_tooltip": theme_tooltip(active, locale),
        "next_theme": next_theme_id(active),
        "collapsed": bool(sidebar_collapsed),
        "mode": "cycle_icon" if sidebar_collapsed else "segmented_3",
        "has_divider_above": False,
        "items": [
            {
                "id": tid,
                "icon": THEME_ICON_KEYS[tid],
                "label": theme_label(tid, locale),
                "tooltip": theme_tooltip(tid, locale),
                "selected": tid == active,
            }
            for tid in ("system", "light", "dark")
        ],
    }


@dataclass(frozen=True)
class HomeSummaryCell:
    cell_id: str
    line1_label: str
    line2_value: str
    line3_detail: str


@dataclass(frozen=True)
class RemoteRuleSet:
    ruleset_id: str
    name: str
    url: str
    fmt: str = "mrs"
    outbound: str = "proxy"
    update_interval_hours: int = 24


@dataclass
class RuleDbConfig:
    geo_version: str = "v2026.12.24"
    geo_auto_update: str = "daily"
    geo_source_url: str = "https://rules.flx.dev/geosite-geoip.dat"
    remote_rulesets: List[RemoteRuleSet] = field(default_factory=list)


@dataclass
class MeshSelfDeviceConfig:
    device_name: str = "linux-desktop"
    shields_up: bool = False
    allow_exit_node: bool = False
    subnet_sharing_enabled: bool = False
    subnet_routes: List[str] = field(default_factory=lambda: ["192.168.1.0/24"])
    custom_relay_url: str = ""
    circle_ids: List[str] = field(default_factory=lambda: ["personal"])
    lan_ips: Dict[str, str] = field(default_factory=lambda: {"personal": "100.64.1.1"})


@dataclass
class OpenAccessDesktopConfig:
    stdio_enabled: bool = True
    http_enabled: bool = False
    http_port: int = 7891
    timeout_sec: int = 30
    http_lan_circles: List[str] = field(default_factory=list)
    cli_installed: bool = False


@dataclass
class ZeroTabFeedbackDraft:
    text: str = ""
    screenshots: List[str] = field(default_factory=list)
    contact: str = ""
    include_diagnostics: bool = True
    preview_diagnostics: bool = False
    MAX_SCREENSHOTS: int = 4

    @property
    def can_submit(self) -> bool:
        return bool(self.text.strip() or self.screenshots)

    def add_screenshot(self, filename: str) -> None:
        if len(self.screenshots) < self.MAX_SCREENSHOTS:
            self.screenshots.append(filename)


LINUX_SYSTEM_PERMISSIONS: Tuple[Dict[str, str], ...] = (
    {
        "id": "tun_device",
        "title": "Virtual NIC (/dev/net/tun)",
        "technical_key": "CAP_NET_ADMIN + /dev/net/tun",
        "detail": "Kernel TUN device for full-traffic takeover including CLI and non-proxy apps.",
    },
    {
        "id": "systemd_service",
        "title": "systemd Hardened Daemon",
        "technical_key": "flx-daemon.service (NoNewPrivileges=true, ProtectSystem=strict)",
        "detail": "Non-root daemon serving 0600/0700 Unix Domain Socket /run/flx/flx.sock.",
    },
    {
        "id": "firewall_rules",
        "title": "Linux Firewall (nftables / ufw / firewalld)",
        "technical_key": "clients/linux/nftables/flx-tproxy.nft",
        "detail": "Allow local mesh P2P UDP/TCP and optional transparent proxy rules.",
    },
    {
        "id": "desktop_notify",
        "title": "Desktop Notifications",
        "technical_key": "org.freedesktop.Notifications",
        "detail": "Surface first-time peer approval prompts and failover alerts.",
    },
)


def build_home_summary_cells(
    connected: bool,
    routing_mode: str,
    selected_outbound: str,
    active_node: Optional[OutboundNode],
    total_nodes: int,
    total_rules: int,
    node_strategy: str = "fastest",
    locale: str = "en",
) -> List[HomeSummaryCell]:
    t = lambda zh, en: translate(zh, en, locale)
    is_auto = selected_outbound.lower() == AUTO_FASTEST_OUTBOUND
    rtt = format_latency_ms(active_node.last_rtt_ms if active_node else None)
    mode_map = {
        "rule": (t("规则", "Rule"), translate_fmt("{0} 条规则", "{0} routing rules", locale, total_rules)),
        "global": (t("全局", "Global"), t("全部流量走代理", "All traffic via proxy")),
        "direct": (t("直连", "Direct"), t("全部流量直接连接", "All traffic direct")),
    }
    strat_map = {
        "fastest": (t("速度优先", "Fastest"), t("自动选择延迟最低节点", "Auto pick lowest RTT")),
        "failover": (t("故障转移", "Failover"), t("主节点异常时自动顺延切换", "Auto fail over on error")),
        "random": (t("随机均衡", "Load Balance"), t("在可用节点间随机分摊流量", "Distribute randomly")),
    }
    m_val, m_sub = mode_map.get(routing_mode, mode_map["rule"])
    s_key = node_strategy if node_strategy in NODE_STRATEGIES else "fastest"
    s_val, s_sub = strat_map[s_key] if is_auto else (t("手动固定", "Pinned"), t("固定单一节点", "Fixed single node"))
    return [
        HomeSummaryCell("mode", t("代理模式", "Proxy Mode"), m_val, m_sub),
        HomeSummaryCell(
            "scope",
            t("出口范围", "Exit Scope"),
            t("全部节点", "All Nodes") if is_auto else (active_node.region_iso if active_node else t("手动", "Manual")),
            translate_fmt("{0} 个可用节点", "{0} available nodes", locale, total_nodes),
        ),
        HomeSummaryCell("strategy", t("节点策略", "Node Strategy"), s_val, s_sub),
        HomeSummaryCell(
            "exit",
            t("当前出口", "Active Exit"),
            (active_node.name if active_node else t("自动", "Auto")) if connected else t("未开启", "Off"),
            f"{rtt} · {active_node.protocol if active_node else 'VLESS'}" if connected else t("当前不经过 flx 代理，全部流量直接连接", "Enable proxy to route"),
        ),
    ]


def build_tray_menu_model(
    proxy_enabled: bool,
    routing_mode: str,
    virtual_nic_enabled: bool,
    active_exit_label: str,
    has_nodes: bool = True,
    has_peers: bool = True,
    locale: str = "en",
) -> List[Dict[str, Any]]:
    """StatusNotifierItem / AppIndicator V1 tray menu (Scene 0 + Active parity, localized)."""
    t = lambda zh, en: translate(zh, en, locale)
    items: List[Dict[str, Any]] = []
    if not has_nodes:
        items.append({"id": "open_add_universal", "label": f"+ {t('添加', 'Add')} ({t('代理', 'Proxy')})", "checked": False})
    else:
        items.extend([
            {"id": "toggle_proxy", "label": t("关闭代理", "Disconnect Proxy") if proxy_enabled else t("开启代理", "Enable Proxy"), "checked": proxy_enabled},
            {"id": "mode_rule", "label": f"{t('模式', 'Mode')}: {t('规则', 'Rule')}", "checked": routing_mode == "rule"},
            {"id": "mode_global", "label": f"{t('模式', 'Mode')}: {t('全局', 'Global')}", "checked": routing_mode == "global"},
            {"id": "mode_direct", "label": f"{t('模式', 'Mode')}: {t('直连', 'Direct')}", "checked": routing_mode == "direct"},
            {"id": "takeover_sysproxy", "label": f"{t('接管', 'Takeover')}: {t('系统代理', 'System Proxy')}", "checked": not virtual_nic_enabled},
            {"id": "takeover_tun", "label": f"{t('接管', 'Takeover')}: {t('虚拟网卡', 'Virtual NIC (/dev/net/tun)')}", "checked": virtual_nic_enabled},
            {"id": "active_exit", "label": f"{t('出口', 'Exit')}: {active_exit_label}", "checked": False},
            {"id": "speedtest", "label": t("全部测速", "Test All"), "checked": False},
            {"id": "refresh_subs", "label": t("刷新订阅", "Refresh Subscriptions"), "checked": False},
        ])
    if not has_peers:
        items.append({"id": "open_pair_connect", "label": f"+ {t('添加', 'Add')} ({t('尚未连接其他设备', 'No other devices connected')})", "checked": False})
    items.extend([
        {"id": "open_window", "label": t("打开主窗口", "Open Main Window"), "checked": False},
        {"id": "quit_app", "label": t("退出 flx", "Quit flx"), "checked": False},
    ])
    return items


class FlxLinuxV1Rpc:
    """V1 JSON-RPC 2.0 request builders wrapping `FlxLinuxRpcClient`."""

    def __init__(self, client: FlxLinuxRpcClient) -> None:
        self._client = client

    def _human(self, extra: Dict[str, Any]) -> Dict[str, Any]:
        out: Dict[str, Any] = {"actor_kind": "human", "actor_id": "linux-gtk4", "trust": "trusted_user"}
        out.update(extra)
        return out

    def build_ruleset_list(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("ruleset.list", self._human({}), locale)

    def build_ruleset_upsert(self, rs: RemoteRuleSet, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("ruleset.upsert", self._human({"id": rs.ruleset_id, "name": rs.name, "url": rs.url, "format": rs.fmt}), locale)

    def build_ruleset_remove(self, ruleset_id: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("ruleset.remove", self._human({"id": ruleset_id}), locale)

    def build_ruleset_refresh(self, ruleset_id: Optional[str] = None, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("ruleset.refresh", self._human({"id": ruleset_id} if ruleset_id else {}), locale)

    def build_sub_fetch(self, url: str, name: str, fetch_via: str = "auto", user_agent: str = "flx", locale: Optional[str] = None) -> Dict[str, Any]:
        via = fetch_via if fetch_via in SUB_FETCH_VIA_OPTIONS else "auto"
        ua = user_agent if user_agent in SUB_USER_AGENT_OPTIONS else "flx"
        return self._client.build_request("sub.fetch", self._human({"url": url, "group": name, "fetch_via": via, "user_agent": ua}), locale)

    def build_mesh_device_update(self, cfg: MeshSelfDeviceConfig, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("mesh.device_update", self._human({
            "id": "self", "name": cfg.device_name, "shields_up": cfg.shields_up,
            "allow_exit_node": cfg.allow_exit_node, "share_local_subnet": cfg.subnet_sharing_enabled,
            "subnet_cidrs": cfg.subnet_routes if cfg.subnet_sharing_enabled else [],
            "circles": cfg.circle_ids, "lan_ips": cfg.lan_ips,
        }), locale)

    def build_mesh_subnet_set(self, routes: Sequence[str], enabled: bool, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("mesh.subnet_set", self._human({"cidrs": list(routes), "share_local_subnet": bool(enabled)}), locale)

    def build_mesh_relay_set(self, relay_url: str, locale: Optional[str] = None) -> Dict[str, Any]:
        trimmed = relay_url.strip()
        return self._client.build_request("mesh.relay_set", self._human({"url": trimmed} if trimmed else {"clear": True}), locale)

    def build_backup_export(self, passphrase: str, output_path: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("backup.export", self._human({"passphrase": passphrase, "path": output_path}), locale)

    def build_backup_import(self, passphrase: str, input_path: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("backup.import", self._human({"passphrase": passphrase, "path": input_path}), locale)

    def build_config_reset(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("config.reset", self._human({}), locale)

    def build_open_access_set(self, cfg: OpenAccessDesktopConfig, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("open_access.set", self._human({
            "stdio_enabled": cfg.stdio_enabled, "http_enabled": cfg.http_enabled,
            "http_port": cfg.http_port, "timeout_sec": cfg.timeout_sec, "http_lan_circles": cfg.http_lan_circles,
        }), locale)
