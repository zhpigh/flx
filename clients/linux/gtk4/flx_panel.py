#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Native Linux GTK4 panel & headless UDS RPC orchestrator for flx V1 (modular views)."""

from __future__ import annotations

import argparse
import json
import os
import sys
from typing import Any, Dict, List

from flx_feedback_modal import build_gtk_feedback_view
from flx_home_view import build_gtk_home_view
from flx_i18n_ui import apply_gtk_rtl, is_rtl, translate
from flx_mesh_view import build_gtk_mesh_view, open_gtk_device_edit_modal
from flx_pair_modal import open_gtk_pair_modal
from flx_proxy_view import build_gtk_proxy_view, open_gtk_add_universal_modal
from flx_qr_modal import open_gtk_qr_scanner_modal
from flx_rpc_client import FlxLinuxRpcClient
from flx_settings_view import build_gtk_settings_view
from flx_toast import FlxGtkToastOverlay
from flx_tray import build_gtk_tray_popover
from flx_v1_models import (
    DESKTOP_FOOTER_NAV, DESKTOP_PRIMARY_NAV, LINUX_SYSTEM_PERMISSIONS, THEME_LABELS_ZH,
    V1_RELEASE_SCOPE, V1_SETTINGS_TABS, YOUKUN_MOTION_DURATION_MS, YOUKUN_MOTION_THROTTLE_S,
    YoukunLinuxMotionController, build_home_summary_cells, build_sidebar_theme_switcher_model,
    build_tray_menu_model, next_theme_id, theme_tooltip,
)
from flx_v1_state import FlxDesktopState
from flx_wave18_models import AUTO_FASTEST_OUTBOUND, LinuxFirewallGuide, UI_ROUTING_MODES, normalize_foreground_mode
from flx_wave3031_models import (
    Circle, FEEDBACK_SCHEMA_VERSION, FeedbackPreview, OutboundGroup,
    build_feedback_preview, resolve_wave3031_copy, should_show_circle_switcher,
)
from flx_wave86_l1_models import L1Summary, format_latency_ms

THEME_IDS = ("system", "light", "dark")
BRAND_ICON_NAME = "dev.flx.linux.panel"
SYMBOLIC_ICON_NAME = "flx-symbolic"

NAV_ICON_NAMES: Dict[str, str] = {
    "home": "go-home-symbolic",
    "proxy": "network-workgroup-symbolic",
    "mesh": "network-wired-symbolic",
    "feedback": "mail-send-symbolic",
    "settings": "emblem-system-symbolic",
    "collapse": "sidebar-show-symbolic",
}

PALETTES: Dict[str, Dict[str, str]] = {
    "light": {
        "bgOuter": "#E2E2E2", "bgCanvas": "#ECECEC", "bgSidebar": "#F8F8F8", "bgSidebarActive": "#E9E9E9",
        "mobileChromeBg": "#FFFFFF", "systemBarBg": "#FFFFFF", "bgSubtle": "#F5F5F5", "bgExpand": "#F5F5F5",
        "bgElevated": "#FFFFFF", "bgRaised": "#E9E9E9", "bgInput": "rgba(0, 0, 0, 0.045)",
        "bgTrack": "rgba(0, 0, 0, 0.08)", "bgSegActive": "#FFFFFF", "borderHairline": "rgba(0, 0, 0, 0.115)",
        "borderHairline1x": "rgba(0, 0, 0, 0.058)", "borderStrong": "rgba(0, 0, 0, 0.19)",
        "borderStrong1x": "rgba(0, 0, 0, 0.098)", "textPrimary": "#111111", "textSecondary": "#474747",
        "textMuted": "#666666", "accent": "#111111", "accentContrast": "#FFFFFF",
        "statusSuccess": "#157A4B", "statusDanger": "#C92A2A", "statusAmber": "#A85400",
    },
    "dark": {
        "bgOuter": "#080808", "bgCanvas": "#0A0A0A", "bgSidebar": "#131313", "bgSidebarActive": "#222222",
        "mobileChromeBg": "#131313", "systemBarBg": "#131313", "bgSubtle": "#111111", "bgExpand": "#111111",
        "bgElevated": "#171717", "bgRaised": "#222222", "bgInput": "#121212", "bgTrack": "#131313",
        "bgSegActive": "#2C2C2C", "borderHairline": "rgba(255, 255, 255, 0.12)",
        "borderHairline1x": "rgba(255, 255, 255, 0.062)", "borderStrong": "rgba(255, 255, 255, 0.20)",
        "borderStrong1x": "rgba(255, 255, 255, 0.105)", "textPrimary": "#F5F5F5", "textSecondary": "#B2B2B2",
        "textMuted": "#8C8C8C", "accent": "#F5F5F5", "accentContrast": "#0B0B0B",
        "statusSuccess": "#3DD68C", "statusDanger": "#F56565", "statusAmber": "#F5B82E",
    },
}


