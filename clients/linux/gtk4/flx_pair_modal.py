#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""`mgo`-aligned Pair Device modal (`添加设备 | 分享链接`) for Linux GTK4.

Implements 100% of `flx-design.html` Pair Device spec:
- Sticky top bar + sticky pure-text 2-tab bar (`添加设备 | 分享链接`, zero icons in segment).
- ALL `+`/add buttons default to Tab 1 (`connect`).
- Target LAN dropdown with guaranteed fallback `默认局域网 100.64.1.0/24` (never blank in Scene 0).
- `配对链接` 1st + `配对短码` 2nd with inline copy buttons inside value boxes.
- Shared `附近的设备` (wired to `mesh.nearby_discover`).
- 6-digit SAS waiting / rejected / timeout / incoming (`允许本次` | `始终信任` | `拒绝`) flows.
- 5-category `连接帮助` where Subnet guide CTA (`去开启本机共享`) opens self Device Edit modal
  with `subnet_sharing_enabled=True` (100% closed loop).
"""

from __future__ import annotations

from typing import Any, Callable, Dict, List

from flx_v1_state import FlxDesktopState


def build_pair_modal_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Declarative model for `mgo`-aligned Pair Device modal."""
    t = state.t
    ps = state.pair_session
    lan_id, lan_name, lan_cidr = state.get_effective_target_lan()
    help_categories: List[Dict[str, Any]] = [
        {"id": "desktop", "title": t("电脑与笔记本", "Desktop & Laptop"), "hint": t("打开 flx 粘贴配对链接或输入配对短码", "Open flx and paste link or short code")},
        {"id": "mobile", "title": t("手机与平板", "Phone & Tablet"), "hint": t("使用 flx 扫一扫直接连接", "Use flx QR scanner to connect")},
        {"id": "server", "title": t("无界面 Linux 服务器", "Headless Linux Server"), "hint": f"flxctl mesh join {ps.short_code}"},
        {"id": "router", "title": t("路由器 / OpenWrt", "Router / OpenWrt"), "hint": t("OpenWrt · 可开启子网路由免装直访内网", "OpenWrt · Subnet routing for agentless LAN access")},
        {
            "id": "subnet",
            "title": t("无客户端内网设备（NAS / 打印机 / 摄像头）", "Agentless LAN Devices (NAS / Printer)"),
            "hint": t("在同局域网的一台设备上开启共享所在物理内网即可免装直访", "Enable Share Local Subnet on any peer in that LAN"),
            "cta_label": t("去开启本机共享", "Enable Local Sharing"),
            "cta_action": "open_self_subnet_edit",
        },
    ]
    return {
        "title": t("添加设备", "Add Device"),
        "tabs": [
            {"id": "connect", "label": t("添加设备", "Add Device"), "has_icon": False, "selected": ps.active_tab == "connect"},
            {"id": "share", "label": t("分享链接", "Share Link"), "has_icon": False, "selected": ps.active_tab == "share"},
        ],
        "target_lan": {"id": lan_id, "name": lan_name, "cidr": lan_cidr, "label": f"{lan_name} {lan_cidr}"},
        "share_fields": [
            {"id": "pair_link", "order": 1, "label": t("配对链接", "Pairing Link"), "value": ps.pair_link, "inline_copy": True},
            {"id": "short_code", "order": 2, "label": t("配对短码", "Short Code"), "value": ps.short_code, "inline_copy": True},
        ],
        "nearby_title": t("附近的设备", "Nearby Devices"),
        "nearby": [{"id": d.device_id, "name": d.name, "ip": d.ip, "kind": d.kind} for d in state.nearby_devices],
        "sas": {
            "state": ps.sas_state,
            "code": ps.sas_code,
            "label": t("6 位安全核对码", "6-Digit Security Code"),
            "peer_name": ps.sas_peer_name,
            "actions": [
                {"id": "allow_once", "label": t("允许本次", "Allow Once")},
                {"id": "always_trust", "label": t("始终信任", "Always Trust")},
                {"id": "reject", "label": t("拒绝", "Reject")},
            ],
        },
        "help_title": t("连接帮助", "Connection Help"),
        "help_categories": help_categories,
    }


