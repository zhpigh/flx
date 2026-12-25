#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""30-option (`system` + 29 concrete languages) dynamic language pack loader for Linux/FreeBSD GTK4.

Built-in tables contain strictly `zh-CN` (`zh-Hans`) and `en`.
The other 27 languages load dynamically from `~/.config/flx/i18n/<lang>.json` or remote mirrors
with 100% silent English fallback on network/parse failure (zero error dialog/toast).
"""

from __future__ import annotations

import json
import os
import threading
import urllib.request
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple

STANDARD_LANGUAGE_CODES: Tuple[str, ...] = (
    "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
    "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
    "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el",
)

CONCRETE_LANGUAGE_SPECS: Tuple[Tuple[str, str], ...] = (
    ("zh-CN", "简体中文"), ("zh-TW", "繁體中文"), ("en", "English"), ("ja", "日本語"),
    ("ko", "한국어"), ("fr", "Français"), ("de", "Deutsch"), ("es", "Español"),
    ("pt", "Português"), ("it", "Italiano"), ("nl", "Nederlands"), ("ru", "Русский"),
    ("uk", "Українська"), ("pl", "Polski"), ("tr", "Türkçe"), ("ar", "العربية"),
    ("fa", "فارسی"), ("he", "עברית"), ("hi", "हिन्दी"), ("th", "ไทย"),
    ("vi", "Tiếng Việt"), ("id", "Bahasa Indonesia"), ("ms", "Bahasa Melayu"),
    ("sv", "Svenska"), ("da", "Dansk"), ("nb", "Norsk"), ("fi", "Suomi"),
    ("cs", "Čeština"), ("el", "Ελληνικά"),
)

BUILTIN_LOCALES = frozenset(("zh-CN", "en"))
DEFAULT_REMOTE_BASE_URLS: Tuple[str, ...] = (
    "https://raw.githubusercontent.com/zhpigh/flx/master/design/i18n/packs",
    "https://cdn.jsdelivr.net/gh/zhpigh/flx@master/design/i18n/packs",
)
_NON_ZH_PREFIXES = tuple(c for c, _ in CONCRETE_LANGUAGE_SPECS if not c.startswith("zh"))

_LOCK = threading.Lock()
_CACHE: Dict[str, Dict[str, Any]] = {}
_LOADING_CODE: Optional[str] = None
_GENERATION: int = 0
_CACHE_DIR_OVERRIDE: Optional[Path] = None
_BASE_URLS_OVERRIDE: Optional[Tuple[str, ...]] = None


def normalize_standard_code(raw: Optional[str]) -> str:
    if not raw or not raw.strip():
        return "system"
    norm = raw.strip().split(".")[0].split("@")[0].replace("_", "-").lower()
    if norm in ("system", "auto", "c", "posix"):
        return "system"
    if norm.startswith(("zh-hant", "zh-tw", "zh-hk", "zh-mo")):
        return "zh-TW"
    if norm == "zh" or norm.startswith(("zh-hans", "zh-cn", "zh-sg")):
        return "zh-CN"
    if norm == "no" or norm.startswith(("no-", "nn-")) or norm == "nn":
        return "nb"
    if norm == "iw" or norm.startswith("iw-"):
        return "he"
    if norm == "in" or norm.startswith("in-"):
        return "id"
    for pfx in _NON_ZH_PREFIXES:
        if norm == pfx or norm.startswith(f"{pfx}-"):
            return pfx
    return "system"


def normalize_concrete_code(raw: Optional[str]) -> str:
    std = normalize_standard_code(raw)
    return "en" if std == "system" else std


def is_builtin(code: str) -> bool:
    return normalize_concrete_code(code) in BUILTIN_LOCALES


def get_loading_language_code() -> Optional[str]:
    return _LOADING_CODE


def configure_for_tests(cache_dir: Optional[Path] = None, base_urls: Optional[Sequence[str]] = None) -> None:
    global _CACHE_DIR_OVERRIDE, _BASE_URLS_OVERRIDE, _LOADING_CODE, _GENERATION
    with _LOCK:
        _CACHE.clear()
        _CACHE_DIR_OVERRIDE = cache_dir
        _BASE_URLS_OVERRIDE = tuple(base_urls) if base_urls is not None else None
        _LOADING_CODE = None
        _GENERATION += 1


def cache_directory() -> Path:
    if _CACHE_DIR_OVERRIDE is not None:
        return _CACHE_DIR_OVERRIDE
    env = os.environ.get("FLX_I18N_CACHE_DIR", "").strip()
    if env:
        return Path(env)
    xdg = os.environ.get("XDG_CONFIG_HOME", "").strip()
    base = Path(xdg) if xdg else (Path.home() / ".config")
    return base / "flx" / "i18n"


def remote_base_urls() -> Tuple[str, ...]:
    if _BASE_URLS_OVERRIDE is not None:
        return _BASE_URLS_OVERRIDE
    env = os.environ.get("FLX_I18N_PACK_BASE_URL", "").strip()
    if env:
        return tuple(u.strip() for u in env.split(",") if u.strip())
    return DEFAULT_REMOTE_BASE_URLS


def parse_pack_bytes(raw: bytes, expected_code: str) -> Optional[Dict[str, Any]]:
    if not raw or len(raw) > 2 * 1024 * 1024:
        return None
    try:
        doc = json.loads(raw.decode("utf-8"))
    except Exception:
        return None
    if not isinstance(doc, dict):
        return None
    if normalize_concrete_code(str(doc.get("code", ""))) != expected_code:
        return None
    if not isinstance(doc.get("v1"), dict) or not doc["v1"]:
        return None
    return doc


def get_cached_pack(locale: str) -> Optional[Dict[str, Any]]:
    canon = normalize_concrete_code(locale)
    if canon in BUILTIN_LOCALES:
        return None
    with _LOCK:
        hit = _CACHE.get(canon)
    if hit is not None:
        return hit
    p = cache_directory() / f"{canon}.json"
    if p.is_file():
        try:
            doc = parse_pack_bytes(p.read_bytes(), canon)
            if doc is not None:
                with _LOCK:
                    _CACHE[canon] = doc
                return doc
        except Exception:
            return None
    return None


def fetch_pack_sync(locale: str, timeout: float = 8.0) -> bool:
    canon = normalize_concrete_code(locale)
    if canon in BUILTIN_LOCALES or get_cached_pack(canon) is not None:
        return True
    for base in remote_base_urls():
        url = f"{base.rstrip('/')}/{canon}.json"
        try:
            if url.startswith("file://"):
                raw = Path(url[7:]).read_bytes()
            else:
                with urllib.request.urlopen(url, timeout=timeout) as resp:
                    if getattr(resp, "status", 200) < 200 or getattr(resp, "status", 200) >= 300:
                        continue
                    raw = resp.read(2 * 1024 * 1024 + 1)
            doc = parse_pack_bytes(raw, canon)
            if doc is not None:
                cdir = cache_directory()
                cdir.mkdir(parents=True, exist_ok=True)
                tmp = cdir / f"{canon}.json.tmp"
                tmp.write_bytes(raw)
                tmp.replace(cdir / f"{canon}.json")
                with _LOCK:
                    _CACHE[canon] = doc
                return True
        except Exception:
            continue
    return False


def ensure_pack_async(locale: str, on_done: Optional[Callable[[bool], None]] = None) -> bool:
    global _LOADING_CODE, _GENERATION
    canon = normalize_concrete_code(locale)
    with _LOCK:
        _GENERATION += 1
        gen = _GENERATION
        if canon in BUILTIN_LOCALES or get_cached_pack(canon) is not None:
            _LOADING_CODE = None
            return False
        _LOADING_CODE = canon

    def _worker() -> None:
        global _LOADING_CODE
        ok = fetch_pack_sync(canon)
        with _LOCK:
            if _GENERATION != gen:
                return
            _LOADING_CODE = None
        if on_done is not None:
            on_done(ok)

    threading.Thread(target=_worker, daemon=True).start()
    return True
