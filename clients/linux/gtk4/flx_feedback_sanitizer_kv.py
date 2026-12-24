#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 35 parity Auth-header, KV-secret/node-host, and case-insensitive user-path helpers."""

from __future__ import annotations

from typing import Dict, List, Optional, Sequence, Tuple

from flx_feedback_sanitizer_tokens import is_strict_placeholder

SENSITIVE_KV_KEYS: Tuple[str, ...] = (
    "encryption_key", "preshared_key", "shared_secret", "client_secret", "session_token",
    "refresh_token", "presharedkey", "access_token", "signing_key", "private_key",
    "credentials", "authorization", "privatekey", "secret_key", "access_key",
    "credential", "auth_token", "set-cookie", "x-api-key", "id_token",
    "password", "api_key", "apikey", "passwd", "secret",
    "cookie", "token", "uuid", "pass", "auth", "pwd", "psk", "jwt", "key",
)

NODE_HOST_KV_KEYS: Tuple[str, ...] = (
    "destination", "proxy_host", "server_name", "peer_host", "hostname",
    "endpoint", "upstream", "address", "server", "remote",
    "target", "dest", "host", "peer", "addr", "sni", "dst",
)


def _is_ascii_alpha(ch: str) -> bool:
    return ("a" <= ch <= "z") or ("A" <= ch <= "Z")


def _prev_is_ident(s: str, i: int) -> bool:
    return i > 0 and (_is_ascii_alpha(s[i - 1]) or ("0" <= s[i - 1] <= "9") or s[i - 1] == "_")


def _scan_value_end(s: str, start: int) -> int:
    i = start
    depth = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if ch == "[":
            depth += 1
        elif ch == "]":
            if depth == 0:
                break
            depth -= 1
        elif ch.isspace() or ch in ",;&\"')}":
            break
        i += 1
    return i


def _scan_kv_value_end(s: str, start: int) -> int:
    if start < len(s) and s[start] in ('"', "'"):
        q = s[start]
        close = s.find(q, start + 1)
        return close + 1 if close >= 0 else len(s)
    return _scan_value_end(s, start)


def _match_auth_prefix(low: str, i: int) -> Optional[int]:
    if low.startswith("bearer", i):
        base = 6
    elif low.startswith("basic", i):
        base = 5
    else:
        return None
    p = i + base
    while p < len(low) and low[p] in (" ", "\t"):
        p += 1
    return p if p > i + base else None


def _match_kv_prefix(low: str, i: int, keys: Sequence[str]) -> Optional[Tuple[int, int]]:
    n = len(low)
    for key in keys:
        if low.startswith(key, i):
            p = i + len(key)
            if p < n and low[p] in ('"', "'"):
                p += 1
            while p < n and low[p] in (" ", "\t"):
                p += 1
            if p < n and low[p] in ("=", ":"):
                p += 1
                while p < n and low[p] in (" ", "\t"):
                    p += 1
                return len(key), p
    return None


def redact_auth_headers(s: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    low = s.lower()
    i = 0
    n = len(s)
    while i < n:
        if not _prev_is_ident(s, i):
            val_start = _match_auth_prefix(low, i)
            if val_start is not None:
                end = _scan_value_end(s, val_start)
                val = s[val_start:end]
                if val and not is_strict_placeholder(val):
                    out.append("[REDACTED_AUTH]")
                    counters["secrets"] += 1
                    i = end
                    continue
        out.append(s[i])
        i += 1
    return "".join(out)


def has_unredacted_auth_header(s: str) -> bool:
    low = s.lower()
    for i in range(len(s)):
        if not _prev_is_ident(s, i):
            val_start = _match_auth_prefix(low, i)
            if val_start is not None:
                end = _scan_value_end(s, val_start)
                val = s[val_start:end]
                if val and not is_strict_placeholder(val):
                    return True
    return False


def redact_sensitive_kv(s: str, keys: Sequence[str], tag: str, bucket: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    low = s.lower()
    i = 0
    n = len(s)
    while i < n:
        if not _prev_is_ident(s, i):
            m = _match_kv_prefix(low, i, keys)
            if m is not None:
                klen, sep_end = m
                val_end = _scan_kv_value_end(s, sep_end)
                val_raw = s[sep_end:val_end].strip().strip("\"'")
                if val_raw and not is_strict_placeholder(val_raw):
                    out.append(s[i : i + klen] + "=" + tag)
                    counters[bucket] += 1
                    i = val_end
                    continue
        out.append(s[i])
        i += 1
    return "".join(out)


def has_unredacted_sensitive_kv(s: str) -> bool:
    low = s.lower()
    for keys in (SENSITIVE_KV_KEYS, NODE_HOST_KV_KEYS):
        for i in range(len(s)):
            if not _prev_is_ident(s, i):
                m = _match_kv_prefix(low, i, keys)
                if m is not None:
                    val_end = _scan_kv_value_end(s, m[1])
                    val_raw = s[m[1] : val_end].strip().strip("\"'")
                    if val_raw and not is_strict_placeholder(val_raw):
                        return True
    return False


def _match_user_dir_prefix_len(low: str, i: int) -> int:
    if low.startswith("/users/", i):
        return 7
    if low.startswith("/home/", i):
        return 6
    if i + 11 <= len(low) and _is_ascii_alpha(low[i]) and low[i + 1] == ":" and low.startswith("\\\\users\\\\", i + 2):
        return 11
    if i + 9 <= len(low) and _is_ascii_alpha(low[i]) and low[i + 1] == ":" and (
        low.startswith("\\users\\", i + 2) or low.startswith("/users/", i + 2)
    ):
        return 9
    return 0


def redact_paths(s: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    low = s.lower()
    i = 0
    n = len(s)
    while i < n:
        plen = _match_user_dir_prefix_len(low, i)
        if plen:
            prefix = s[i : i + plen]
            after = i + plen
            if s.startswith("[REDACTED_USER]", after):
                out.append(prefix + "[REDACTED_USER]")
                i = after + 15
                continue
            u_end = after
            while u_end < n and not s[u_end].isspace() and s[u_end] not in "/\\\"',;)]}":
                u_end += 1
            out.append(prefix)
            if u_end > after:
                out.append("[REDACTED_USER]")
                counters["paths"] += 1
                i = u_end
            else:
                i = after
            continue
        out.append(s[i])
        i += 1
    return "".join(out)


def has_unredacted_user_path(s: str) -> bool:
    low = s.lower()
    i = 0
    n = len(s)
    while i < n:
        plen = _match_user_dir_prefix_len(low, i)
        if plen:
            after = i + plen
            if s.startswith("[REDACTED_USER]", after):
                i = after + 15
                continue
            return True
        i += 1
    return False
