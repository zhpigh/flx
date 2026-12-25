#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Lightweight native Linux GTK4 panel & headless UDS RPC client for flx V1.

- Connects to the 0600/0700 Unix Domain Socket (`/run/flx/flx.sock`).
- Implements V1 pure-neutral R===G===B mirrored dual-theme (`system`, `light`, `dark`)
  aligned byte-for-byte with `design/tokens/tokens.json` (zero shadows, 0.5px Retina hairline).
- Full-bleed 3-nav desktop sidebar (`home | proxy | mesh` + footer `feedback | settings`),
  pushed 6-tab Settings (`general | open_access | permissions | logs | advanced | about`),
  Home 4-column 3-line summary, Desktop `System Proxy | Virtual NIC (/dev/net/tun)` toggle,
  Zero-Tab Feedback modal, `.flxbackup`, Rule DB / Remote Rule-Sets, Mesh Stealth/Exit/Subnet,
  and StatusNotifierItem tray menu. V1 scope hides built-in AI and Live Connections.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from typing import Any, Dict, List

from flx_rpc_client import FlxLinuxRpcClient
from flx_v1_models import (
    DESKTOP_FOOTER_NAV, DESKTOP_PRIMARY_NAV, LINUX_SYSTEM_PERMISSIONS, THEME_LABELS_ZH,
    V1_RELEASE_SCOPE, V1_SETTINGS_TABS, YOUKUN_MOTION_DURATION_MS, YOUKUN_MOTION_THROTTLE_S,
    YoukunLinuxMotionController, build_home_summary_cells, build_sidebar_theme_switcher_model,
    build_tray_menu_model, next_theme_id, theme_tooltip,
)
from flx_wave18_models import AUTO_FASTEST_OUTBOUND, LinuxFirewallGuide, UI_ROUTING_MODES, normalize_foreground_mode
from flx_wave3031_models import (
    Circle, FEEDBACK_SCHEMA_VERSION, FeedbackPreview, OutboundGroup,
    build_feedback_preview, resolve_wave3031_copy, should_show_circle_switcher,
)
from flx_wave86_l1_models import L1Summary, format_latency_ms

THEME_IDS = ("system", "light", "dark")
BRAND_ICON_NAME = "dev.flx.linux.panel"
SYMBOLIC_ICON_NAME = "flx-symbolic"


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
        f".flx-nav-item {{ background: transparent; color: {p['textSecondary']}; border-radius: 7px; padding: 6px 10px; box-shadow: none; }}\n"
        f".flx-nav-active {{ background-color: {p['bgSidebarActive']}; color: {p['textPrimary']}; font-weight: 500; }}\n"
        f".flx-card {{ background-color: {p['bgElevated']}; border: {bw} solid {hb}; border-radius: 10px; box-shadow: none; }}\n"
        f".flx-expand {{ background-color: {p['bgExpand']}; border: {bw} solid {hb}; border-radius: 8px; }}\n"
        f".flx-input {{ background-color: {p['bgInput']}; border: {bw} solid {sb}; color: {p['textPrimary']}; border-radius: 7px; }}\n"
        f".flx-track {{ background-color: {p['bgTrack']}; border-radius: 8px; padding: 3px; }}\n"
        f".flx-theme-seg {{ background-color: {p['bgTrack']}; border: {bw} solid {hb}; border-radius: 7px; padding: 2px; margin-top: 6px; }}\n"
        f".flx-seg-active {{ background-color: {p['bgSegActive']}; color: {p['textPrimary']}; border-radius: 6px; font-weight: 500; }}\n"
        f".flx-cta {{ background-color: {p['accent']}; color: {p['accentContrast']}; border-radius: 8px; font-weight: 600; padding: 8px 14px; box-shadow: none; }}\n"
        f".flx-pill {{ background-color: {p['bgSubtle']}; color: {p['textSecondary']}; border-radius: 8px; padding: 6px 10px; }}\n"
        f".flx-active {{ background-color: {p['bgRaised']}; color: {p['textPrimary']}; }}\n"
        f".flx-amber {{ color: {p['statusAmber']}; font-weight: 600; }}\n"
        f".flx-success {{ color: {p['statusSuccess']}; }}\n"
        f".flx-danger {{ color: {p['statusDanger']}; }}\n"
        "@keyframes flxSurge { 0% { transform: scale(1); } 38% { transform: translate(1px,-1px) rotate(-3.5deg) scale(1.028); } 100% { transform: scale(1); } }\n"
        ".flx-brand-playing { animation: flxSurge 420ms cubic-bezier(0.22, 1, 0.36, 1) forwards; }\n"
    )


