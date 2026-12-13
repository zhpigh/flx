#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Lightweight native Linux GTK4 panel & headless UDS RPC client for flx.

- Connects to the 0600/0700 Unix Domain Socket (`/run/flx/flx.sock`).
- Implements all 6 canonical themes (`system`, `light`, `dark`, `midnight`,
  `warm-paper`, `high-contrast`) aligned byte-for-byte with `design/tokens/tokens.json`.
- Obeys 3:1 primary-to-secondary ratio, zero 2x2 grids, zero emoji, ISO alpha-2
  exit capsules, anti-lost BCP-47 locale switching, and single-click Human Preempt.
"""

from __future__ import annotations

import argparse
import json
import os
import socket
import sys
from typing import Any, Dict

THEME_IDS = ("system", "light", "dark", "midnight", "warm-paper", "high-contrast")

PALETTES: Dict[str, Dict[str, str]] = {
    "light": {
        "bgCanvas": "#FFFFFF",
        "bgSidebar": "#F7F8FA",
        "bgSubtle": "#F2F3F5",
        "bgElevated": "#FFFFFF",
        "bgRaised": "#ECEEF2",
        "textPrimary": "#111316",
        "textSecondary": "#5E6470",
        "accent": "#2F6FEB",
        "accentContrast": "#FFFFFF",
        "statusSuccess": "#15803D",
        "statusDanger": "#E5484D",
        "statusAmber": "#D97706",
    },
    "dark": {
        "bgCanvas": "#111316",
        "bgSidebar": "#16181D",
        "bgSubtle": "#1C1F26",
        "bgElevated": "#1C1F26",
        "bgRaised": "#272B35",
        "textPrimary": "#F2F4F8",
        "textSecondary": "#8C93A1",
        "accent": "#58A6FF",
        "accentContrast": "#0C1118",
        "statusSuccess": "#3FB950",
        "statusDanger": "#E5484D",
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
        f".flx-amber {{ color: {p['statusAmber']}; font-weight: 600; }}\n"
    )


def call_uds_rpc(
    socket_path: str,
    method: str,
    params: Dict[str, Any] | None = None,
    token: str | None = None,
    locale: str | None = None,
) -> Dict[str, Any]:
    """Send a JSON-RPC 2.0 request to `flx-daemon` and parse its Dual-Layer ResponseEnvelope."""
    payload: Dict[str, Any] = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params or {},
    }
    if token:
        payload["token"] = token
    if locale:
        payload["locale"] = locale

    raw = (json.dumps(payload, separators=(",", ":")) + "\n").encode("utf-8")
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(2.5)
        sock.connect(socket_path)
        sock.sendall(raw)
        chunks = []
        while True:
            data = sock.recv(8192)
            if not data:
                break
            chunks.append(data)
            if b"\n" in data:
                break
    text = b"".join(chunks).decode("utf-8").strip()
    return json.loads(text) if text else {}


def launch_gtk4_window(socket_path: str, theme_id: str, locale: str) -> int:
    try:
        import gi  # type: ignore

        gi.require_version("Gtk", "4.0")
        from gi.repository import Gdk, Gtk  # type: ignore
    except Exception as exc:
        print(f"GTK4 runtime unavailable ({exc}); use --headless for CLI mode.", file=sys.stderr)
        return 1

    app = Gtk.Application(application_id="dev.flx.linux.panel")

    def on_activate(application: Any) -> None:
        provider = Gtk.CssProvider()
        provider.load_from_data(build_gtk_css(theme_id).encode("utf-8"))
        Gtk.StyleContext.add_provider_for_display(
            Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

        win = Gtk.ApplicationWindow(application=application, title="flx")
        win.set_default_size(420, 480)
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=18)
        root.set_margin_top(24)
        root.set_margin_bottom(24)
        root.set_margin_start(24)
        root.set_margin_end(24)

        headline = Gtk.Label(label="JP  Tokyo")
        headline.set_xalign(0.0)
        root.append(headline)

        cta = Gtk.Button(label="Connect")
        cta.add_css_class("flx-cta")
        root.append(cta)

        preempt = Gtk.Button(label="Preempt & Rollback AI Leases")
        preempt.add_css_class("flx-amber")
        preempt.connect(
            "clicked",
            lambda _btn: call_uds_rpc(
                socket_path,
                "human.preempt",
                {"actor_id": "linux-gtk4", "reason": "gtk4 panel preempt"},
                locale=locale,
            ),
        )
        root.append(preempt)

        win.set_child(root)
        win.present()

    app.connect("activate", on_activate)
    return int(app.run([]))


def main() -> int:
    parser = argparse.ArgumentParser(description="flx Linux GTK4 / Headless control panel")
    parser.add_argument("--socket", default=os.environ.get("FLX_SOCKET", "/run/flx/flx.sock"))
    parser.add_argument("--theme", default="system", choices=THEME_IDS)
    parser.add_argument("--locale", default="system")
    parser.add_argument("--headless", action="store_true", help="Print status envelope to stdout")
    parser.add_argument("--dump-css", action="store_true", help="Emit resolved GTK4 CSS tokens")
    args = parser.parse_args()

    if args.dump_css:
        print(build_gtk_css(args.theme))
        return 0
    if args.headless:
        resp = call_uds_rpc(args.socket, "status", locale=args.locale)
        print(json.dumps(resp, ensure_ascii=False, indent=2))
        return 0
    return launch_gtk4_window(args.socket, args.theme, args.locale)


if __name__ == "__main__":
    raise SystemExit(main())
