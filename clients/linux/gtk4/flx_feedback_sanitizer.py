#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 35 parity local feedback sanitizer core (URI/PEM/known terms/unescape/percent-decode) and verify_clean."""

from __future__ import annotations

from typing import Dict, List, Optional, Sequence, Tuple

from flx_feedback_sanitizer_kv import (
    NODE_HOST_KV_KEYS,
    SENSITIVE_KV_KEYS,
    has_unredacted_auth_header,
    has_unredacted_sensitive_kv,
    has_unredacted_user_path,
    redact_auth_headers,
    redact_paths,
    redact_sensitive_kv,
)
from flx_feedback_sanitizer_tokens import (
    is_strict_placeholder,
    redact_tokens_ips_and_hosts,
    verify_token_chain,
)

MAX_SANITIZE_INPUT_CHARS = 8192
_HEX_CHARS = frozenset("0123456789abcdefABCDEF")


def _is_ascii_alpha(ch: str) -> bool:
    return ("a" <= ch <= "z") or ("A" <= ch <= "Z")


def _is_scheme_char(ch: str) -> bool:
    return _is_ascii_alpha(ch) or ("0" <= ch <= "9") or ch in "+-."


def strip_control_chars_bounded(s: str, max_chars: int) -> str:
    out: List[str] = []
    limit = max_chars * 2
    seen = 0
    for ch in s:
        if seen >= limit or len(out) >= max_chars:
            break
        seen += 1
        code = ord(ch)
        is_ctrl = code < 0x20 or (0x7F <= code <= 0x9F)
        if ch in ("\n", "\t") or not is_ctrl:
            out.append(ch)
    return "".join(out)


def unescape_json_strings(s: str) -> str:
    out: List[str] = []
    i = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if ch == "\\" and i + 1 < n:
            nxt = s[i + 1]
            if nxt in ("\\", "/", '"'):
                out.append(nxt)
                i += 2
                continue
            if nxt == "t":
                out.append("\t")
                i += 2
                continue
            if nxt == "n":
                out.append("\n")
                i += 2
                continue
            if nxt == "r":
                out.append("\r")
                i += 2
                continue
            if nxt == "u" and i + 5 < n:
                hx = s[i + 2 : i + 6]
                if all(c in _HEX_CHARS for c in hx):
                    out.append(chr(int(hx, 16)))
                    i += 6
                    continue
        out.append(ch)
        i += 1
    return "".join(out)


def _percent_decode_once(s: str) -> str:
    raw = s.encode("utf-8")
    out = bytearray()
    i = 0
    n = len(raw)
    while i < n:
        if raw[i] == 0x25 and i + 2 < n:
            h1, h2 = chr(raw[i + 1]), chr(raw[i + 2])
            if h1 in _HEX_CHARS and h2 in _HEX_CHARS:
                val = int(h1 + h2, 16)
                if val < 0x80 and (val >= 0x20 or val in (0x09, 0x0A)):
                    out.append(val)
                    i += 3
                    continue
        out.append(raw[i])
        i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        return s


def percent_decode_bounded(s: str, rounds: int = 2) -> str:
    cur = s
    for _ in range(rounds):
        nxt = _percent_decode_once(cur)
        if nxt == cur:
            break
        cur = nxt
    return cur


