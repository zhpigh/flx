#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Lightweight native Linux GTK4 panel & headless UDS RPC client for flx (Wave 18B).

- Connects to the 0600/0700 Unix Domain Socket (`/run/flx/flx.sock`).
- Implements all 6 canonical themes (`system`, `light`, `dark`, `midnight`,
  `warm-paper`, `high-contrast`) aligned byte-for-byte with `design/tokens/tokens.json`.
- Pure 2-mode foreground switch (`rule` | `global`), pinned `Auto Select (Fastest)`,
  decoupled sort & filter, hover `...` + right-click context menu (zero bare trash icons),
  4-layer rules + `rules.test`, permanent pairing + hidden relay + 3-state device lifecycle,
  subscription sovereignty (`nodes_only` / `full` / `reject`), and `ufw`/`firewalld`/`pf` guide.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from typing import Any, Dict, List

from flx_rpc_client import FlxLinuxRpcClient
from flx_wave18_models import (
    AUTO_FASTEST_OUTBOUND,
    LinuxFirewallGuide,
    UI_ROUTING_MODES,
    normalize_foreground_mode,
)
from flx_wave3031_models import (
    Circle,
    FEEDBACK_SCHEMA_VERSION,
    FeedbackPreview,
    OutboundGroup,
    build_feedback_preview,
    resolve_wave3031_copy,
    should_show_circle_switcher,
)
from flx_wave86_l1_models import L1Summary, format_latency_ms

THEME_IDS = ("system", "light", "dark", "midnight", "warm-paper", "high-contrast")
BRAND_ICON_NAME = "dev.flx.linux.panel"
SYMBOLIC_ICON_NAME = "flx-symbolic"
YOUKUN_MOTION_DURATION_MS = 420
YOUKUN_MOTION_THROTTLE_S = 1.2


class YoukunLinuxMotionController:
    """SSOT §5 420ms Youkun click micro-motion for KDE Wayland (xdg-toplevel-icon-v1),
    X11 (_NET_WM_ICON), StatusNotifierItem tray, and GNOME Wayland topbar fallback."""

    def __init__(self) -> None:
        self._last_trigger_monotonic = -YOUKUN_MOTION_THROTTLE_S

    @staticmethod
    def is_reduce_motion_enabled() -> bool:
        if os.environ.get("FLX_REDUCE_MOTION") == "1":
            return True
        if os.environ.get("GTK_ENABLE_ANIMATIONS") == "0":
            return True
        return False

    def try_trigger(self, now: float | None = None) -> bool:
        if self.is_reduce_motion_enabled():
            return False
        ts = time.monotonic() if now is None else now
        if (ts - self._last_trigger_monotonic) < YOUKUN_MOTION_THROTTLE_S:
            return False
        self._last_trigger_monotonic = ts
        return True

PALETTES: Dict[str, Dict[str, str]] = {
    "light": {
        "bgCanvas": "#FFFFFF",
        "bgSidebar": "#F7F8FA",
        "bgSubtle": "#F2F3F5",
        "bgElevated": "#FFFFFF",
        "bgRaised": "#ECEEF2",
        "textPrimary": "#111316",
        "textSecondary": "#4B515E",
        "accent": "#2F6FEB",
        "accentContrast": "#FFFFFF",
        "statusSuccess": "#15803D",
        "statusDanger": "#C93137",
        "statusAmber": "#B45309",
    },
    "dark": {
        "bgCanvas": "#111316",
        "bgSidebar": "#16181D",
        "bgSubtle": "#1C1F26",
        "bgElevated": "#1C1F26",
        "bgRaised": "#272B35",
        "textPrimary": "#F2F4F8",
        "textSecondary": "#9FA7B5",
        "accent": "#58A6FF",
        "accentContrast": "#0C1118",
        "statusSuccess": "#3FB950",
        "statusDanger": "#F87171",
        "statusAmber": "#F59E0B",
    },
    "midnight": {
        "bgCanvas": "#000000",
        "bgSidebar": "#090B0E",
        "bgSubtle": "#12151B",
        "bgElevated": "#141820",
        "bgRaised": "#1E2430",
        "textPrimary": "#F2F4F8",
        "textSecondary": "#8C93A1",
        "accent": "#58A6FF",
        "accentContrast": "#0C1118",
        "statusSuccess": "#3FB950",
        "statusDanger": "#E5484D",
        "statusAmber": "#F59E0B",
    },
    "warm-paper": {
        "bgCanvas": "#FAF7F2",
        "bgSidebar": "#F3EFE6",
        "bgSubtle": "#ECE6DA",
        "bgElevated": "#FFFFFF",
        "bgRaised": "#E5DEC9",
        "textPrimary": "#1E1B18",
        "textSecondary": "#625B53",
        "accent": "#2F6FEB",
        "accentContrast": "#FFFFFF",
        "statusSuccess": "#15803D",
        "statusDanger": "#E5484D",
        "statusAmber": "#D97706",
    },
    "high-contrast": {
        "bgCanvas": "#000000",
        "bgSidebar": "#0A0A0A",
        "bgSubtle": "#141414",
        "bgElevated": "#1A1A1A",
        "bgRaised": "#262626",
        "textPrimary": "#FFFFFF",
        "textSecondary": "#E5E7EB",
        "accent": "#79B8FF",
        "accentContrast": "#000000",
        "statusSuccess": "#56D364",
        "statusDanger": "#FF6B6B",
        "statusAmber": "#FFB84D",
    },
}