def resolve_palette(theme_id: str, system_dark: bool = True) -> Dict[str, str]:
    if theme_id == "system":
        return PALETTES["dark" if system_dark else "light"]
    return PALETTES.get(theme_id, PALETTES["dark"])


def optical_border_alpha_scale(scale_factor: float) -> float:
    return 0.415 if scale_factor < 1.5 else 0.80


def build_gtk_css(theme_id: str, system_dark: bool = True, scale_factor: float = 2.0) -> str:
    p = resolve_palette(theme_id, system_dark=system_dark)
    is_1x = scale_factor < 1.5
    bw = "1px" if is_1x else "0.5px"
    hb = p["borderHairline1x"] if is_1x else p["borderHairline"]
    sb = p["borderStrong1x"] if is_1x else p["borderStrong"]
    return (
        f"window {{ background-color: {p['bgCanvas']}; color: {p['textPrimary']}; box-shadow: none; }}\n"
        f".flx-sidebar {{ background-color: {p['bgSidebar']}; border-right: {bw} solid {hb}; }}\n"
        f".flx-sidebar:dir(rtl) {{ border-right: none; border-left: {bw} solid {hb}; }}\n"
        f".flx-nav-item {{ background: transparent; color: {p['textSecondary']}; border-radius: 7px; padding: 6px 10px; box-shadow: none; }}\n"
        f".flx-nav-active {{ background-color: {p['bgSidebarActive']}; color: {p['textPrimary']}; font-weight: 500; }}\n"
        f".flx-card {{ background-color: {p['bgElevated']}; border: {bw} solid {hb}; border-radius: 10px; padding: 12px; box-shadow: none; }}\n"
        f".flx-expand {{ background-color: {p['bgExpand']}; border: {bw} solid {hb}; border-radius: 8px; padding: 10px; }}\n"
        f".flx-input {{ background-color: {p['bgInput']}; border: {bw} solid {sb}; color: {p['textPrimary']}; border-radius: 7px; padding: 4px 8px; }}\n"
        f".flx-track {{ background-color: {p['bgTrack']}; border-radius: 8px; padding: 3px; }}\n"
        f".flx-theme-seg {{ background-color: {p['bgTrack']}; border: {bw} solid {hb}; border-radius: 7px; padding: 2px; margin-top: 6px; }}\n"
        f".flx-seg-active {{ background-color: {p['bgSegActive']}; color: {p['textPrimary']}; border-radius: 6px; font-weight: 500; }}\n"
        f".flx-cta {{ background-color: {p['accent']}; color: {p['accentContrast']}; border-radius: 8px; font-weight: 600; padding: 8px 14px; box-shadow: none; }}\n"
        f".flx-pill {{ background-color: {p['bgSubtle']}; color: {p['textSecondary']}; border-radius: 8px; padding: 5px 10px; }}\n"
        f".flx-toast {{ background-color: #1A1A1A; color: #F5F5F5; padding: 8px 14px; font-size: 12.5px; }}\n"
        f".flx-toast-capsule {{ border-radius: 999px; }}\n"
        f".flx-toast-multiline {{ border-radius: 14px; }}\n"
        f".flx-amber {{ color: {p['statusAmber']}; font-weight: 600; }}\n"
        f".flx-success {{ color: {p['statusSuccess']}; }}\n"
        f".flx-danger {{ color: {p['statusDanger']}; }}\n"
        "@keyframes flxSurge { 0% { transform: scale(1); } 38% { transform: translate(1px,-1px) rotate(-3.5deg) scale(1.028); } 100% { transform: scale(1); } }\n"
        ".flx-brand-playing { animation: flxSurge 420ms cubic-bezier(0.22, 1, 0.36, 1) forwards; }\n"
    )


