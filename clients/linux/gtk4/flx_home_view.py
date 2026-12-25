#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Home view (Overview + Topology + Scene 0/1/2/5 + Interactive Popovers) for Linux GTK4."""

from __future__ import annotations

from typing import Any, Callable, Dict, List

from flx_v1_state import FlxDesktopState


def _fmt_bps(bps: int) -> str:
    if bps >= 1024 * 1024:
        return f"{bps / (1024 * 1024):.1f} MB/s"
    if bps >= 1024:
        return f"{bps / 1024:.0f} KB/s"
    return f"{bps} B/s"


def build_home_view_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Declarative Home model covering Scene 0/1/2/5, Overview, Topology, Hero & Mesh."""
    t = state.t
    mode_map = {
        "rule": (t("规则", "Rule"), t("按规则智能分流", "Route by rules")),
        "global": (t("全局", "Global"), t("全部流量走代理", "All traffic via proxy")),
        "direct": (t("直连", "Direct"), t("全部流量直接连接", "All traffic direct")),
    }
    strat_map = {
        "fastest": (t("速度优先", "Fastest"), t("自动选择延迟最低节点", "Pick lowest latency")),
        "failover": (t("故障转移", "Failover"), t("主节点异常时自动顺延切换", "Auto fail over on error")),
        "random": (t("随机均衡", "Load Balance"), t("在可用节点间随机分摊流量", "Distribute randomly")),
    }
    mode_lbl, mode_sub = mode_map.get(state.routing_mode, mode_map["rule"])
    strat_lbl, strat_sub = strat_map.get(state.node_strategy, strat_map["fastest"])
    hero_sub = (
        f"↓ {_fmt_bps(state.down_bps)} · ↑ {_fmt_bps(state.up_bps)}"
        if state.proxy_enabled
        else t("当前不经过 flx 代理，全部流量直接连接", "Direct connection without flx proxy")
    )
    return {
        "scene": state.scene_mode,
        "home_view": state.home_view,
        "scene0": {
            "title": t("开始使用 flx", "Get started with flx"),
            "proxy_title": t("代理上网", "Proxy Internet"),
            "proxy_desc": t("导入订阅链接或单个节点，按规则加密访问互联网", "Import a subscription or node for encrypted rule-based browsing"),
            "proxy_cta": t("添加订阅或节点", "Add Subscription or Node"),
            "mesh_title": t("设备组网", "Device Mesh"),
            "mesh_desc": t("将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连", "Connect computers, phones, and servers into a private direct network"),
            "mesh_primary_cta": t("添加设备", "Add Device"),
            "mesh_secondary_cta": t("分享链接", "Share Link"),
            "bottom_caption": t("完成任意一项配置后，首页将自动切换为实时网络总览", "Once configured, Home automatically switches to live network overview"),
        },
        "degraded_tun": {
            "visible": state.degraded_tun,
            "message": t("虚拟网卡需要 /dev/net/tun 与 CAP_NET_ADMIN 权限", "Virtual NIC requires /dev/net/tun & CAP_NET_ADMIN permission"),
            "fallback_cta": t("暂用系统代理", "Use System Proxy"),
            "authorize_cta": t("一键授权", "Authorize"),
        },
        "hero": {
            "enabled": state.proxy_enabled,
            "title": t("代理已开启", "Proxy Enabled") if state.proxy_enabled else t("代理已关闭", "Proxy Off"),
            "subtitle": hero_sub,
            "takeover_mode": state.takeover_mode,
            "cells": [
                {"id": "mode", "label": t("代理模式", "Proxy Mode"), "value": mode_lbl, "sub": mode_sub},
                {"id": "scope", "label": t("出口范围", "Exit Scope"), "value": state.exit_scope_value or t("全部节点", "All Nodes"), "sub": f"{len(state.nodes)}"},
                {"id": "strategy", "label": t("节点策略", "Node Strategy"), "value": strat_lbl, "sub": strat_sub},
                {"id": "exit", "label": t("当前出口", "Active Exit"), "value": state.selected_outbound if state.proxy_enabled else t("未开启", "Off"), "sub": t("前往代理管理", "Open Proxy")},
            ],
        },
    }


def _make_popover_button(gtk: Any, title: str, value: str, sub: str, popover_builder: Callable[[Any], None]) -> Any:
    btn = gtk.MenuButton()
    btn.add_css_class("flx-card")
    box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=2)
    hdr = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=4)
    hdr.append(gtk.Label(label=title, xalign=0.0, hexpand=True))
    hdr.append(gtk.Label(label="⌄"))
    box.append(hdr)
    box.append(gtk.Label(label=value, xalign=0.0))
    box.append(gtk.Label(label=sub, xalign=0.0))
    btn.set_child(box)
    pop = gtk.Popover()
    popover_builder(pop)
    btn.set_popover(pop)
    return btn


def build_gtk_home_view(
    gtk: Any,
    state: FlxDesktopState,
    on_open_add_universal: Callable[[], None],
    on_open_pair: Callable[[str], None],
    on_goto_proxy: Callable[[], None],
    on_goto_mesh: Callable[[], None],
) -> Any:
    """Build complete interactive GTK4 Home view (Scene 0/1/2/5 + Overview/Topology + Mesh)."""
    model = build_home_view_model(state)
    t = state.t
    root = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=14, hexpand=True)
    root.set_margin_top(18)
    root.set_margin_bottom(18)
    root.set_margin_start(22)
    root.set_margin_end(22)

    # Scene 0: Centered 2-card welcome
    if model["scene"] == "scene0":
        s0 = model["scene0"]
        wrap = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=14, vexpand=True)
        wrap.set_valign(gtk.Align.CENTER)
        wrap.append(gtk.Label(label=s0["title"], xalign=0.5))
        cards = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=12, homogeneous=True)

        p_card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        p_card.add_css_class("flx-card")
        p_card.append(gtk.Label(label=s0["proxy_title"], xalign=0.0))
        p_card.append(gtk.Label(label=s0["proxy_desc"], xalign=0.0, wrap=True))
        p_btn = gtk.Button(label=f"+ {s0['proxy_cta']}")
        p_btn.add_css_class("flx-cta")
        p_btn.connect("clicked", lambda _b: on_open_add_universal())
        p_card.append(p_btn)
        cards.append(p_card)

        m_card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        m_card.add_css_class("flx-card")
        m_card.append(gtk.Label(label=s0["mesh_title"], xalign=0.0))
        m_card.append(gtk.Label(label=s0["mesh_desc"], xalign=0.0, wrap=True))
        m_btns = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        m_add = gtk.Button(label=f"+ {s0['mesh_primary_cta']}")
        m_add.add_css_class("flx-cta")
        m_add.connect("clicked", lambda _b: on_open_pair("connect"))
        m_share = gtk.Button(label=f"↑ {s0['mesh_secondary_cta']}")
        m_share.add_css_class("flx-pill")
        m_share.connect("clicked", lambda _b: on_open_pair("share"))
        m_btns.append(m_add)
        m_btns.append(m_share)
        m_card.append(m_btns)
        cards.append(m_card)

        wrap.append(cards)
        wrap.append(gtk.Label(label=s0["bottom_caption"], xalign=0.5))
        root.append(wrap)
        return root

    # Top bar: [总览 | 拓扑] toggle + Takeover buttons (wired!)
    top = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=10)
    seg = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=2)
    seg.add_css_class("flx-track")
    for vid, vlbl in (("overview", t("总览", "Overview")), ("topology", t("拓扑", "Topology"))):
        vb = gtk.Button(label=vlbl)
        if state.home_view == vid:
            vb.add_css_class("flx-seg-active")
        vb.connect("clicked", lambda _b, v=vid: (setattr(state, "home_view", v), state.notify()))
        seg.append(vb)
    top.append(seg)
    top.append(gtk.Box(hexpand=True))
    sys_btn = gtk.Button(label=t("系统代理", "System Proxy"))
    tun_btn = gtk.Button(label=t("虚拟网卡", "Virtual NIC (/dev/net/tun)"))
    (tun_btn if state.takeover_mode == "tun" else sys_btn).add_css_class("flx-seg-active")
    sys_btn.connect("clicked", lambda _b: (state.set_takeover_mode("sysproxy"), state.show_toast(t("已切换为系统代理", "Switched to System Proxy"))))
    tun_btn.connect("clicked", lambda _b: (state.set_takeover_mode("tun"), state.show_toast(t("已切换为虚拟网卡", "Switched to Virtual NIC"))))
    top.append(sys_btn)
    top.append(tun_btn)
    root.append(top)

    # Scene 5 degraded TUN banner
    if model["degraded_tun"]["visible"]:
        deg = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        deg.add_css_class("flx-card")
        deg.append(gtk.Label(label=model["degraded_tun"]["message"], xalign=0.0, hexpand=True))
        fb = gtk.Button(label=model["degraded_tun"]["fallback_cta"])
        fb.connect("clicked", lambda _b: state.fallback_to_sysproxy())
        auth = gtk.Button(label=model["degraded_tun"]["authorize_cta"])
        auth.add_css_class("flx-cta")
        auth.connect("clicked", lambda _b: state.authorize_tun())
        deg.append(fb)
        deg.append(auth)
        root.append(deg)

    if state.home_view == "topology":
        canvas = gtk.DrawingArea()
        canvas.set_content_height(280)
        canvas.set_hexpand(True)
        canvas.add_css_class("flx-card")
        root.append(canvas)
        return root

    # Proxy Section (or Scene 2 empty card)
    if not state.has_nodes:
        empty_p = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        empty_p.add_css_class("flx-card")
        empty_p.append(gtk.Label(label=t("尚未添加订阅或节点", "No subscriptions or nodes yet"), xalign=0.0))
        add_btn = gtk.Button(label=f"+ {t('添加订阅或节点', 'Add Subscription or Node')}")
        add_btn.add_css_class("flx-cta")
        add_btn.connect("clicked", lambda _b: on_open_add_universal())
        empty_p.append(add_btn)
        root.append(empty_p)
    else:
        hero = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
        hero.add_css_class("flx-card")
        h_hdr = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=10)
        h_txt = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        h_txt.append(gtk.Label(label=model["hero"]["title"], xalign=0.0))
        h_txt.append(gtk.Label(label=model["hero"]["subtitle"], xalign=0.0))
        h_hdr.append(h_txt)
        sw = gtk.Switch(active=state.proxy_enabled)
        sw.connect("notify::active", lambda s, _p: (setattr(state, "proxy_enabled", bool(s.get_active())), state.notify()))
        h_hdr.append(sw)
        hero.append(h_hdr)

        cells_box = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8, homogeneous=True)
        cells = model["hero"]["cells"]

        def _build_mode_pop(pop: Any) -> None:
            bx = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
            for mid, mlbl in (("rule", t("规则", "Rule")), ("global", t("全局", "Global")), ("direct", t("直连", "Direct"))):
                b = gtk.Button(label=mlbl)
                b.connect("clicked", lambda _b, m=mid, p=pop: (p.popdown(), state.set_routing_mode(m)))
                bx.append(b)
            pop.set_child(bx)

        def _build_scope_pop(pop: Any) -> None:
            bx = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
            for dim, dlbl in (("all", t("全部节点", "All Nodes")), ("sub", t("订阅", "Subscriptions")), ("region", t("地区", "Region")), ("protocol", t("协议", "Protocol"))):
                b = gtk.Button(label=dlbl)
                b.connect("clicked", lambda _b, d=dim, l=dlbl, p=pop: (p.popdown(), setattr(state, "exit_scope_kind", d), setattr(state, "exit_scope_value", l), state.notify()))
                bx.append(b)
            pop.set_child(bx)

        def _build_strat_pop(pop: Any) -> None:
            bx = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
            for sid, slbl in (("fastest", t("速度优先", "Fastest")), ("failover", t("故障转移", "Failover")), ("random", t("随机均衡", "Load Balance"))):
                b = gtk.Button(label=slbl)
                b.connect("clicked", lambda _b, s=sid, p=pop: (p.popdown(), state.set_node_strategy(s)))
                bx.append(b)
            pop.set_child(bx)

        cells_box.append(_make_popover_button(gtk, cells[0]["label"], cells[0]["value"], cells[0]["sub"], _build_mode_pop))
        cells_box.append(_make_popover_button(gtk, cells[1]["label"], cells[1]["value"], cells[1]["sub"], _build_scope_pop))
        cells_box.append(_make_popover_button(gtk, cells[2]["label"], cells[2]["value"], cells[2]["sub"], _build_strat_pop))
        exit_btn = gtk.Button(label=f"{cells[3]['label']}: {cells[3]['value']} ›")
        exit_btn.add_css_class("flx-card")
        exit_btn.connect("clicked", lambda _b: on_goto_proxy())
        cells_box.append(exit_btn)
        hero.append(cells_box)
        root.append(hero)

    # Mesh Section (Scene 1 empty card or live LAN grid)
    if not state.has_peers:
        m_empty = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        m_empty.add_css_class("flx-card")
        m_empty.append(gtk.Label(label=t("连接你的所有设备", "Connect all your devices"), xalign=0.0))
        row_b = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        b1 = gtk.Button(label=f"+ {t('添加设备', 'Add Device')}")
        b1.add_css_class("flx-cta")
        b1.connect("clicked", lambda _b: on_open_pair("connect"))
        b2 = gtk.Button(label=f"↑ {t('分享链接', 'Share Link')}")
        b2.add_css_class("flx-pill")
        b2.connect("clicked", lambda _b: on_open_pair("share"))
        row_b.append(b1)
        row_b.append(b2)
        m_empty.append(row_b)
        root.append(m_empty)
    else:
        m_sec = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        m_sec.add_css_class("flx-card")
        m_hdr = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        m_hdr.append(gtk.Label(label=t("组网", "Mesh"), xalign=0.0, hexpand=True))
        go_m = gtk.Button(label=f"{t('管理组网', 'Manage Mesh')} ›")
        go_m.connect("clicked", lambda _b: on_goto_mesh())
        m_hdr.append(go_m)
        m_sec.append(m_hdr)
        lan_id, lan_name, lan_cidr = state.get_effective_target_lan()
        m_sec.append(gtk.Label(label=f"{lan_name} · {lan_cidr}", xalign=0.0))
        for peer in state.peers:
            prow = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
            prow.append(gtk.Label(label=peer.name, xalign=0.0, hexpand=True))
            ip = peer.lan_ips.get(lan_id, "100.64.1.2")
            ip_b = gtk.Button(label=ip)
            ip_b.add_css_class("flx-pill")
            ip_b.connect("clicked", lambda _b, addr=ip: state.show_toast(state.tf("已复制 IP：{0}", "Copied IP: {0}", addr)))
            prow.append(ip_b)
            m_sec.append(prow)
        root.append(m_sec)
    return root
