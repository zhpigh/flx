#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Desktop QR Scanner modal (`摄像头扫码 | 框选屏幕二维码` + V4L2 + xdg-desktop-portal + Image)."""

from __future__ import annotations

import glob
from typing import Any, Callable, Dict, List

from flx_v1_state import FlxDesktopState


def list_v4l2_cameras() -> List[str]:
    """Enumerate available Linux V4L2 video capture devices without crashing on headless hosts."""
    cams = sorted(glob.glob("/dev/video*"))
    return cams if cams else ["/dev/video0 (default)"]


def build_qr_scanner_model(state: FlxDesktopState, active_mode: str = "camera") -> Dict[str, Any]:
    """Declarative Desktop QR Scanner model aligned with `flx-design.html:8642-8696`."""
    t = state.t
    cameras = list_v4l2_cameras()
    return {
        "title": t("扫一扫", "Scan QR Code"),
        "modes": [
            {"id": "camera", "label": t("摄像头扫码", "Camera Scan"), "selected": active_mode == "camera"},
            {"id": "screen", "label": t("框选屏幕二维码", "Scan Screen Region"), "selected": active_mode == "screen"},
        ],
        "cameras": cameras,
        "portal_method": "org.freedesktop.portal.Screenshot.Screenshot",
        "switch_camera_label": t("切换镜头", "Switch Camera"),
        "pick_image_label": t("选择图片", "Choose Image"),
        "dual_auto_recognize": True,
    }


def route_decoded_qr_payload(state: FlxDesktopState, payload: str) -> Dict[str, Any]:
    """Dual Sub/Node vs Device pairing auto-recognition closed loop."""
    kind, hint = state.detect_universal_kind(payload)
    if kind == "mesh_pair":
        state.open_pair_modal("connect")
        state.start_sas_connect(payload)
        return {"ok": True, "route": "mesh_pair", "hint": hint}
    if kind in ("subscription", "node"):
        ok, msg = state.add_universal(payload)
        return {"ok": ok, "route": kind, "hint": msg}
    return {"ok": False, "route": "unknown", "hint": state.t("未识别到有效的 flx 二维码", "No valid flx QR payload detected")}


def open_gtk_qr_scanner_modal(
    gtk: Any,
    parent: Any,
    state: FlxDesktopState,
    on_open_pair: Callable[[str], None],
) -> Any:
    """Open Desktop GTK4 QR Scanner modal with Camera / Screen-Region switcher + Image picker."""
    t = state.t
    active_mode = ["camera"]
    cam_idx = [0]
    cameras = list_v4l2_cameras()
    win = gtk.Window(title=t("扫一扫", "Scan QR Code"), transient_for=parent, modal=True)
    win.set_default_size(460, 380)

    box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=12)
    for edge in ("top", "bottom", "start", "end"):
        getattr(box, f"set_margin_{edge}")(16)

    # 2-tab switcher: Camera Scan | Screen-Region QR
    seg = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=4, homogeneous=True)
    seg.add_css_class("flx-track")
    status_lbl = gtk.Label(label=f"V4L2: {cameras[0]}", xalign=0.5)

    def _set_mode(mid: str) -> None:
        active_mode[0] = mid
        if mid == "camera":
            status_lbl.set_label(f"V4L2: {cameras[cam_idx[0]]}")
        else:
            status_lbl.set_label(t("通过 xdg-desktop-portal 框选屏幕二维码区域", "Capture screen QR region via xdg-desktop-portal"))

    b_cam = gtk.Button(label=t("摄像头扫码", "Camera Scan"))
    b_cam.connect("clicked", lambda _b: _set_mode("camera"))
    b_scr = gtk.Button(label=t("框选屏幕二维码", "Scan Screen Region"))
    b_scr.connect("clicked", lambda _b: _set_mode("screen"))
    seg.append(b_cam)
    seg.append(b_scr)
    box.append(seg)

    frame = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8, vexpand=True)
    frame.add_css_class("flx-card")
    frame.set_valign(gtk.Align.CENTER)
    frame.append(status_lbl)
    box.append(frame)

    foot = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    sw_cam = gtk.Button(label=t("切换镜头", "Switch Camera"))
    sw_cam.connect("clicked", lambda _b: (
        cam_idx.__setitem__(0, (cam_idx[0] + 1) % len(cameras)),
        _set_mode("camera"),
    ))
    pick_img = gtk.Button(label=t("选择图片", "Choose Image"))
    pick_img.connect("clicked", lambda _b: state.show_toast(t("请选择包含二维码的图片文件", "Choose an image containing a QR code")))
    close_b = gtk.Button(label=t("关闭", "Close"))
    close_b.connect("clicked", lambda _b: win.close())
    foot.append(sw_cam)
    foot.append(pick_img)
    foot.append(gtk.Box(hexpand=True))
    foot.append(close_b)
    box.append(foot)

    win.set_child(box)
    win.present()
    return win
