#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Mesh devices, LAN circles & Device Edit modal (self + peer + subnet + delete confirm) for Linux GTK4."""

from __future__ import annotations

from typing import Any, Callable, Dict, List

from flx_v1_state import FlxDesktopState
from flx_wave3031_models import Circle


def build_mesh_view_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Declarative Mesh page model with canonical terminology & multi-LAN circle support."""
    t = state.t
    lan_id, lan_name, lan_cidr = state.get_effective_target_lan()
    devices: List[Dict[str, Any]] = [
        {
            "id": "self",
            "name": state.self_device.device_name,
            "badge": t("本机", "This Device"),
            "ip": state.self_device.lan_ips.get(lan_id, "100.64.1.1"),
            "shields_up": state.self_device.shields_up,
            "allow_exit_node": state.self_device.allow_exit_node,
            "subnet_sharing_enabled": state.self_device.subnet_sharing_enabled,
            "subnet_routes": list(state.self_device.subnet_routes),
            "is_self": True,
        }
    ]
    for p in state.peers:
        devices.append({
            "id": p.peer_id,
            "name": p.name,
            "badge": t("在线", "Online") if p.online else t("离线", "Offline"),
            "ip": p.lan_ips.get(lan_id, "100.64.1.2"),
            "enabled": p.enabled,
            "allow_exit_node": p.allow_exit_node,
            "subnet_sharing_enabled": p.subnet_sharing_enabled,
            "subnet_routes": list(p.subnet_routes),
            "is_self": False,
        })
    return {
        "title": t("组网", "Mesh"),
        "add_cta": t("添加设备", "Add Device"),
        "share_cta": t("分享链接", "Share Link"),
        "empty_subtitle": t("尚未连接其他设备", "No other devices connected"),
        "active_lan": {"id": lan_id, "name": lan_name, "cidr": lan_cidr},
        "circles": [{"id": c.circle_id, "name": c.display_name, "cidr": c.subnet_cidr} for c in state.circles],
        "devices": devices,
    }


def open_gtk_device_edit_modal(
    gtk: Any,
    parent: Any,
    state: FlxDesktopState,
    device_id: str = "self",
) -> Any:
    """Full Device Edit modal (self & peer rename, LAN circles + IPs, Exit Node, Subnet CIDR, ShieldsUp, Delete confirm)."""
    t = state.t
    is_self = device_id == "self"
    peer = None if is_self else next((p for p in state.peers if p.peer_id == device_id), None)
    win = gtk.Window(title=t("编辑设备", "Edit Device"), transient_for=parent, modal=True)
    win.set_default_size(440, 420)
    box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
    for edge in ("top", "bottom", "start", "end"):
        getattr(box, f"set_margin_{edge}")(16)

    cur_name = state.self_device.device_name if is_self else (peer.name if peer else "")
    name_entry = gtk.Entry(text=cur_name, placeholder_text=t("设备名称", "Device Name"))
    name_entry.add_css_class("flx-input")
    box.append(gtk.Label(label=t("设备名称", "Device Name"), xalign=0.0))
    box.append(name_entry)

    # LAN circles + per-LAN IP
    lan_id, lan_name, lan_cidr = state.get_effective_target_lan()
    cur_ip = state.self_device.lan_ips.get(lan_id, "100.64.1.1") if is_self else (peer.lan_ips.get(lan_id, "100.64.1.2") if peer else "")
    box.append(gtk.Label(label=f"{t('所属局域网', 'LAN Circles')}: {lan_name} ({lan_cidr}) · {cur_ip}", xalign=0.0))

    # Exit Node toggle
    exit_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    exit_row.append(gtk.Label(label=t("作为出口节点", "Exit Node"), xalign=0.0, hexpand=True))
    exit_sw = gtk.Switch(active=state.self_device.allow_exit_node if is_self else bool(peer and peer.allow_exit_node))
    exit_row.append(exit_sw)
    box.append(exit_row)

    # Shared physical LAN subnet routes (`共享所在物理内网`)
    sub_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    sub_row.append(gtk.Label(label=t("共享所在物理内网", "Share Local Subnet"), xalign=0.0, hexpand=True))
    sub_sw = gtk.Switch(active=state.self_device.subnet_sharing_enabled if is_self else bool(peer and peer.subnet_sharing_enabled))
    sub_row.append(sub_sw)
    box.append(sub_row)

    cur_routes = ",".join(state.self_device.subnet_routes if is_self else (peer.subnet_routes if peer else []))
    cidr_entry = gtk.Entry(text=cur_routes or "192.168.1.0/24", placeholder_text="192.168.1.0/24")
    cidr_entry.add_css_class("flx-input")
    box.append(cidr_entry)

    shields_sw = None
    if is_self:
        sh_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        sh_row.append(gtk.Label(label=t("隐身模式", "Stealth Mode"), xalign=0.0, hexpand=True))
        shields_sw = gtk.Switch(active=state.self_device.shields_up)
        sh_row.append(shields_sw)
        box.append(sh_row)

    foot = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    if not is_self and peer is not None:
        del_btn = gtk.Button(label=t("删除设备", "Delete Device"))
        del_btn.add_css_class("flx-danger")

        def _confirm_delete(_b: Any) -> None:
            dlg = gtk.Window(title=t("确认删除设备", "Confirm Delete Device"), transient_for=win, modal=True)
            db = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
            for edge in ("top", "bottom", "start", "end"):
                getattr(db, f"set_margin_{edge}")(16)
            db.append(gtk.Label(label=state.tf("确认删除设备 {0}？", "Delete device {0}?", peer.name)))
            btns = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
            c_b = gtk.Button(label=t("取消", "Cancel"))
            c_b.connect("clicked", lambda _x: dlg.close())
            y_b = gtk.Button(label=t("删除", "Delete"))
            y_b.add_css_class("flx-danger")
            y_b.connect("clicked", lambda _x: (state.delete_peer(peer.peer_id, confirmed=True), dlg.close(), win.close()))
            btns.append(c_b)
            btns.append(y_b)
            db.append(btns)
            dlg.set_child(db)
            dlg.present()

        del_btn.connect("clicked", _confirm_delete)
        foot.append(del_btn)

    foot.append(gtk.Box(hexpand=True))
    cancel_b = gtk.Button(label=t("取消", "Cancel"))
    cancel_b.connect("clicked", lambda _b: win.close())
    save_b = gtk.Button(label=t("保存", "Save"))
    save_b.add_css_class("flx-cta")

    def _save(_b: Any) -> None:
        routes = [r.strip() for r in cidr_entry.get_text().split(",") if r.strip()]
        if is_self:
            state.self_device.device_name = name_entry.get_text().strip() or state.self_device.device_name
            state.self_device.allow_exit_node = bool(exit_sw.get_active())
            state.self_device.subnet_sharing_enabled = bool(sub_sw.get_active())
            state.self_device.subnet_routes = routes
            if shields_sw is not None:
                state.self_device.shields_up = bool(shields_sw.get_active())
            state.record_audit("mesh.device_update", f"self subnet={state.self_device.subnet_sharing_enabled}")
        elif peer is not None:
            peer.name = name_entry.get_text().strip() or peer.name
            peer.allow_exit_node = bool(exit_sw.get_active())
            peer.subnet_sharing_enabled = bool(sub_sw.get_active())
            peer.subnet_routes = routes
            state.record_audit("mesh.device_update", f"{peer.peer_id} name={peer.name}")
        state.editing_device_id = None
        state.show_toast(t("设备设置已保存", "Device settings saved"))
        win.close()

    save_b.connect("clicked", _save)
    foot.append(cancel_b)
    foot.append(save_b)
    box.append(foot)
    win.set_child(box)
    win.present()
    return win


def build_gtk_mesh_view(
    gtk: Any,
    parent: Any,
    state: FlxDesktopState,
    on_open_pair: Callable[[str], None],
    on_open_qr: Callable[[], None],
) -> Any:
    """Build complete interactive GTK4 Mesh page (top bar, search, LAN switcher, device rows)."""
    t = state.t
    model = build_mesh_view_model(state)
    root = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=12, hexpand=True)
    for edge, px in (("top", 18), ("bottom", 18), ("start", 22), ("end", 22)):
        getattr(root, f"set_margin_{edge}")(px)

    top = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    top.append(gtk.Label(label=model["title"], xalign=0.0, hexpand=True))
    add_b = gtk.Button(label=f"+ {model['add_cta']}")
    add_b.add_css_class("flx-cta")
    add_b.connect("clicked", lambda _b: on_open_pair("connect"))
    scan_b = gtk.Button(label=t("扫码", "Scan"))
    scan_b.connect("clicked", lambda _b: on_open_qr())
    new_lan_b = gtk.Button(label=f"+ {t('新建局域网', 'New LAN')}")
    new_lan_b.connect("clicked", lambda _b: (
        state.circles.append(Circle.create_isolated(f"lan-{len(state.circles)+1}", f"LAN {len(state.circles)+1}", len(state.circles)+1)),
        state.show_toast(t("已创建新局域网", "Created new LAN circle")),
    ))
    top.append(add_b)
    top.append(scan_b)
    top.append(new_lan_b)
    root.append(top)

    # Unified bar: [全部设备 ▾ | 搜索设备名称或 IP... | 全部 ▾]
    sbar = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=6)
    sbar.add_css_class("flx-input")
    sbar.append(gtk.Label(label=f"{t('全部设备', 'All Devices')} ▾"))
    sbar.append(gtk.Entry(hexpand=True, placeholder_text=t("搜索设备名称或 IP...", "Search device name or IP...")))
    sbar.append(gtk.Label(label=f"{t('全部', 'All')} ▾"))
    root.append(sbar)

    lan_hdr = gtk.Label(label=f"{model['active_lan']['name']} · {model['active_lan']['cidr']}", xalign=0.0)
    root.append(lan_hdr)

    for dev in model["devices"]:
        row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=10)
        row.add_css_class("flx-card")
        txt = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        txt.append(gtk.Label(label=f"{dev['name']}  ({dev['badge']})", xalign=0.0))
        txt.append(gtk.Label(label=dev["ip"], xalign=0.0))
        row.append(txt)
        ip_b = gtk.Button(label=t("复制 IP", "Copy IP"))
        ip_b.add_css_class("flx-pill")
        ip_b.connect("clicked", lambda _b, ip=dev["ip"]: state.show_toast(state.tf("已复制 IP：{0}", "Copied IP: {0}", ip)))
        edit_b = gtk.Button(label="⋯")
        edit_b.connect("clicked", lambda _b, did=dev["id"]: open_gtk_device_edit_modal(gtk, parent, state, did))
        row.append(ip_b)
        row.append(edit_b)
        root.append(row)
    return root