def _redact_pem_blocks(s: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    pos = 0
    n = len(s)
    low = s.lower()
    while pos < n:
        start = low.find("-----begin ", pos)
        if start < 0:
            out.append(s[pos:])
            break
        out.append(s[pos:start])
        end_m = low.find("-----end ", start)
        if end_m >= 0:
            tail_start = end_m + 9
            nl = s.find("-----\n", tail_start)
            plain = s.find("-----", tail_start)
            if nl >= 0:
                pos = nl + 6
            elif plain >= 0:
                pos = plain + 5
            else:
                pos = n
        else:
            pos = n
        out.append("[REDACTED_PRIVATE_KEY]")
        counters["secrets"] += 1
    return "".join(out)


def _match_encoded_token(low: str, pos: int, opts: Tuple[str, ...]) -> int:
    for pat in opts:
        if low.startswith(pat, pos):
            return len(pat)
    return 0


def _match_uri_scheme(s: str, low: str, start: int) -> Optional[Tuple[int, int]]:
    n = len(s)
    if start >= n or not _is_ascii_alpha(s[start]):
        return None
    slen = 1
    while start + slen < n and slen < 32 and _is_scheme_char(s[start + slen]):
        slen += 1
    pos = start + slen
    d1 = _match_encoded_token(low, pos, (":", "%3a", "%253a"))
    if not d1:
        return None
    pos += d1
    d2 = _match_encoded_token(low, pos, ("/", "%2f", "%252f"))
    if not d2:
        return None
    pos += d2
    d3 = _match_encoded_token(low, pos, ("/", "%2f", "%252f"))
    if not d3:
        return None
    return slen, pos + d3


def _scan_uri_end(s: str, start: int) -> int:
    i = start
    n = len(s)
    while i < n:
        ch = s[i]
        if ch.isspace() or ch in "\"'<>)]};":
            break
        if ch == ",":
            if i + 1 >= n or s[i + 1].isspace() or s[i + 1] in "\"')]}":
                break
        i += 1
    return i


def _redact_urls_and_proxy_uris(s: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    low = s.lower()
    i = 0
    n = len(s)
    while i < n:
        prev_scheme = i > 0 and _is_scheme_char(s[i - 1])
        m = None if prev_scheme else _match_uri_scheme(s, low, i)
        if m is not None:
            slen, sep_end = m
            end = _scan_uri_end(s, sep_end)
            scheme = low[i : i + slen]
            decoded = percent_decode_bounded(s[i:end], 2).lower()
            if scheme not in ("http", "https"):
                tag = "[REDACTED_PROXY_URI]"
            elif any(k in decoded for k in ("token=", "secret=", "subscribe", "/sub", "@")):
                tag = "[REDACTED_SUB_URL]"
            else:
                tag = "[REDACTED_URL]"
            out.append(tag)
            counters["urls"] += 1
            i = end
        else:
            out.append(s[i])
            i += 1
    return "".join(out)


def _replace_ascii_icase(s: str, needle: str, repl: str) -> Tuple[str, int]:
    low_s = s.lower()
    low_n = needle.lower()
    if len(low_s) != len(s) or not low_n:
        hits = s.count(needle)
        return (s.replace(needle, repl), hits) if hits else (s, 0)
    out: List[str] = []
    pos = 0
    hits = 0
    nlen = len(low_n)
    while pos < len(s):
        idx = low_s.find(low_n, pos)
        if idx < 0:
            out.append(s[pos:])
            break
        out.append(s[pos:idx])
        out.append(repl)
        hits += 1
        pos = idx + nlen
    return "".join(out), hits


def _redact_known_terms(s: str, terms: Sequence[str], counters: Dict[str, int]) -> str:
    cleaned = sorted({t.strip() for t in terms if t and len(t.strip()) >= 3}, key=len, reverse=True)
    cur = s
    for term in cleaned:
        is_url = "://" in term
        repl = "[REDACTED_SUB_URL]" if is_url else "[REDACTED_NODE_HOST]"
        cur, hits = _replace_ascii_icase(cur, term, repl)
        if hits:
            counters["urls" if is_url else "ips"] += hits
    return cur


def sanitize_text(
    raw: str,
    known_hosts: Sequence[str] = (),
    max_chars: int = 500,
) -> Tuple[str, Dict[str, int], Optional[str]]:
    counters = {"urls": 0, "secrets": 0, "paths": 0, "ips": 0}
    scan_cap = min(MAX_SANITIZE_INPUT_CHARS, max(512, max_chars * 4))
    text = strip_control_chars_bounded(raw or "", scan_cap)
    text = _redact_pem_blocks(text, counters)
    text = _redact_urls_and_proxy_uris(text, counters)
    text = _redact_known_terms(text, known_hosts, counters)
    text = redact_auth_headers(text, counters)
    text = redact_sensitive_kv(text, SENSITIVE_KV_KEYS, "[REDACTED_SECRET]", "secrets", counters)
    text = redact_sensitive_kv(text, NODE_HOST_KV_KEYS, "[REDACTED_NODE_HOST]", "ips", counters)
    text = redact_paths(text, counters)
    text = redact_tokens_ips_and_hosts(text, counters)
    if len(text) > max_chars:
        text = text[:max_chars]
    err = verify_clean(text, known_hosts)
    return text, counters, err


def verify_clean(serialized: str, known_hosts: Sequence[str] = ()) -> Optional[str]:
    unescaped = unescape_json_strings(serialized or "")
    decoded = percent_decode_bounded(unescaped, 2)
    err = _verify_surface(unescaped, known_hosts)
    if err is not None:
        return err
    if decoded != unescaped:
        return _verify_surface(decoded, known_hosts)
    return None


def _verify_surface(surface: str, known_hosts: Sequence[str]) -> Optional[str]:
    low = surface.lower()
    if "://" in low:
        return "unredacted URI scheme detected"
    if "?token=" in low or "&token=" in low:
        return "unredacted query token parameter detected"
    if "-----begin " in low:
        return "unredacted PEM key block detected"
    if has_unredacted_auth_header(surface):
        return "unredacted Bearer/Basic auth detected"
    if has_unredacted_sensitive_kv(surface):
        return "unredacted sensitive key-value detected"
    if has_unredacted_user_path(surface):
        return "unredacted local user home path detected"
    for term in known_hosts:
        t = (term or "").strip()
        if len(t) >= 4 and t.lower() in low:
            return "known sensitive term remained in payload"
    buf: List[str] = []
    for ch in surface:
        if ch.isspace() or ord(ch) >= 128 or ch in "\"',;&":
            if buf:
                err = verify_token_chain("".join(buf))
                if err is not None:
                    return err
                buf.clear()
        else:
            buf.append(ch)
    if buf:
        return verify_token_chain("".join(buf))
    return None


__all__ = ["is_strict_placeholder", "sanitize_text", "verify_clean"]
