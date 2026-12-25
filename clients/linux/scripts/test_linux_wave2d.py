#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Comprehensive Wave 2D Linux GTK4 V1 design parity & closed-loop test suite (LNX-01..21)."""

from __future__ import annotations

import pathlib
import sys
import tempfile

LINUX_DIR = pathlib.Path(__file__).resolve().parents[1]
REPO_ROOT = LINUX_DIR.parent.parent
sys.path.insert(0, str(LINUX_DIR / "gtk4"))

from flx_feedback_modal import build_feedback_view_model
from flx_home_view import build_home_view_model
from flx_i18n_packs import configure_for_tests, fetch_pack_sync
from flx_i18n_ui import build_language_selector_model, is_rtl, translate
from flx_mesh_view import build_mesh_view_model
from flx_pair_modal import build_pair_modal_model
from flx_panel import NAV_ICON_NAMES, build_gtk_css
from flx_proxy_view import build_proxy_view_model
from flx_qr_modal import build_qr_scanner_model, route_decoded_qr_payload
from flx_settings_view import build_settings_view_model
from flx_toast import build_toast_spec
from flx_tray import build_tray_popover_model
from flx_v1_state import FlxDesktopState
from flx_wave18_models import NODE_STRATEGIES, UI_ROUTING_MODES, normalize_foreground_mode


def require(cond: bool, msg: str) -> None:
    if not cond:
        raise SystemExit(f"FAIL [Linux Wave2D]: {msg}")


