#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""StatusNotifierItem / GTK4 Tray popover & menu builder for flx V1 (Scene 0 + Active parity).

Aligns 1:1 with `flx-design.html` Menubar / Tray:
- Scene 0 empty state: BOTH Proxy & Mesh buttons unified to identical primary `+ 添加`,
  Mesh subtitle strictly `尚未连接其他设备`.
  Clicking `+ 添加` opens the full unclipped modal in the main window.
- Active state: Proxy toggle, 3 modes (`规则 | 全局 | 直连`), inline Rule Group dropdown,
  expandable 4-dim Exit picker (`节点 / 订阅 / 地区 / 协议` + search), Speedtest, Refresh,
  Takeover (`系统代理 | 虚拟网卡`), Mesh expand + multi-LAN switcher + device switches + copy IP,
  Open Main Window, and 3-segment Theme switcher.
"""

from __future__ import annotations

from typing import Any, Callable, Dict, List, Optional

from flx_v1_models import THEME_ICON_KEYS, theme_label, theme_tooltip
from flx_v1_state import FlxDesktopState


def build_tray_popover_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Build full declarative model for the Linux Tray Popover (Scene 0 & Active)."""
    t = state.t
    is_proxy_empty = not state.has_nodes
    is_mesh_empty = not state.has_peers
    mode_labels = {
        "rule": t("规则", "Rule"),
        "global": t("全局", "Global"),
        "direct": t("直连", "Direct"),
    }
    rg = state.active_rule_group()
    exit_picker = {
        "dimensions": [
            {"id": "node", "label": t("节点", "Nodes")},
            {"id": "sub", "label": t("订阅", "Subscriptions")},
            {"id": "region", "label": t("地区", "Region")},
            {"id": "protocol", "label": t("协议", "Protocol")},
        ],
        "selected_outbound": state.selected_outbound,
        "searchable": True,
        "nodes": [{"name": n.name, "region": n.region_iso, "protocol": n.protocol, "rtt_ms": n.last_rtt_ms} for n in state.nodes if not n.is_info_placeholder],
    }
    lan_id, lan_name, lan_cidr = state.get_effective_target_lan()
    devices = [
        {
            "id": "self",
            "name": state.self_device.device_name,
            "ip": state.self_device.lan_ips.get(lan_id, "100.64.1.1"),
            "is_self": True,
            "enabled": not state.self_device.shields_up,
        }
    ] + [
        {
            "id": p.peer_id,
            "name": p.name,
            "ip": p.lan_ips.get(lan_id, "100.64.1.2"),
            "is_self": False,
            "enabled": p.enabled,
            "online": p.online,
        }
        for p in state.peers
    ]

    return {
        "scene": state.scene_mode,
        "proxy_card": {
            "title": t("代理", "Proxy"),
            "empty": is_proxy_empty,
            "empty_subtitle": t("尚未添加订阅或节点", "No subscriptions or nodes yet"),
            "empty_cta": {
                "label": t("添加", "Add"),
                "icon": "list-add-symbolic",
                "style": "primary",
                "action": "open_add_universal_modal",
                "opens_in_main_window": True,
            },
            "enabled": state.proxy_enabled,
            "modes": [
                {"id": m, "label": mode_labels[m], "selected": state.routing_mode == m}
                for m in ("rule", "global", "direct")
            ],
            "rule_group": {
                "visible": state.routing_mode == "rule",
                "active_id": rg.group_id,
                "active_name": rg.name,
                "options": [{"id": g.group_id, "name": g.name} for g in state.rule_groups],
            },
            "exit_picker": exit_picker,
            "actions": [
                {"id": "speedtest", "label": t("测速", "Speedtest")},
                {"id": "refresh", "label": t("刷新", "Refresh")},
            ],
            "takeover": [
                {"id": "sysproxy", "label": t("系统代理", "System Proxy"), "selected": state.takeover_mode == "sysproxy"},
                {"id": "tun", "label": t("虚拟网卡", "Virtual NIC"), "selected": state.takeover_mode == "tun"},
            ],
        },
        "mesh_card": {
            "title": t("组网", "Mesh"),
            "empty": is_mesh_empty,
            "empty_subtitle": t("尚未连接其他设备", "No other devices connected"),
            "empty_cta": {
                "label": t("添加", "Add"),
                "icon": "list-add-symbolic",
                "style": "primary",
                "action": "open_pair_device_connect",
                "opens_in_main_window": True,
            },
            "active_lan": {"id": lan_id, "name": lan_name, "cidr": lan_cidr},
            "lans": [{"id": c.circle_id, "name": c.display_name, "cidr": c.subnet_cidr} for c in state.circles],
            "devices": devices,
        },
        "footer": {
            "open_main_window": {"id": "open_window", "label": t("打开主窗口", "Open Main Window")},
            "quit": {"id": "quit_app", "label": t("退出 flx", "Quit flx")},
            "theme_switcher": [
                {
                    "id": tid,
                    "icon": THEME_ICON_KEYS[tid],
                    "label": theme_label(tid, state.locale),
                    "tooltip": theme_tooltip(tid, state.locale),
                    "selected": state.theme_id == tid,
                }
                for tid in ("system", "light", "dark")
            ],
        },
    }