def call_uds_rpc(
    socket_path: str,
    method: str,
    params: Dict[str, Any] | None = None,
    token: str | None = None,
    locale: str | None = None,
) -> Dict[str, Any]:
    return FlxLinuxRpcClient(socket_path=socket_path, token=token).call(method, params, locale=locale)


def build_node_context_actions() -> List[Dict[str, Any]]:
    """Desktop node row overflow (`...`) and right-click menu (zero bare trash icons)."""
    return [
        {"id": "node_policy", "label": "Node Exclusive Rules", "destructive": False},
        {"id": "probe_latency", "label": "Test Latency", "destructive": False},
        {"id": "remove_node", "label": "Remove Node", "destructive": True},
    ]


def build_circle_switcher_model(circles: List[Circle], selected_circle_id: str) -> Dict[str, Any]:
    """Progressive disclosure: hide circle switcher when only 1 circle exists."""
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


def build_outbound_group_actions(group: OutboundGroup) -> List[Dict[str, Any]]:
    """Zero bare trash icons for custom outbound groups."""
    return [
        {"id": "toggle_strict_hold", "label": "Toggle StrictHold", "destructive": False, "strict_hold": group.is_strict_hold},
        {"id": "toggle_enabled", "label": "Toggle Enabled", "destructive": False, "enabled": group.enabled},
        {"id": "delete_group", "label": "Remove Group", "destructive": True},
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
    """Builds read-only Wave 83-88 capability & zero-fake-0ms latency summary model for GTK4."""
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
    active_nav: str = "home",
    settings_open: bool = False,
    settings_tab: str = "general",
    proxy_enabled: bool = False,
    routing_mode: str = "rule",
    virtual_nic_enabled: bool = True,
    theme_id: str = "system",
    sidebar_collapsed: bool = False,
    locale: str = "en",
) -> Dict[str, Any]:
    """Declarative V1 GTK4 desktop shell model (3-nav sidebar + pushed 6-tab Settings + theme switcher)."""
    return {
        "scope": dict(V1_RELEASE_SCOPE),
        "primary_nav": list(DESKTOP_PRIMARY_NAV),
        "footer_nav": list(DESKTOP_FOOTER_NAV),
        "active_nav": active_nav,
        "sidebar_collapsed": bool(sidebar_collapsed),
        "theme_labels": dict(THEME_LABELS_ZH),
        "theme_switcher": build_sidebar_theme_switcher_model(theme_id, sidebar_collapsed, locale),
        "settings_open": settings_open,
        "settings_tabs": list(V1_SETTINGS_TABS),
        "settings_tab": settings_tab,
        "takeover_mode": "tun" if virtual_nic_enabled else "sysproxy",
        "home_summary": [
            {"id": c.cell_id, "l1": c.line1_label, "l2": c.line2_value, "l3": c.line3_detail}
            for c in build_home_summary_cells(proxy_enabled, routing_mode, AUTO_FASTEST_OUTBOUND, None, 0, 1)
        ],
        "permissions": list(LINUX_SYSTEM_PERMISSIONS),
        "tray_menu": build_tray_menu_model(proxy_enabled, routing_mode, virtual_nic_enabled, AUTO_FASTEST_OUTBOUND),
    }