def call_uds_rpc(socket_path: str, method: str, params: Dict[str, Any] | None = None, token: str | None = None, locale: str | None = None) -> Dict[str, Any]:
    return FlxLinuxRpcClient(socket_path=socket_path, token=token).call(method, params, locale=locale)


def build_node_context_actions(locale: str = "en") -> List[Dict[str, Any]]:
    return [
        {"id": "node_policy", "label": translate("编辑节点", "Edit Node", locale), "destructive": False},
        {"id": "probe_latency", "label": translate("单独测速", "Test Latency", locale), "destructive": False},
        {"id": "remove_node", "label": translate("删除节点", "Remove Node", locale), "destructive": True},
    ]


def build_circle_switcher_model(circles: List[Circle], selected_circle_id: str) -> Dict[str, Any]:
    items = circles if circles else [Circle.default_personal()]
    active = next((c for c in items if c.circle_id == selected_circle_id), items[0])
    return {
        "visible": should_show_circle_switcher(items),
        "selected_circle_id": active.circle_id,
        "subnet_cidr": active.subnet_cidr,
        "dns_suffix": active.dns_suffix,
        "vpn_share_mode": active.vpn_share_mode,
        "circle_ids": [c.circle_id for c in items],
    }


def build_outbound_group_actions(group: OutboundGroup, locale: str = "en") -> List[Dict[str, Any]]:
    return [
        {"id": "toggle_strict_hold", "label": translate("切换 StrictHold", "Toggle StrictHold", locale), "destructive": False, "strict_hold": group.is_strict_hold},
        {"id": "toggle_enabled", "label": translate("启用/停用", "Toggle Enabled", locale), "destructive": False, "enabled": group.enabled},
        {"id": "delete_group", "label": translate("删除分组", "Remove Group", locale), "destructive": True},
    ]


def build_feedback_panel_model(locale: str, preview: FeedbackPreview | None, user_consented: bool) -> Dict[str, Any]:
    copy = resolve_wave3031_copy(locale)
    verified = preview is not None and preview.redaction.verified
    return {
        "title": copy["feedback_title"],
        "subtitle": copy["feedback_subtitle"],
        "zero_tab_modal": True,
        "schema_version": FEEDBACK_SCHEMA_VERSION,
        "has_verified_preview": verified,
        "user_consented": bool(user_consented),
        "submit_enabled": bool(verified and user_consented),
        "routes": ["anonymous-relay", "github-url", "mailto"],
    }


def build_l1_summary_panel_model(summary: L1Summary | None, sample_rtt_ms: int | None = None) -> Dict[str, Any]:
    return {
        "compliant": bool(summary and summary.is_wave86_compliant),
        "wave88_compliant": bool(summary and summary.is_wave88_compliant),
        "strict_hold_supported": bool(summary and summary.protocol_ladder.strict_hold_supported),
        "roam_target_ms": summary.multipath_dtn.roam_target_ms if summary else None,
        "har_version": summary.capture_har.har_version if summary else None,
        "anti_dpi_max_overhead_pct": summary.anti_dpi_morph.max_overhead_pct if summary else None,
        "utun_roam_target_ms": summary.utun_self_heal.roam_target_ms if summary else None,
        "nat_zero_sec_p2p": bool(summary and summary.nat_traversal.relay_zero_sec_p2p_upgrade),
        "latency_label": format_latency_ms(sample_rtt_ms),
    }