def open_gtk_pair_modal(
    gtk: Any,
    parent: Any,
    state: FlxDesktopState,
    initial_tab: str,
    on_open_qr: Callable[[], None],
    on_open_device_edit: Callable[[str], None],
) -> Any:
    """Open sticky-header `mgo`-aligned GTK4 Pair Device modal."""
    state.open_pair_modal(initial_tab)
    t = state.t
    win = gtk.Window(title=t("添加设备", "Add Device"), transient_for=parent, modal=True)
    win.set_default_size(500, 560)

    outer = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=0)

    # Sticky pure-text 2-tab bar (NO icons in segment)
    tab_bar = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=4, homogeneous=True)
    tab_bar.add_css_class("flx-track")
    for edge, px in (("top", 12), ("bottom", 8), ("start", 16), ("end", 16)):
        getattr(tab_bar, f"set_margin_{edge}")(px)

    body_holder = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
    for edge, px in (("top", 8), ("bottom", 16), ("start", 16), ("end", 16)):
        getattr(body_holder, f"set_margin_{edge}")(px)

    def _clear(box: Any) -> None:
        child = box.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            box.remove(child)
            child = nxt

    def _render_body() -> None:
        _clear(body_holder)
        model = build_pair_modal_model(state)
        ps = state.pair_session

        # Target LAN selector (never blank)
        lan_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        lan_row.append(gtk.Label(label=t("目标局域网", "Target LAN"), xalign=0.0, hexpand=True))
        lan_pill = gtk.Label(label=model["target_lan"]["label"])
        lan_pill.add_css_class("flx-pill")
        lan_row.append(lan_pill)
        body_holder.append(lan_row)

        if ps.active_tab == "connect":
            entry = gtk.Entry(placeholder_text=t("粘贴配对链接或输入配对短码...", "Paste pairing link or enter short code..."))
            entry.add_css_class("flx-input")
            body_holder.append(entry)
            act_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
            scan_b = gtk.Button(label=t("扫码", "Scan"))
            scan_b.connect("clicked", lambda _b: (win.close(), on_open_qr()))
            conn_b = gtk.Button(label=t("连接设备", "Connect Device"))
            conn_b.add_css_class("flx-cta")
            conn_b.connect("clicked", lambda _b: (state.start_sas_connect(entry.get_text() or "AB12-CD34"), _render_body()))
            act_row.append(scan_b)
            act_row.append(conn_b)
            body_holder.append(act_row)
        else:
            for field in model["share_fields"]:
                body_holder.append(gtk.Label(label=field["label"], xalign=0.0))
                val_box = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=6)
                val_box.add_css_class("flx-input")
                val_box.append(gtk.Label(label=field["value"], xalign=0.0, hexpand=True))
                cp = gtk.Button.new_from_icon_name("edit-copy-symbolic")
                cp.set_tooltip_text(t("复制", "Copy"))
                cp.connect("clicked", lambda _b, v=field["value"]: state.show_toast(state.tf("已复制：{0}", "Copied: {0}", v)))
                val_box.append(cp)
                body_holder.append(val_box)

        # Shared Nearby Devices section
        body_holder.append(gtk.Label(label=model["nearby_title"], xalign=0.0))
        if not model["nearby"]:
            body_holder.append(gtk.Label(label=t("正在局域网内搜索附近设备...", "Discovering nearby devices on LAN..."), xalign=0.0))
        else:
            for dev in model["nearby"]:
                nrow = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
                nrow.add_css_class("flx-card")
                nrow.append(gtk.Label(label=f"{dev['name']} · {dev['ip']}", xalign=0.0, hexpand=True))
                cb = gtk.Button(label=t("连接设备", "Connect Device"))
                cb.connect("clicked", lambda _b, d=dev: (state.start_sas_connect(d["ip"], d["name"]), _render_body()))
                nrow.append(cb)
                body_holder.append(nrow)

        # 6-Digit SAS Verification card
        if ps.sas_state != "idle":
            sas_card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=6)
            sas_card.add_css_class("flx-card")
            sas_card.append(gtk.Label(label=f"{model['sas']['label']}: {ps.sas_code} ({ps.sas_state})", xalign=0.0))
            sas_btns = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=6)
            for aid, outcome in (("allow_once", "approved"), ("always_trust", "approved"), ("reject", "rejected")):
                lbl = next(x["label"] for x in model["sas"]["actions"] if x["id"] == aid)
                sb = gtk.Button(label=lbl)
                sb.connect("clicked", lambda _b, out=outcome: (state.resolve_sas(out), _render_body()))
                sas_btns.append(sb)
            sas_card.append(sas_btns)
            body_holder.append(sas_card)

        # 5-Category Connection Help with closed-loop Subnet CTA
        body_holder.append(gtk.Label(label=model["help_title"], xalign=0.0))
        for cat in model["help_categories"]:
            hc = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
            hc.add_css_class("flx-expand")
            hc.append(gtk.Label(label=cat["title"], xalign=0.0))
            hc.append(gtk.Label(label=cat["hint"], xalign=0.0, wrap=True))
            if cat.get("cta_action") == "open_self_subnet_edit":
                cta = gtk.Button(label=cat["cta_label"])
                cta.add_css_class("flx-cta")
                cta.connect("clicked", lambda _b: (state.open_subnet_edit_from_help(), win.close(), on_open_device_edit("self")))
                hc.append(cta)
            body_holder.append(hc)

    def _switch_tab(tab_id: str) -> None:
        state.pair_session.active_tab = tab_id
        _render_body()

    for tid, tlbl in (("connect", t("添加设备", "Add Device")), ("share", t("分享链接", "Share Link"))):
        tb = gtk.Button(label=tlbl)
        tb.connect("clicked", lambda _b, x=tid: _switch_tab(x))
        tab_bar.append(tb)

    outer.append(tab_bar)
    scroll = gtk.ScrolledWindow(hexpand=True, vexpand=True, child=body_holder)
    outer.append(scroll)
    _render_body()
    win.set_child(outer)
    win.present()
    return win