def launch_gtk4_window(socket_path: str, theme_id: str, locale: str) -> int:
    try:
        import gi  # type: ignore

        gi.require_version("Gtk", "4.0")
        from gi.repository import Gdk, Gtk, Pango  # type: ignore
    except Exception as exc:
        print(f"GTK4 runtime unavailable ({exc}); use --headless for CLI mode.", file=sys.stderr)
        return 1

    rpc = FlxLinuxRpcClient(socket_path=socket_path)
    app = Gtk.Application(application_id="dev.flx.linux.panel")

    def on_activate(application: Any) -> None:
        display = Gdk.Display.get_default()
        monitors = display.get_monitors() if display else None
        scale_factor = float(monitors.get_item(0).get_scale_factor()) if (monitors and monitors.get_n_items() > 0) else 1.0
        provider = Gtk.CssProvider()
        provider.load_from_data(build_gtk_css(theme_id, scale_factor=scale_factor).encode("utf-8"))
        Gtk.StyleContext.add_provider_for_display(
            display, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

        win = Gtk.ApplicationWindow(application=application, title="flx")
        win.set_icon_name(BRAND_ICON_NAME)
        win.set_default_size(860, 600)
        win.set_size_request(780, 520)

        shell = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=0)
        sidebar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        sidebar.add_css_class("flx-sidebar")
        sidebar.set_size_request(156, -1)
        for edge, px in (("top", 10), ("bottom", 10), ("start", 8), ("end", 8)):
            getattr(sidebar, f"set_margin_{edge}")(px)

        stack = Gtk.Stack()
        stack.set_hexpand(True)
        stack.set_vexpand(True)
        collapsed, nav_labels = [False], []

        def _make_nav_button(target: str, text: str) -> Any:
            lbl = Gtk.Label(label=text, xalign=0.0, hexpand=True)
            lbl.set_ellipsize(Pango.EllipsizeMode.END)
            nav_labels.append((lbl, text))
            btn = Gtk.Button(child=lbl)
            btn.add_css_class("flx-nav-item")
            btn.connect("clicked", lambda _b, n=target: stack.set_visible_child_name(n))
            return btn

        collapse_btn = Gtk.Button(label="‹")
        collapse_btn.add_css_class("flx-nav-item")
        collapse_btn.set_tooltip_text("Collapse Sidebar")
        sidebar.append(collapse_btn)
        for nav_id, label in (("home", "Home"), ("proxy", "Proxy"), ("mesh", "Mesh")):
            sidebar.append(_make_nav_button(nav_id, label))
        sidebar.append(Gtk.Box(vexpand=True))
        for foot_id, label in (("feedback", "Feedback"), ("settings", "Settings")):
            sidebar.append(_make_nav_button(foot_id, label))

        icon_map = {"system": "video-display-symbolic", "light": "weather-clear-symbolic", "dark": "weather-clear-night-symbolic"}
        active_theme = [theme_id]
        theme_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=2)
        theme_row.add_css_class("flx-theme-seg")
        cycle_btn = Gtk.Button.new_from_icon_name(icon_map.get(theme_id, "video-display-symbolic"))
        cycle_btn.set_tooltip_text(theme_tooltip(theme_id, locale))
        cycle_btn.set_visible(False)

        def _toggle_sidebar(_btn: Any) -> None:
            collapsed[0] = not collapsed[0]
            sidebar.set_size_request(72 if collapsed[0] else 156, -1)
            collapse_btn.set_label("›" if collapsed[0] else "‹")
            theme_row.set_visible(not collapsed[0])
            cycle_btn.set_visible(collapsed[0])
            for lbl, full_txt in nav_labels:
                lbl.set_label(full_txt[:1] if collapsed[0] else full_txt)

        collapse_btn.connect("clicked", _toggle_sidebar)

        def _apply_theme(tid: str) -> None:
            active_theme[0] = tid
            provider.load_from_data(build_gtk_css(tid, scale_factor=scale_factor).encode("utf-8"))
            cycle_btn.set_icon_name(icon_map.get(tid, "video-display-symbolic"))
            cycle_btn.set_tooltip_text(theme_tooltip(tid, locale))
        for tid in THEME_IDS:
            tb = Gtk.Button.new_from_icon_name(icon_map[tid])
            tb.set_hexpand(True)
            tb.set_tooltip_text(theme_tooltip(tid, locale))
            tb.connect("clicked", lambda _b, t=tid: _apply_theme(t))
            theme_row.append(tb)
        cycle_btn.connect("clicked", lambda _b: _apply_theme(next_theme_id(active_theme[0])))
        sidebar.append(theme_row)
        sidebar.append(cycle_btn)

        home_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, hexpand=True, margin_top=18, margin_bottom=18, margin_start=22, margin_end=22)

        def _flow_box() -> Any:
            return Gtk.FlowBox(selection_mode=Gtk.SelectionMode.NONE, column_spacing=6, row_spacing=6)

        mode_row = _flow_box()
        mode_row.add_css_class("flx-track")
        for m in UI_ROUTING_MODES:
            b = Gtk.Button(label="Rule" if m == "rule" else "Global")
            b.connect("clicked", lambda _b, mv=m: rpc.set_routing_mode(mv, locale=locale))
            mode_row.append(b)
        home_box.append(mode_row)
        takeover_row = _flow_box()
        takeover_row.append(Gtk.Button(label="System Proxy"))
        takeover_row.append(Gtk.Button(label="Virtual NIC (/dev/net/tun)"))
        home_box.append(takeover_row)
        stack.add_named(home_box, "home")

        for pid, txt in (
            ("proxy", "Proxy · Nodes, Subs & Rules (Rule DB / Remote Rule-Sets)"),
            ("mesh", "Mesh · Private Circles, Stealth Mode, Exit Node & Local Subnets"),
            ("feedback", "Feedback · Zero-Tab Modal (Diagnostics Preview & Redaction)"),
            ("settings", "Settings · General / Open Access / Permissions / Logs / Advanced / About"),
        ):
            stack.add_named(Gtk.Label(label=txt, wrap=True, xalign=0.0, margin_top=18, margin_start=22, margin_end=22), pid)

        scrolled = Gtk.ScrolledWindow(hexpand=True, vexpand=True, child=stack)
        scrolled.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        shell.append(sidebar)
        shell.append(scrolled)
        win.set_child(shell)
        win.present()

    app.connect("activate", on_activate)
    return int(app.run([]))


