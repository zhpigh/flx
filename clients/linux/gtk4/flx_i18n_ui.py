#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Unified 30-option UI translation & RTL direction helpers for Linux/FreeBSD GTK4.

Built-in tables contain strictly `zh-CN` and `en`. All other 27 languages resolve dynamically
from `flx_i18n_packs.get_cached_pack(locale)["v1"]` with 100% silent English fallback.
"""

from __future__ import annotations

from typing import Any, Dict, List, Optional

from flx_i18n_packs import (
    CONCRETE_LANGUAGE_SPECS,
    STANDARD_LANGUAGE_CODES,
    get_cached_pack,
    get_loading_language_code,
    normalize_concrete_code,
    normalize_standard_code,
)

RTL_CODES = frozenset(("ar", "fa", "he"))

# Native labels for the 30-option language dropdown (matches FLX_LANG_OPTS 1:1)
NATIVE_LABELS: Dict[str, str] = dict(CONCRETE_LANGUAGE_SPECS)


def is_rtl(locale: Optional[str]) -> bool:
    """Return True when the resolved locale uses Right-to-Left layout (ar / fa / he)."""
    canon = normalize_concrete_code(locale)
    pack = get_cached_pack(canon)
    if pack and pack.get("dir") == "rtl":
        return True
    return canon in RTL_CODES


def translate(zh: str, en: str, locale: Optional[str] = "en") -> str:
    """Resolve localized UI string across all 30 options with zero Chinese leaks."""
    canon = normalize_concrete_code(locale)
    if canon == "zh-CN":
        return zh
    if canon != "en":
        pack = get_cached_pack(canon)
        if pack and isinstance(pack.get("v1"), dict):
            hit = pack["v1"].get(zh)
            if isinstance(hit, str) and hit:
                return hit
    return en


def translate_fmt(zh: str, en: str, locale: Optional[str], *args: Any) -> str:
    """Resolve localized string and substitute positional `{0}`, `{1}`, ... placeholders."""
    out = translate(zh, en, locale)
    for idx, val in enumerate(args):
        out = out.replace(f"{{{idx}}}", str(val))
    return out


def system_option_label(locale: Optional[str] = "en") -> str:
    """Return localized label for the `system` option (never deprecated `跟随系统`)."""
    canon = normalize_concrete_code(locale)
    if canon == "zh-CN":
        return "系统"
    if canon != "en":
        pack = get_cached_pack(canon)
        if pack and isinstance(pack.get("system_label"), str) and pack["system_label"]:
            return pack["system_label"]
    return "System"


def build_language_selector_model(
    preference: str = "system",
    active_locale: str = "en",
) -> Dict[str, Any]:
    """Declarative 30-option language selector model with monochrome loading spinner state."""
    norm_pref = normalize_standard_code(preference)
    loading = get_loading_language_code()
    options: List[Dict[str, Any]] = []
    for code in STANDARD_LANGUAGE_CODES:
        label = system_option_label(active_locale) if code == "system" else NATIVE_LABELS.get(code, code)
        options.append({
            "code": code,
            "label": label,
            "selected": code == norm_pref,
            "rtl": code in RTL_CODES,
        })
    return {
        "preference": norm_pref,
        "active_locale": normalize_concrete_code(active_locale),
        "is_rtl": is_rtl(active_locale),
        "loading_code": loading,
        "show_spinner": loading is not None,
        "options": options,
    }


def apply_gtk_rtl(locale: Optional[str], gtk_module: Any) -> bool:
    """Apply `Gtk.TextDirection.RTL` or `LTR` globally on the active GTK4 process."""
    rtl = is_rtl(locale)
    if gtk_module is not None and hasattr(gtk_module, "Widget") and hasattr(gtk_module, "TextDirection"):
        direction = gtk_module.TextDirection.RTL if rtl else gtk_module.TextDirection.LTR
        gtk_module.Widget.set_default_direction(direction)
    return rtl