def run_all() -> None:
    # 1. 3 modes & 3 strategies (LNX-03)
    require(UI_ROUTING_MODES == ("rule", "global", "direct"), "UI_ROUTING_MODES must be 3-way (rule/global/direct)")
    require(normalize_foreground_mode("direct") == "direct", "direct mode must be preserved")
    require(NODE_STRATEGIES == ("fastest", "failover", "random"), "NODE_STRATEGIES must be 3-way")

    # 2. Scene 0 welcome + Tray Scene 0 parity (LNX-02, LNX-04)
    st = FlxDesktopState(locale="zh-CN")
    require(st.scene_mode == "scene0", "Fresh state must start in Scene 0")
    hm0 = build_home_view_model(st)
    require(hm0["scene0"]["title"] == "开始使用 flx", "Scene 0 title mismatch")
    require(hm0["scene0"]["mesh_primary_cta"] == "添加设备", "Scene 0 Mesh primary CTA mismatch")
    require(hm0["scene0"]["mesh_secondary_cta"] == "分享链接", "Scene 0 Mesh secondary CTA mismatch")
    require(hm0["scene0"]["bottom_caption"] == "完成任意一项配置后，首页将自动切换为实时网络总览", "Scene 0 caption mismatch")

    tray0 = build_tray_popover_model(st)
    require(tray0["proxy_card"]["empty"] and tray0["proxy_card"]["empty_cta"]["style"] == "primary", "Tray Scene 0 Proxy CTA must be primary")
    require(tray0["mesh_card"]["empty"] and tray0["mesh_card"]["empty_cta"]["style"] == "primary", "Tray Scene 0 Mesh CTA must be primary")
    require(tray0["mesh_card"]["empty_subtitle"] == "尚未连接其他设备", "Tray Mesh empty subtitle must use canonical copy")
    require(tray0["proxy_card"]["empty_cta"]["opens_in_main_window"], "Tray +Add must open full unclipped modal in main window")

    # 3. Closed-loop Add Universal: Scene 0 -> Scene 1 + proxy enabled + audit entry (LNX-06)
    kind, hint = st.detect_universal_kind("https://sub.example.com/flx")
    require(kind == "subscription" and "订阅" in hint, "addUniversal subscription auto-detect failed")
    ok, _ = st.add_universal("https://sub.example.com/flx", "Main Sub")
    require(ok and st.scene_mode == "scene1" and st.proxy_enabled, "addUniversal must transition Scene 0 -> Scene 1 & enable proxy")
    require(len(st.audit_log) >= 1 and st.audit_log[0].action == "sub.fetch", "addUniversal must append audit log")

    # 4. Pair Device mgo alignment + Tab 1 default + SAS -> Active + Subnet CTA -> Device Edit (LNX-10, LNX-11)
    ps = st.open_pair_modal()
    require(ps.active_tab == "connect", "Pair modal MUST default to Tab 1 (connect / 添加设备)")
    pm = build_pair_modal_model(st)
    require(pm["tabs"][0]["label"] == "添加设备" and not pm["tabs"][0]["has_icon"], "Tab 1 must be pure-text 添加设备")
    require(pm["tabs"][1]["label"] == "分享链接" and not pm["tabs"][1]["has_icon"], "Tab 2 must be pure-text 分享链接")
    require(pm["share_fields"][0]["id"] == "pair_link" and pm["share_fields"][0]["inline_copy"], "配对链接 must be 1st with inline copy")
    require(pm["share_fields"][1]["id"] == "short_code" and pm["share_fields"][1]["label"] == "配对短码", "配对短码 must be 2nd")
    require("100.64.1.0/24" in pm["target_lan"]["label"], "Target LAN fallback must never be blank")
    require(len(pm["help_categories"]) == 5, "Connection Help must have 5 categories")
    require(pm["help_categories"][4]["cta_label"] == "去开启本机共享", "Subnet help CTA label mismatch")

    # Closed loop: Subnet Help CTA -> self Device Edit with subnet enabled
    self_cfg = st.open_subnet_edit_from_help()
    require(self_cfg.subnet_sharing_enabled and st.editing_device_id == "self", "Subnet CTA closed loop failed")

    # 6-digit SAS connect -> approve -> transitions Scene 1 -> Active
    st.start_sas_connect("AB12-CD34", "Linux-Workstation")
    require(st.pair_session.sas_state == "waiting" and len(st.pair_session.sas_code.replace(" ", "")) == 6, "6-digit SAS waiting failed")
    st.resolve_sas("approved")
    require(st.scene_mode == "active" and len(st.peers) == 1, "SAS approve must add peer and enter active scene")

    # Delete peer must require confirmation
    pid = st.peers[0].peer_id
    require(not st.delete_peer(pid, confirmed=False), "Unconfirmed peer delete must be blocked")
    require(st.delete_peer(pid, confirmed=True) and len(st.peers) == 0, "Confirmed peer delete failed")

    # 5. Scene 5 degraded TUN banner + fallback/authorize + Rules + QR + Settings + Feedback (LNX-03,05,07,08,12-15)
    st.takeover_mode = "tun"
    st.tun_permission_granted = False
    require(build_home_view_model(st)["degraded_tun"]["visible"], "Scene 5 degraded TUN banner must show")
    st.fallback_to_sysproxy()
    require(st.takeover_mode == "sysproxy" and not st.degraded_tun, "TUN fallback to sysproxy failed")
    st.authorize_tun()
    require(st.takeover_mode == "tun" and st.tun_permission_granted, "TUN one-click authorize failed")

    st.create_rule_group("Work Rules", "default")
    pr_m = build_proxy_view_model(st)
    require(len(pr_m["rules"]["groups"]) == 2 and pr_m["rules"]["fallback"]["action"] == "proxy", "Rule group CRUD / fallback failed")
    qr_m = build_qr_scanner_model(st)
    require(len(qr_m["modes"]) == 2 and qr_m["dual_auto_recognize"], "Desktop QR scanner modes mismatch")
    res_qr = route_decoded_qr_payload(st, "flx://pair?k=test&t=12345678")
    require(res_qr["ok"] and res_qr["route"] == "mesh_pair", "Dual QR device auto-route failed")

    sm = build_settings_view_model(st)
    require(len(sm["tabs"]) == 6 and len(sm["general"]["language"]["options"]) == 30, "Settings 6 tabs + 30 langs mismatch")
    require(len(sm["general"]["startup"]) == 4, "Desktop General must expose all 4 startup/tray controls")
    require(len(build_mesh_view_model(st)["devices"]) >= 1, "Mesh view must list self device")
    st.feedback_draft.text = "Works smoothly"
    require(build_feedback_view_model(st)["redaction_verified"], "Feedback redaction must verify clean")

    # 6. Logo-free Toast + 30-lang dynamic pack + RTL CSS + Sidebar vector icons + Zero stubs (LNX-01,16,17,18,20,21)
    t1 = build_toast_spec("Copied IP")
    t2 = build_toast_spec("Line one\nLine two detail message")
    require(not t1.has_logo and t1.border_radius_px == 999, "Single-line toast must be logo-free capsule (999px)")
    require(not t2.has_logo and t2.border_radius_px == 14, "Multi-line toast must be logo-free 14px rounded rect")

    with tempfile.TemporaryDirectory(prefix="flx-lnx-w2d-") as tmp:
        packs_dir = REPO_ROOT / "design/i18n/packs"
        configure_for_tests(pathlib.Path(tmp), [packs_dir.as_uri()])
        require(fetch_pack_sync("ja") and fetch_pack_sync("ar"), "Dynamic ja/ar packs must load")
        require(translate("添加设备", "Add Device", "ja") == "デバイスを追加", "Dynamic ja translation mismatch")
        require(is_rtl("ar") and not is_rtl("ja"), "RTL detection mismatch")
        require(build_language_selector_model("ar", "ar")["is_rtl"], "Language selector RTL flag mismatch")
        configure_for_tests()

    css = build_gtk_css("dark")
    require(".flx-sidebar:dir(rtl)" in css and ".flx-toast-capsule" in css and ".flx-toast-multiline" in css, "RTL & Toast CSS missing")
    require(len(NAV_ICON_NAMES) >= 6, "Sidebar vector icons missing")

    panel_src = (LINUX_DIR / "gtk4/flx_panel.py").read_text(encoding="utf-8")
    require("Proxy · Nodes, Subs & Rules" not in panel_src, "Stale Gtk.Label stub still present in flx_panel.py")
    for dep in ("尚未配对其他设备", "配对新设备", "短配对码", "去配对", "扫码配对"):
        for pyf in sorted((LINUX_DIR / "gtk4").glob("*.py")):
            require(dep not in pyf.read_text(encoding="utf-8"), f"Deprecated term {dep!r} in {pyf.name}")

    print("PASS Linux Wave 2D full V1 parity & closed-loop test suite (LNX-01..21 verified)")


if __name__ == "__main__":
    run_all()