def build_desktop_shell_model(
    active_nav: str = "home", settings_open: bool = False, settings_tab: str = "general",
    proxy_enabled: bool = False, routing_mode: str = "rule", virtual_nic_enabled: bool = True,
    theme_id: str = "system", sidebar_collapsed: bool = False, locale: str = "en",
) -> Dict[str, Any]:
    return {
        "scope": dict(V1_RELEASE_SCOPE), "primary_nav": list(DESKTOP_PRIMARY_NAV), "footer_nav": list(DESKTOP_FOOTER_NAV),
        "nav_icons": dict(NAV_ICON_NAMES), "active_nav": active_nav, "sidebar_collapsed": bool(sidebar_collapsed),
        "is_rtl": is_rtl(locale), "theme_labels": dict(THEME_LABELS_ZH),
        "theme_switcher": build_sidebar_theme_switcher_model(theme_id, sidebar_collapsed, locale),
        "settings_open": settings_open, "settings_tabs": list(V1_SETTINGS_TABS), "settings_tab": settings_tab,
        "takeover_mode": "tun" if virtual_nic_enabled else "sysproxy",
        "home_summary": [
            {"id": c.cell_id, "l1": c.line1_label, "l2": c.line2_value, "l3": c.line3_detail}
            for c in build_home_summary_cells(proxy_enabled, routing_mode, AUTO_FASTEST_OUTBOUND, None, 0, 1, locale=locale)
        ],
        "permissions": list(LINUX_SYSTEM_PERMISSIONS),
        "tray_menu": build_tray_menu_model(proxy_enabled, routing_mode, virtual_nic_enabled, AUTO_FASTEST_OUTBOUND, locale=locale),
    }