def resolve_palette(theme_id: str, system_dark: bool = True) -> Dict[str, str]:
    if theme_id == "system":
        return PALETTES["dark" if system_dark else "light"]
    return PALETTES.get(theme_id, PALETTES["dark"])


def build_gtk_css(theme_id: str, system_dark: bool = True) -> str:
    p = resolve_palette(theme_id, system_dark=system_dark)
    return (
        f"window {{ background-color: {p['bgCanvas']}; color: {p['textPrimary']}; }}\n"
        f".flx-cta {{ background-color: {p['accent']}; color: {p['accentContrast']}; "
        f"border-radius: 10px; font-weight: 600; padding: 12px 18px; }}\n"
        f".flx-pill {{ background-color: {p['bgSubtle']}; color: {p['textSecondary']}; "
        f"border-radius: 8px; padding: 6px 10px; }}\n"
        f".flx-active {{ background-color: {p['bgRaised']}; color: {p['textPrimary']}; }}\n"
        f".flx-amber {{ color: {p['statusAmber']}; font-weight: 600; }}\n"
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


def launch_gtk4_window(socket_path: str, theme_id: str, locale: str) -> int:
    try:
        import gi  # type: ignore

        gi.require_version("Gtk", "4.0")
        from gi.repository import Gdk, Gtk  # type: ignore
    except Exception as exc:
        print(f"GTK4 runtime unavailable ({exc}); use --headless for CLI mode.", file=sys.stderr)
        return 1

    rpc = FlxLinuxRpcClient(socket_path=socket_path)
    app = Gtk.Application(application_id="dev.flx.linux.panel")

    def on_activate(application: Any) -> None:
        provider = Gtk.CssProvider()
        provider.load_from_data(build_gtk_css(theme_id).encode("utf-8"))
        Gtk.StyleContext.add_provider_for_display(
            Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

        win = Gtk.ApplicationWindow(application=application, title="flx")
        win.set_icon_name(BRAND_ICON_NAME)
        win.set_default_size(460, 560)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16)
        root.set_margin_top(20)
        root.set_margin_bottom(20)
        root.set_margin_start(20)
        root.set_margin_end(20)

        headline = Gtk.Label(label=f"Auto Select (Fastest) · {AUTO_FASTEST_OUTBOUND}")
        headline.set_xalign(0.0)
        root.append(headline)

        # Pure 2-mode segmented toggle: Rule | Global
        mode_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        for m in UI_ROUTING_MODES:
            btn = Gtk.Button(label="Rule" if m == "rule" else "Global")
            btn.add_css_class("flx-pill")
            btn.connect("clicked", lambda _b, mode_val=m: rpc.set_routing_mode(mode_val, locale=locale))
            mode_row.append(btn)
        root.append(mode_row)

        auto_btn = Gtk.Button(label="Use Auto Select (Fastest)")
        auto_btn.add_css_class("flx-cta")
        auto_btn.connect("clicked", lambda _b: rpc.select_auto_fastest(locale=locale))
        root.append(auto_btn)

        # Permanent pairing & firewall retest controls (relay URL hidden behind Advanced)
        pair_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        pair_btn = Gtk.Button(label="Show Permanent Pair Code")
        pair_btn.connect("clicked", lambda _b: rpc.create_permanent_pair(locale=locale))
        regen_btn = Gtk.Button(label="Regenerate Code")
        regen_btn.connect("clicked", lambda _b: rpc.regenerate_pair(locale=locale))
        pair_row.append(pair_btn)
        pair_row.append(regen_btn)
        root.append(pair_row)

        fw_btn = Gtk.Button(label="Firewall Guide & Retest")
        fw_btn.connect("clicked", lambda _b: rpc.run_firewall_retest(locale=locale))
        root.append(fw_btn)

        w31_copy = resolve_wave3031_copy(locale)
        w31_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        grp_btn = Gtk.Button(label=w31_copy["groups_title"])
        grp_btn.connect("clicked", lambda _b: rpc.group_list(locale=locale))
        fb_btn = Gtk.Button(label=w31_copy["feedback_title"])
        fb_btn.connect("clicked", lambda _b: rpc.feedback_crash_pending(locale=locale))
        w31_row.append(grp_btn)
        w31_row.append(fb_btn)
        root.append(w31_row)

        preempt = Gtk.Button(label="Preempt & Rollback AI Leases")
        preempt.add_css_class("flx-amber")
        preempt.connect(
            "clicked",
            lambda _b: rpc.call("human.preempt", {"actor_id": "linux-gtk4", "reason": "gtk4 panel preempt"}, locale=locale),
        )
        root.append(preempt)

        win.set_child(root)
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
