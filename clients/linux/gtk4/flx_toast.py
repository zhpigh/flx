#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Logo-free Toast overlay for Linux/FreeBSD GTK4 (SSOT capsule / 14px multi-line).

Enforces:
- ZERO app icon or leading brand glyph (`has_logo = False`).
- Single-line toast renders as a capsule (`border-radius: 999px`).
- Multi-line toast (`\\n` or > 34 chars) renders as a `14px` rounded rectangle.
- Positioned bottom-end inside `Gtk.Overlay` with non-blocking click-through wrapper.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Dict, Optional


@dataclass(frozen=True)
class ToastSpec:
    message: str
    is_multiline: bool
    border_radius_px: int
    has_logo: bool = False
    duration_ms: int = 2400

    def to_dict(self) -> Dict[str, Any]:
        return {
            "message": self.message,
            "is_multiline": self.is_multiline,
            "border_radius_px": self.border_radius_px,
            "has_logo": False,
            "duration_ms": self.duration_ms,
        }


def build_toast_spec(message: str, duration_ms: int = 2400) -> ToastSpec:
    text = (message or "").strip()
    multiline = ("\n" in text) or (len(text) > 34)
    return ToastSpec(
        message=text,
        is_multiline=multiline,
        border_radius_px=14 if multiline else 999,
        has_logo=False,
        duration_ms=duration_ms,
    )


class FlxGtkToastOverlay:
    """Wraps a GTK4 stage widget in `Gtk.Overlay` with a logo-free capsule/14px Toast."""

    def __init__(self, gtk_module: Any, glib_module: Any, child: Any) -> None:
        self._gtk = gtk_module
        self._glib = glib_module
        self._timer_id: Optional[int] = None
        self.overlay = gtk_module.Overlay(child=child)
        self.overlay.set_hexpand(True)
        self.overlay.set_vexpand(True)

        self._label = gtk_module.Label(label="", wrap=True, max_width_chars=42)
        self._label.set_halign(gtk_module.Align.CENTER)
        self._box = gtk_module.Box(orientation=gtk_module.Orientation.HORIZONTAL, spacing=0)
        self._box.set_halign(gtk_module.Align.END)
        self._box.set_valign(gtk_module.Align.END)
        self._box.set_margin_end(18)
        self._box.set_margin_bottom(18)
        self._box.set_can_target(False)
        self._box.add_css_class("flx-toast")
        self._box.add_css_class("flx-toast-capsule")
        self._box.append(self._label)
        self._box.set_visible(False)
        self.overlay.add_overlay(self._box)

    def show(self, message: str, duration_ms: int = 2400) -> ToastSpec:
        spec = build_toast_spec(message, duration_ms)
        if not spec.message:
            return spec
        self._label.set_label(spec.message)
        if spec.is_multiline:
            self._box.remove_css_class("flx-toast-capsule")
            self._box.add_css_class("flx-toast-multiline")
        else:
            self._box.remove_css_class("flx-toast-multiline")
            self._box.add_css_class("flx-toast-capsule")
        self._box.set_visible(True)
        if self._timer_id is not None and self._glib is not None:
            self._glib.source_remove(self._timer_id)
            self._timer_id = None
        if self._glib is not None:
            self._timer_id = self._glib.timeout_add(spec.duration_ms, self._hide)
        return spec

    def _hide(self) -> bool:
        self._box.set_visible(False)
        self._timer_id = None
        return False
