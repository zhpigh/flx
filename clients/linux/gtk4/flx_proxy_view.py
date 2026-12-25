#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Proxy view (Nodes & Subscriptions, Add Universal, Rules, Rule DB, Groups) for Linux GTK4."""

from __future__ import annotations

from typing import Any, Callable, Dict, List

from flx_v1_state import FlxDesktopState
from flx_wave18_models import filter_and_sort_nodes


def build_proxy_view_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Declarative Proxy view model covering Nodes, Subscriptions, Rules, Fallback & Rule DB."""
    t = state.t
    visible_nodes = filter_and_sort_nodes(
        state.nodes,
        filter_scope=state.node_filter_scope,
        filter_value=state.node_filter_value or None,
        query=state.node_search or None,
        sort_mode=state.node_sort_mode,
    )
    rg = state.active_rule_group()
    rules = [
        r for r in rg.rules
        if state.rule_action_filter == "all" or r.action == state.rule_action_filter
    ]
    return {
        "subtab": state.proxy_subtab,
        "tabs": [
            {"id": "nodes", "label": t("节点", "Nodes")},
            {"id": "rules", "label": t("规则", "Rules")},
        ],
        "nodes_count": len(visible_nodes),
        "subscriptions": [
            {
                "id": s.sub_id,
                "name": s.name,
                "node_badge": state.tf("{0} 节点", "{0} nodes", len(s.node_names)),
                "usage_pct": min(1.0, s.used_gb / max(1.0, s.total_gb)),
                "sync_error": s.sync_error,
                "fetch_via": s.fetch_via,
                "user_agent": s.user_agent,
                "expanded": s.expanded,
            }
            for s in state.subscriptions
        ],
        "rules": {
            "active_group": {"id": rg.group_id, "name": rg.name, "kind": rg.kind},
            "groups": [{"id": g.group_id, "name": g.name, "kind": g.kind} for g in state.rule_groups],
            "items": [
                {
                    "id": r.rule_id,
                    "name": r.name,
                    "addresses": list(r.addresses),
                    "apps": list(r.apps),
                    "action": r.action,
                    "enabled": r.enabled,
                }
                for r in rules
            ],
            "fallback": {
                "label": t("兜底规则", "Fallback Rule"),
                "action": state.fallback_action,
                "exit_target": state.fallback_exit,
                "strategy": state.fallback_strategy,
            },
            "rule_db": {
                "geo_version": state.rule_db.geo_version,
                "geo_auto_update": state.rule_db.geo_auto_update,
                "geo_source_url": state.rule_db.geo_source_url,
                "remote_count": len(state.rule_db.remote_rulesets),
            },
            "address_groups": dict(state.address_groups),
            "app_groups": dict(state.app_groups),
        },
    }


def open_gtk_add_universal_modal(
    gtk: Any,
    parent: Any,
    state: FlxDesktopState,
    on_open_qr: Callable[[], None],
) -> Any:
    """Open `addUniversal` modal with live auto-detect + Paste/Image/Scan + closed-loop submit."""
    t = state.t
    win = gtk.Window(title=t("添加订阅或节点", "Add Subscription or Node"), transient_for=parent, modal=True)
    win.set_default_size(480, 340)
    box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
    for edge in ("top", "bottom", "start", "end"):
        getattr(box, f"set_margin_{edge}")(16)

    entry = gtk.Entry(placeholder_text=t("粘贴订阅链接、节点 URI 或配对链接...", "Paste subscription URL, node URI, or pairing link..."))
    entry.add_css_class("flx-input")
    detect_lbl = gtk.Label(label="", xalign=0.0)
    detect_lbl.add_css_class("flx-success")

    def _on_changed(_e: Any) -> None:
        _, hint = state.detect_universal_kind(entry.get_text())
        detect_lbl.set_label(hint)

    entry.connect("changed", _on_changed)
    box.append(entry)
    box.append(detect_lbl)

    tools = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    for lbl, cb in (
        (t("粘贴", "Paste"), lambda _b: entry.set_text("https://sub.example.com/flx")),
        (t("图片", "Image"), lambda _b: state.show_toast(t("已选择二维码图片", "Selected QR image"))),
        (t("扫码", "Scan"), lambda _b: (win.close(), on_open_qr())),
    ):
        tb = gtk.Button(label=lbl)
        tb.add_css_class("flx-pill")
        tb.connect("clicked", cb)
        tools.append(tb)
    box.append(tools)

    foot = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    foot.set_halign(gtk.Align.END)
    cancel_b = gtk.Button(label=t("取消", "Cancel"))
    cancel_b.connect("clicked", lambda _b: win.close())
    ok_b = gtk.Button(label=t("添加", "Add"))
    ok_b.add_css_class("flx-cta")

    def _submit(_b: Any) -> None:
        ok, msg = state.add_universal(entry.get_text())
        state.show_toast(msg)
        if ok:
            win.close()

    ok_b.connect("clicked", _submit)
    foot.append(cancel_b)
    foot.append(ok_b)
    box.append(foot)
    win.set_child(box)
    win.present()
    return win


def build_gtk_proxy_view(
    gtk: Any,
    parent: Any,
    state: FlxDesktopState,
    on_open_qr: Callable[[], None],
) -> Any:
    """Build complete interactive GTK4 Proxy view (Nodes + Subscriptions + Rules + Rule DB)."""
    t = state.t
    model = build_proxy_view_model(state)
    root = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=12, hexpand=True)
    for edge, px in (("top", 18), ("bottom", 18), ("start", 22), ("end", 22)):
        getattr(root, f"set_margin_{edge}")(px)

    # Top bar: [节点 | 规则] + [ + ] + [测速 | 刷新 | ⋯]
    top = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    seg = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=2)
    seg.add_css_class("flx-track")
    for tab in model["tabs"]:
        tb = gtk.Button(label=tab["label"])
        if state.proxy_subtab == tab["id"]:
            tb.add_css_class("flx-seg-active")
        tb.connect("clicked", lambda _b, tid=tab["id"]: (setattr(state, "proxy_subtab", tid), state.notify()))
        seg.append(tb)
    top.append(seg)
    top.append(gtk.Box(hexpand=True))

    add_b = gtk.Button(label="+")
    add_b.add_css_class("flx-cta")
    add_b.set_tooltip_text(t("添加订阅或节点", "Add Subscription or Node"))
    add_b.connect("clicked", lambda _b: open_gtk_add_universal_modal(gtk, parent, state, on_open_qr))
    top.append(add_b)

    for lbl, tip, msg in (
        (t("测速", "Test"), t("全部测速", "Test All"), t("已完成延迟测速", "Latency test complete")),
        ("↻", t("刷新", "Refresh"), t("已刷新订阅", "Subscriptions refreshed")),
        ("⋯", t("更多", "More"), t("节点操作菜单", "Node actions")),
    ):
        b = gtk.Button(label=lbl)
        b.set_tooltip_text(tip)
        b.connect("clicked", lambda _b, m=msg: state.show_toast(m))
        top.append(b)
    root.append(top)

    if state.proxy_subtab == "nodes":
        # Unified 3-segment search bar: [全部订阅 ▾ | 搜索订阅或节点... | 默认排序 ▾]
        sbar = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=6)
        sbar.add_css_class("flx-input")
        flt_btn = gtk.MenuButton(label=f"{t('全部订阅', 'All Subscriptions')} ▾")
        flt_pop = gtk.Popover()
        flt_box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
        for sc, lbl in (("all", t("全部订阅", "All Subscriptions")), ("reachable", t("仅可用节点", "Reachable Only")), ("region", t("按地区筛选", "By Region")), ("protocol", t("按协议筛选", "By Protocol"))):
            fb = gtk.Button(label=lbl)
            fb.connect("clicked", lambda _b, s=sc, p=flt_pop: (p.popdown(), setattr(state, "node_filter_scope", s), state.notify()))
            flt_box.append(fb)
        flt_pop.set_child(flt_box)
        flt_btn.set_popover(flt_pop)

        search = gtk.Entry(text=state.node_search, hexpand=True, placeholder_text=t("搜索订阅或节点...", "Search subscriptions or nodes..."))
        search.connect("changed", lambda e: (setattr(state, "node_search", e.get_text()), state.notify()))

        sort_btn = gtk.MenuButton(label=f"{t('默认排序', 'Default Order')} ▾")
        sort_pop = gtk.Popover()
        sort_box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
        for sm, lbl in (("default", t("默认排序", "Default Order")), ("latency", t("按延迟排序", "By Latency")), ("name", t("按名称排序", "By Name")), ("region", t("按地区排序", "By Region"))):
            sb = gtk.Button(label=lbl)
            sb.connect("clicked", lambda _b, s=sm, p=sort_pop: (p.popdown(), setattr(state, "node_sort_mode", s), state.notify()))
            sort_box.append(sb)
        sort_pop.set_child(sort_box)
        sort_btn.set_popover(sort_pop)

        sbar.append(flt_btn)
        sbar.append(search)
        sbar.append(sort_btn)
        root.append(sbar)

        for sub in model["subscriptions"]:
            card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=6)
            card.add_css_class("flx-card")
            hdr = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=6)
            hdr.append(gtk.Label(label="⌄" if sub["expanded"] else "›"))
            hdr.append(gtk.Label(label=sub["name"], xalign=0.0))
            badge = gtk.Label(label=sub["node_badge"])
            badge.add_css_class("flx-pill")
            hdr.append(badge)
            hdr.append(gtk.Box(hexpand=True))
            if sub["sync_error"]:
                retry = gtk.Button(label=t("重试", "Retry"))
                retry.connect("clicked", lambda _b: state.show_toast(t("正在重试同步...", "Retrying sync...")))
                hdr.append(retry)
            card.append(hdr)
            root.append(card)
        return root

    # Rules Subtab
    r_model = model["rules"]
    r_bar = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    grp_btn = gtk.MenuButton(label=f"{r_model['active_group']['name']} ▾")
    grp_pop = gtk.Popover()
    grp_bx = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
    for g in r_model["groups"]:
        gb = gtk.Button(label=g["name"])
        gb.connect("clicked", lambda _b, gid=g["id"], p=grp_pop: (p.popdown(), setattr(state, "active_rule_group_id", gid), state.notify()))
        grp_bx.append(gb)
    new_g = gtk.Button(label=f"+ {t('新建规则组', 'New Rule Group')}")
    new_g.connect("clicked", lambda _b, p=grp_pop: (p.popdown(), state.create_rule_group(t("自定义规则组", "Custom Group"), state.active_rule_group_id)))
    grp_bx.append(new_g)
    grp_pop.set_child(grp_bx)
    grp_btn.set_popover(grp_pop)
    r_bar.append(grp_btn)

    probe = gtk.Entry(hexpand=True, placeholder_text=t("输入域名或 URL 探测命中规则...", "Probe domain or URL..."))
    probe.add_css_class("flx-input")
    probe_btn = gtk.Button(label=t("探测", "Probe"))
    probe_btn.connect("clicked", lambda _b: state.show_toast(state.tf("命中规则 · {0}", "Matched rule · {0}", probe.get_text() or "direct")))
    r_bar.append(probe)
    r_bar.append(probe_btn)
    root.append(r_bar)

    for rule in r_model["items"]:
        row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        row.add_css_class("flx-card")
        row.append(gtk.Label(label=rule["name"], xalign=0.0, hexpand=True))
        act_btn = gtk.MenuButton(label=f"{rule['action']} ▾")
        act_pop = gtk.Popover()
        act_bx = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
        for act_id, act_lbl in (("proxy", t("代理", "Proxy")), ("direct", t("直连", "Direct")), ("reject", t("阻断", "Reject"))):
            ab = gtk.Button(label=act_lbl)
            ab.connect("clicked", lambda _b, rid=rule["id"], a=act_id, p=act_pop: (p.popdown(), _set_rule_action(state, rid, a)))
            act_bx.append(ab)
        act_pop.set_child(act_bx)
        act_btn.set_popover(act_pop)
        row.append(act_btn)
        root.append(row)

    # Pinned Fallback + Rule DB Footer
    fb_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    fb_row.add_css_class("flx-card")
    fb_row.append(gtk.Label(label=f"{r_model['fallback']['label']} ({r_model['fallback']['action']})", xalign=0.0, hexpand=True))
    db_btn = gtk.Button(label=f"GeoSite/GeoIP {r_model['rule_db']['geo_version']} ›")
    db_btn.connect("clicked", lambda _b: state.show_toast(t("内置规则库已是最新", "Rule DB is up to date")))
    fb_row.append(db_btn)
    root.append(fb_row)
    return root


def _set_rule_action(state: FlxDesktopState, rule_id: str, action: str) -> None:
    for r in state.active_rule_group().rules:
        if r.rule_id == rule_id:
            r.action = action
            state.record_audit("rules.action", f"{rule_id}={action}")
            state.notify()
            return
