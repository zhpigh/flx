#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""V1 models, desktop navigation, tray menu, Linux permissions & V1 RPC helpers for flx GTK4."""

from __future__ import annotations

import os
import time
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Sequence, Tuple

from flx_rpc_client import FlxLinuxRpcClient
from flx_wave18_models import AUTO_FASTEST_OUTBOUND, OutboundNode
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
    """Localized theme label (`系统 / 浅色 / 深色` in zh-Hans, `System / Light / Dark` in en, etc.)."""
    norm = (locale or "en").replace("_", "-").lower()
    if norm.startswith(("zh-hant", "zh-tw", "zh-hk")):
        return {"system": "系統", "light": "淺色", "dark": "深色"}.get(theme_id, "系統")
    if norm.startswith("zh"):
        return THEME_LABELS_ZH.get(theme_id, "系统")
    if norm.startswith("ja"):
        return {"system": "システム", "light": "ライト", "dark": "ダーク"}.get(theme_id, "システム")
    if norm.startswith("ko"):
        return {"system": "시스템", "light": "라이트", "dark": "다크"}.get(theme_id, "시스템")
    if norm.startswith("ar"):
        return {"system": "النظام", "light": "فاتح", "dark": "داكن"}.get(theme_id, "النظام")
    return THEME_LABELS_EN.get(theme_id, "System")


def theme_tooltip(theme_id: str, locale: str = "en") -> str:
    """Localized theme tooltip with localized prefix (zero Chinese leak in non-Chinese locales)."""
    norm = (locale or "en").replace("_", "-").lower()
    lbl = theme_label(theme_id, locale)
    if norm.startswith(("zh-hant", "zh-tw", "zh-hk")):
        return f"主題：{lbl}"
    if norm.startswith("zh"):
        return f"主题：{lbl}"
    if norm.startswith("ja"):
        return f"テーマ：{lbl}"
    if norm.startswith("ko"):
        return f"테마: {lbl}"
    if norm.startswith("ar"):
        return f"المظهر: {lbl}"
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
) -> List[HomeSummaryCell]:
    is_auto = selected_outbound.lower() == AUTO_FASTEST_OUTBOUND
    rtt = format_latency_ms(active_node.last_rtt_ms if active_node else None)
    return [
        HomeSummaryCell(
            "mode",
            "Proxy Mode",
            "Global" if routing_mode == "global" else "Rule",
            "All traffic via proxy" if routing_mode == "global" else f"{total_rules} routing rules",
        ),
        HomeSummaryCell(
            "scope",
            "Exit Scope",
            "All Nodes" if is_auto else (active_node.region_iso if active_node else "Manual"),
            f"{total_nodes} available nodes",
        ),
        HomeSummaryCell(
            "strategy",
            "Node Strategy",
            "Fastest" if is_auto else "Pinned",
            "Auto pick lowest RTT" if is_auto else "Fixed single node",
        ),
        HomeSummaryCell(
            "exit",
            "Active Exit",
            (active_node.name if active_node else "Auto") if connected else "Off",
            f"{rtt} · {active_node.protocol if active_node else 'VLESS'}" if connected else "Enable proxy to route",
        ),
    ]


def build_tray_menu_model(
    proxy_enabled: bool,
    routing_mode: str,
    virtual_nic_enabled: bool,
    active_exit_label: str,
) -> List[Dict[str, Any]]:
    """StatusNotifierItem / AppIndicator V1 tray menu (zero V2 live-conns/AI clutter)."""
    return [
        {"id": "toggle_proxy", "label": "Disconnect Proxy" if proxy_enabled else "Enable Proxy", "checked": proxy_enabled},
        {"id": "mode_rule", "label": "Mode: Rule", "checked": routing_mode == "rule"},
        {"id": "mode_global", "label": "Mode: Global", "checked": routing_mode == "global"},
        {"id": "takeover_sysproxy", "label": "Takeover: System Proxy", "checked": not virtual_nic_enabled},
        {"id": "takeover_tun", "label": "Takeover: Virtual NIC (/dev/net/tun)", "checked": virtual_nic_enabled},
        {"id": "active_exit", "label": f"Exit: {active_exit_label}", "checked": False},
        {"id": "open_window", "label": "Open flx", "checked": False},
        {"id": "quit_app", "label": "Quit flx", "checked": False},
    ]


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
        return self._client.build_request(
            "ruleset.upsert",
            self._human({
                "id": rs.ruleset_id,
                "name": rs.name,
                "url": rs.url,
                "format": rs.fmt,
            }),
            locale,
        )

    def build_ruleset_remove(self, ruleset_id: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("ruleset.remove", self._human({"id": ruleset_id}), locale)

    def build_ruleset_refresh(self, ruleset_id: Optional[str] = None, locale: Optional[str] = None) -> Dict[str, Any]:
        extra = {"id": ruleset_id} if ruleset_id else {}
        return self._client.build_request("ruleset.refresh", self._human(extra), locale)

    def build_sub_fetch(
        self, url: str, name: str, fetch_via: str = "auto", user_agent: str = "flx", locale: Optional[str] = None
    ) -> Dict[str, Any]:
        via = fetch_via if fetch_via in SUB_FETCH_VIA_OPTIONS else "auto"
        ua = user_agent if user_agent in SUB_USER_AGENT_OPTIONS else "flx"
        return self._client.build_request(
            "sub.fetch",
            self._human({"url": url, "group": name, "fetch_via": via, "user_agent": ua}),
            locale,
        )

    def build_mesh_device_update(self, cfg: MeshSelfDeviceConfig, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request(
            "mesh.device_update",
            self._human({
                "id": "self",
                "name": cfg.device_name,
                "shields_up": cfg.shields_up,
                "allow_exit_node": cfg.allow_exit_node,
                "share_local_subnet": cfg.subnet_sharing_enabled,
                "subnet_cidrs": cfg.subnet_routes if cfg.subnet_sharing_enabled else [],
                "circles": cfg.circle_ids,
                "lan_ips": cfg.lan_ips,
            }),
            locale,
        )

    def build_mesh_subnet_set(self, routes: Sequence[str], enabled: bool, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request(
            "mesh.subnet_set",
            self._human({"cidrs": list(routes), "share_local_subnet": bool(enabled)}),
            locale,
        )

    def build_mesh_relay_set(self, relay_url: str, locale: Optional[str] = None) -> Dict[str, Any]:
        trimmed = relay_url.strip()
        extra = {"url": trimmed} if trimmed else {"clear": True}
        return self._client.build_request("mesh.relay_set", self._human(extra), locale)

    def build_backup_export(self, passphrase: str, output_path: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request(
            "backup.export",
            self._human({"passphrase": passphrase, "path": output_path}),
            locale,
        )

    def build_backup_import(self, passphrase: str, input_path: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request(
            "backup.import",
            self._human({"passphrase": passphrase, "path": input_path}),
            locale,
        )

    def build_config_reset(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request("config.reset", self._human({}), locale)

    def build_open_access_set(self, cfg: OpenAccessDesktopConfig, locale: Optional[str] = None) -> Dict[str, Any]:
        return self._client.build_request(
            "open_access.set",
            self._human({
                "stdio_enabled": cfg.stdio_enabled,
                "http_enabled": cfg.http_enabled,
                "http_port": cfg.http_port,
                "timeout_sec": cfg.timeout_sec,
                "http_lan_circles": cfg.http_lan_circles,
            }),
            locale,
        )