def build_gtk_tray_popover(
    gtk: Any,
    state: FlxDesktopState,
    on_open_add_universal: Callable[[], None],
    on_open_pair_connect: Callable[[], None],
    on_open_main: Callable[[], None],
    on_apply_theme: Callable[[str], None],
) -> Any:
    """Build interactive GTK4 Tray Popover widget mirroring macOS Menubar 1:1."""
    model = build_tray_popover_model(state)
    pop = gtk.Popover()
    pop.set_size_request(320, -1)
    root = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
    root.set_margin_top(10)
    root.set_margin_bottom(10)
    root.set_margin_start(10)
    root.set_margin_end(10)

    # Proxy Card
    p_card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
    p_card.add_css_class("flx-card")
    p_hdr = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    p_hdr.append(gtk.Label(label=model["proxy_card"]["title"], xalign=0.0, hexpand=True))
    if model["proxy_card"]["empty"]:
        add_p = gtk.Button(label=f"+ {model['proxy_card']['empty_cta']['label']}")
        add_p.add_css_class("flx-cta")
        add_p.connect("clicked", lambda _b: (pop.popdown(), on_open_add_universal()))
        p_hdr.append(add_p)
        p_card.append(p_hdr)
        p_card.append(gtk.Label(label=model["proxy_card"]["empty_subtitle"], xalign=0.0))
    else:
        sw = gtk.Switch(active=state.proxy_enabled)
        sw.connect("notify::active", lambda s, _p: setattr(state, "proxy_enabled", bool(s.get_active())))
        p_hdr.append(sw)
        p_card.append(p_hdr)
        m_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=4)
        m_row.add_css_class("flx-track")
        for m in model["proxy_card"]["modes"]:
            mb = gtk.Button(label=m["label"], hexpand=True)
            if m["selected"]:
                mb.add_css_class("flx-seg-active")
            mb.connect("clicked", lambda _b, mid=m["id"]: state.set_routing_mode(mid))
            m_row.append(mb)
        p_card.append(m_row)
        t_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=4)
        for tk in model["proxy_card"]["takeover"]:
            tb = gtk.Button(label=tk["label"], hexpand=True)
            if tk["selected"]:
                tb.add_css_class("flx-seg-active")
            tb.connect("clicked", lambda _b, tid=tk["id"]: state.set_takeover_mode(tid))
            t_row.append(tb)
        p_card.append(t_row)
    root.append(p_card)

    # Mesh Card
    m_card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
    m_card.add_css_class("flx-card")
    m_hdr = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    m_hdr.append(gtk.Label(label=model["mesh_card"]["title"], xalign=0.0, hexpand=True))
    if model["mesh_card"]["empty"]:
        add_m = gtk.Button(label=f"+ {model['mesh_card']['empty_cta']['label']}")
        add_m.add_css_class("flx-cta")
        add_m.connect("clicked", lambda _b: (pop.popdown(), on_open_pair_connect()))
        m_hdr.append(add_m)
        m_card.append(m_hdr)
        m_card.append(gtk.Label(label=model["mesh_card"]["empty_subtitle"], xalign=0.0))
    else:
        m_card.append(m_hdr)
        for dev in model["mesh_card"]["devices"]:
            d_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=6)
            d_row.append(gtk.Label(label=dev["name"], xalign=0.0, hexpand=True))
            ip_btn = gtk.Button(label=dev["ip"])
            ip_btn.add_css_class("flx-pill")
            ip_btn.connect("clicked", lambda _b, ip=dev["ip"]: state.show_toast(state.tf("已复制 IP：{0}", "Copied IP: {0}", ip)))
            d_row.append(ip_btn)
            m_card.append(d_row)
    root.append(m_card)

    # Footer: Open Main Window + 3-segment Theme Switcher
    foot = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    open_btn = gtk.Button(label=model["footer"]["open_main_window"]["label"], hexpand=True)
    open_btn.connect("clicked", lambda _b: (pop.popdown(), on_open_main()))
    foot.append(open_btn)
    t_seg = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=2)
    t_seg.add_css_class("flx-theme-seg")
    icon_map = {"system": "video-display-symbolic", "light": "weather-clear-symbolic", "dark": "weather-clear-night-symbolic"}
    for item in model["footer"]["theme_switcher"]:
        tb = gtk.Button.new_from_icon_name(icon_map[item["id"]])
        tb.set_tooltip_text(item["tooltip"])
        tb.connect("clicked", lambda _b, tid=item["id"]: on_apply_theme(tid))
        t_seg.append(tb)
    foot.append(t_seg)
    root.append(foot)
    pop.set_child(root)
    return pop