def launch_gtk4_window(socket_path: str, theme_id: str, locale: str) -> int:
    try:
        import gi  # type: ignore

        gi.require_version("Gtk", "4.0")
        from gi.repository import Gdk, GLib, Gtk, Pango  # type: ignore
    except Exception as exc:
        print(f"GTK4 runtime unavailable ({exc}); use --headless for CLI mode.", file=sys.stderr)
        return 1

    state = FlxDesktopState(FlxLinuxRpcClient(socket_path=socket_path), locale=locale, theme_id=theme_id)
    app = Gtk.Application(application_id="dev.flx.linux.panel")

    def on_activate(application: Any) -> None:
        display = Gdk.Display.get_default()
        monitors = display.get_monitors() if display else None
        scale_factor = float(monitors.get_item(0).get_scale_factor()) if (monitors and monitors.get_n_items() > 0) else 1.0
        provider = Gtk.CssProvider()
        provider.load_from_data(build_gtk_css(state.theme_id, scale_factor=scale_factor).encode("utf-8"))
        Gtk.StyleContext.add_provider_for_display(display, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        apply_gtk_rtl(state.locale, Gtk)

        win = Gtk.ApplicationWindow(application=application, title="flx")
        win.set_icon_name(BRAND_ICON_NAME)
        win.set_default_size(900, 620)
        win.set_size_request(780, 520)

        root_container = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=0, hexpand=True, vexpand=True)
        toast_overlay = FlxGtkToastOverlay(Gtk, GLib, root_container)

        def _apply_theme(tid: str) -> None:
            state.theme_id = tid
            provider.load_from_data(build_gtk_css(tid, scale_factor=scale_factor).encode("utf-8"))
            _rebuild_ui()

        def _on_locale_changed(code: str) -> None:
            state.locale = code; apply_gtk_rtl(code, Gtk); _rebuild_ui()

        _open_qr = lambda: open_gtk_qr_scanner_modal(Gtk, win, state, lambda tab: _open_pair(tab))
        _open_add = lambda: open_gtk_add_universal_modal(Gtk, win, state, _open_qr)
        _open_dev_edit = lambda did: open_gtk_device_edit_modal(Gtk, win, state, did)
        _open_pair = lambda tab="connect": open_gtk_pair_modal(Gtk, win, state, tab, _open_qr, _open_dev_edit)

        def _clear(box: Any) -> None:
            c = box.get_first_child()
            while c is not None:
                n = c.get_next_sibling(); box.remove(c); c = n

        def _rebuild_ui() -> None:
            _clear(root_container)
            if state.last_toast is not None:
                toast_overlay.show(state.last_toast.message)
                state.last_toast = None

            if state.settings_open:
                root_container.append(build_gtk_settings_view(
                    Gtk, state,
                    on_back=lambda: (setattr(state, "settings_open", False), _rebuild_ui()),
                    on_apply_theme=_apply_theme,
                    on_locale_changed=_on_locale_changed,
                ))
                return

            sidebar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            sidebar.add_css_class("flx-sidebar")
            sidebar.set_size_request(72 if state.sidebar_collapsed else state.sidebar_width, -1)
            for edge, px in (("top", 10), ("bottom", 10), ("start", 8), ("end", 8)):
                getattr(sidebar, f"set_margin_{edge}")(px)

            gtk_orient_h = Gtk.Orientation.HORIZONTAL
            hdr = Gtk.Box(orientation=gtk_orient_h, spacing=6)
            if not state.sidebar_collapsed:
                hdr.append(Gtk.Label(label="flx", xalign=0.0, hexpand=True))
            tray_btn = Gtk.MenuButton(icon_name=SYMBOLIC_ICON_NAME)
            tray_btn.set_popover(build_gtk_tray_popover(Gtk, state, _open_add, lambda: _open_pair("connect"), lambda: win.present(), _apply_theme))
            hdr.append(tray_btn)
            col_b = Gtk.Button.new_from_icon_name(NAV_ICON_NAMES["collapse"])
            col_b.add_css_class("flx-nav-item")
            col_b.connect("clicked", lambda _b: (setattr(state, "sidebar_collapsed", not state.sidebar_collapsed), _rebuild_ui()))
            hdr.append(col_b)
            sidebar.append(hdr)

            def _nav_btn(nid: str, zh: str, en: str) -> Any:
                bx = Gtk.Box(orientation=gtk_orient_h, spacing=8)
                bx.append(Gtk.Image.new_from_icon_name(NAV_ICON_NAMES[nid]))
                if not state.sidebar_collapsed:
                    lbl = Gtk.Label(label=state.t(zh, en), xalign=0.0, hexpand=True)
                    lbl.set_ellipsize(Pango.EllipsizeMode.END)
                    bx.append(lbl)
                btn = Gtk.Button(child=bx)
                btn.add_css_class("flx-nav-item")
                if state.active_nav == nid:
                    btn.add_css_class("flx-nav-active")
                btn.connect("clicked", lambda _b, x=nid: (
                    setattr(state, "settings_open", True) if x == "settings" else setattr(state, "active_nav", x),
                    _rebuild_ui(),
                ))
                return btn

            for nid, zh, en in (("home", "首页", "Home"), ("proxy", "代理", "Proxy"), ("mesh", "组网", "Mesh")):
                sidebar.append(_nav_btn(nid, zh, en))
            sidebar.append(Gtk.Box(vexpand=True))
            for fid, zh, en in (("feedback", "反馈", "Feedback"), ("settings", "设置", "Settings")):
                sidebar.append(_nav_btn(fid, zh, en))

            icon_map = {"system": "video-display-symbolic", "light": "weather-clear-symbolic", "dark": "weather-clear-night-symbolic"}
            if state.sidebar_collapsed:
                cb = Gtk.Button.new_from_icon_name(icon_map.get(state.theme_id, "video-display-symbolic"))
                cb.set_tooltip_text(theme_tooltip(state.theme_id, state.locale))
                cb.connect("clicked", lambda _b: _apply_theme(next_theme_id(state.theme_id)))
                sidebar.append(cb)
            else:
                t_row = Gtk.Box(orientation=gtk_orient_h, spacing=2)
                t_row.add_css_class("flx-theme-seg")
                for tid in THEME_IDS:
                    tb = Gtk.Button.new_from_icon_name(icon_map[tid])
                    tb.set_hexpand(True)
                    tb.set_tooltip_text(theme_tooltip(tid, state.locale))
                    if state.theme_id == tid:
                        tb.add_css_class("flx-seg-active")
                    tb.connect("clicked", lambda _b, t_id=tid: _apply_theme(t_id))
                    t_row.append(tb)
                sidebar.append(t_row)

            if state.active_nav == "proxy":
                page = build_gtk_proxy_view(Gtk, win, state, _open_qr)
            elif state.active_nav == "mesh":
                page = build_gtk_mesh_view(Gtk, win, state, _open_pair, _open_qr)
            elif state.active_nav == "feedback":
                page = build_gtk_feedback_view(Gtk, state)
            else:
                page = build_gtk_home_view(
                    Gtk, state, _open_add, _open_pair,
                    on_goto_proxy=lambda: (setattr(state, "active_nav", "proxy"), _rebuild_ui()),
                    on_goto_mesh=lambda: (setattr(state, "active_nav", "mesh"), _rebuild_ui()),
                )

            scroll = Gtk.ScrolledWindow(hexpand=True, vexpand=True, child=page)
            scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
            root_container.append(sidebar)
            root_container.append(scroll)

        state.subscribe(_rebuild_ui)
        _rebuild_ui()
        win.set_child(toast_overlay.overlay)
        win.present()

    app.connect("activate", on_activate)
    return int(app.run([]))