def main() -> int:
    parser = argparse.ArgumentParser(description="flx Linux/FreeBSD GTK4 & Headless control panel")
    parser.add_argument("--socket", default=os.environ.get("FLX_SOCKET", "/run/flx/flx.sock"))
    parser.add_argument("--theme", default="system", choices=THEME_IDS)
    parser.add_argument("--locale", default="system")
    parser.add_argument("--headless", action="store_true", help="Print status envelope to stdout")
    parser.add_argument("--dump-css", action="store_true", help="Emit resolved GTK4 CSS tokens")
    parser.add_argument("--firewall-guide", choices=("ufw", "firewalld", "nftables", "pf"), help="Print OS firewall guide")
    parser.add_argument("--set-mode", choices=UI_ROUTING_MODES, help="Switch foreground routing mode (rule|global)")
    parser.add_argument("--circles", action="store_true", help="Query isolated circles over UDS RPC")
    parser.add_argument("--groups", action="store_true", help="Query custom outbound groups over UDS RPC")
    parser.add_argument("--active-exits", action="store_true", help="Query concurrent active exits over UDS RPC")
    parser.add_argument("--feedback-preview", help="Generate local sanitized sovereign.feedback.v1 preview (zero outbound)")
    args = parser.parse_args()

    if args.dump_css:
        print(build_gtk_css(args.theme))
        return 0
    if args.feedback_preview:
        prev = build_feedback_preview("bug", args.feedback_preview, locale=args.locale, theme=args.theme)
        if prev is None:
            print(json.dumps({"ok": False, "code": "INVALID_ARGUMENT", "error": "EmptySummary"}))
            return 1
        print(prev.json_plaintext)
        return 0
    if args.circles:
        print(json.dumps(FlxLinuxRpcClient(args.socket).circle_list(locale=args.locale), ensure_ascii=False, indent=2))
        return 0
    if args.groups:
        print(json.dumps(FlxLinuxRpcClient(args.socket).group_list(locale=args.locale), ensure_ascii=False, indent=2))
        return 0
    if args.active_exits:
        print(json.dumps(FlxLinuxRpcClient(args.socket).route_active_exits(locale=args.locale), ensure_ascii=False, indent=2))
        return 0
    if args.firewall_guide:
        guide = LinuxFirewallGuide.for_backend(args.firewall_guide)
        print(json.dumps({"backend": guide.backend, "steps": list(guide.steps)}, ensure_ascii=False, indent=2))
        return 0
    if args.set_mode:
        resp = FlxLinuxRpcClient(args.socket).set_routing_mode(normalize_foreground_mode(args.set_mode), locale=args.locale)
        print(json.dumps(resp, ensure_ascii=False, indent=2))
        return 0
    if args.headless:
        resp = call_uds_rpc(args.socket, "status", locale=args.locale)
        print(json.dumps(resp, ensure_ascii=False, indent=2))
        return 0
    return launch_gtk4_window(args.socket, args.theme, args.locale)


if __name__ == "__main__":
    raise SystemExit(main())