def main() -> int:
    parser = argparse.ArgumentParser(description="flx Linux/FreeBSD GTK4 & Headless control panel")
    parser.add_argument("--socket", default=os.environ.get("FLX_SOCKET", "/run/flx/flx.sock"))
    parser.add_argument("--theme", default="system", choices=THEME_IDS)
    parser.add_argument("--locale", default="system")
    parser.add_argument("--headless", action="store_true")
    parser.add_argument("--dump-css", action="store_true")
    parser.add_argument("--firewall-guide", choices=("ufw", "firewalld", "nftables", "pf"))
    parser.add_argument("--set-mode", choices=UI_ROUTING_MODES)
    parser.add_argument("--circles", action="store_true")
    parser.add_argument("--groups", action="store_true")
    parser.add_argument("--active-exits", action="store_true")
    parser.add_argument("--feedback-preview")
    args = parser.parse_args()

    if args.dump_css:
        print(build_gtk_css(args.theme)); return 0
    if args.feedback_preview:
        prev = build_feedback_preview("bug", args.feedback_preview, locale=args.locale, theme=args.theme)
        if prev is None:
            print(json.dumps({"ok": False, "code": "INVALID_ARGUMENT", "error": "EmptySummary"})); return 1
        print(prev.json_plaintext); return 0
    rpc = FlxLinuxRpcClient(args.socket)
    if args.circles:
        print(json.dumps(rpc.circle_list(locale=args.locale), ensure_ascii=False, indent=2)); return 0
    if args.groups:
        print(json.dumps(rpc.group_list(locale=args.locale), ensure_ascii=False, indent=2)); return 0
    if args.active_exits:
        print(json.dumps(rpc.route_active_exits(locale=args.locale), ensure_ascii=False, indent=2)); return 0
    if args.firewall_guide:
        g = LinuxFirewallGuide.for_backend(args.firewall_guide)
        print(json.dumps({"backend": g.backend, "steps": list(g.steps)}, ensure_ascii=False, indent=2)); return 0
    if args.set_mode:
        print(json.dumps(rpc.set_routing_mode(normalize_foreground_mode(args.set_mode), locale=args.locale), ensure_ascii=False, indent=2)); return 0
    if args.headless:
        print(json.dumps(call_uds_rpc(args.socket, "status", locale=args.locale), ensure_ascii=False, indent=2)); return 0
    return launch_gtk4_window(args.socket, args.theme, args.locale)


if __name__ == "__main__":
    raise SystemExit(main())
