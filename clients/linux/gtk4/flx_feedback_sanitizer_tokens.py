#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 35 parity token/IPv4/IPv6/host/key/JWT/UUID redactors and token-chain verifier."""

from __future__ import annotations

import ipaddress
from typing import Dict, List, Optional, Tuple

SECRET_TOKEN_PREFIXES: Tuple[str, ...] = (
    "ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "AKIA",
)

_COMMON_TLDS = frozenset({
    "com", "net", "org", "io", "co", "edu", "gov", "mil", "int", "info", "biz", "name",
    "pro", "xyz", "top", "vip", "icu", "club", "site", "online", "store", "tech", "app",
    "dev", "cloud", "network", "systems", "services", "link", "click", "one", "me", "tv",
    "cc", "gg", "ai", "ws", "pw", "to", "in", "cn", "hk", "tw", "jp", "kr", "sg", "us",
    "uk", "de", "fr", "nl", "ca", "au", "ru", "eu", "ch", "se", "it", "es", "pl", "br",
    "tr", "id", "vn", "th", "my", "ph", "nz", "ie", "at", "be", "dk", "fi", "no", "cz",
    "pt", "mx", "ar", "cl", "za", "il", "ae", "sa", "example", "local", "localhost",
    "internal", "lan", "home", "corp", "intranet", "private", "arpa", "onion", "test",
    "invalid", "mesh",
})

_SAFE_FILE_EXTS = frozenset({
    "rs", "json", "jsonl", "toml", "yaml", "yml", "txt", "md", "log", "sock", "token", "bak",
    "tmp", "lock", "py", "js", "ts", "swift", "cpp", "java", "css", "html", "xml", "csv",
    "ini", "cfg", "conf", "exe", "dmg", "pkg", "deb", "rpm", "zip", "tar", "gz", "png",
    "jpg", "svg", "pdf", "so", "dylib", "dll",
})

_HEX_CHARS = frozenset("0123456789abcdefABCDEF")
_B64URL_CHARS = frozenset("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/_-")


def _is_ascii_alpha(ch: str) -> bool:
    return ("a" <= ch <= "z") or ("A" <= ch <= "Z")


def _is_ascii_alnum(ch: str) -> bool:
    return _is_ascii_alpha(ch) or ("0" <= ch <= "9")


def is_strict_placeholder(s: str) -> bool:
    if not (s.startswith("[REDACTED_") and s.endswith("]") and len(s) > 11):
        return False
    inner = s[10:-1]
    has_upper = False
    for ch in inner:
        if "A" <= ch <= "Z":
            has_upper = True
        elif not (("0" <= ch <= "9") or ch == "_"):
            return False
    return has_upper


def has_secret_token_prefix(tok: str) -> bool:
    return any(tok.startswith(p) and len(tok) >= len(p) + 6 for p in SECRET_TOKEN_PREFIXES)


def is_wg_base64_key(tok: str) -> bool:
    if len(tok) == 44 and tok[43] == "=":
        return all(c in _B64URL_CHARS for c in tok[:43])
    if len(tok) == 43 and all(c in _B64URL_CHARS for c in tok):
        if "-" not in tok and "_" not in tok:
            return True
        has_up = any("A" <= c <= "Z" for c in tok)
        has_lo = any("a" <= c <= "z" for c in tok)
        return has_up and has_lo
    return False


def is_jwt_token(tok: str) -> bool:
    if not tok.startswith("eyJ") or len(tok) < 30:
        return False
    parts = tok.split(".")
    return len(parts) == 3 and len(parts[0]) >= 10 and len(parts[1]) >= 10 and len(parts[2]) >= 6


def is_uuid_token(tok: str) -> bool:
    if len(tok) != 36 or tok[8] != "-" or tok[13] != "-" or tok[18] != "-" or tok[23] != "-":
        return False
    return all(i in (8, 13, 18, 23) or ch in _HEX_CHARS for i, ch in enumerate(tok))


def is_non_loopback_ipv4(tok: str) -> bool:
    if "/" in tok:
        addr, mask = tok.split("/", 1)
        mask_c = mask.rstrip(".")
        if not mask_c.isdigit() or int(mask_c) > 32:
            return False
        base = addr
    else:
        base = tok.split(":", 1)[0]
    try:
        ip = ipaddress.IPv4Address(base.rstrip("."))
    except ValueError:
        return False
    return not ip.is_loopback and not ip.is_unspecified


def is_non_loopback_ipv6(tok: str) -> bool:
    if tok.startswith("["):
        close = tok.find("]")
        if close <= 1:
            return False
        cand = tok[1:close]
    elif "/" in tok:
        addr, mask = tok.split("/", 1)
        mask_c = mask.rstrip(".")
        if not mask_c.isdigit() or int(mask_c) > 128:
            return False
        cand = addr
    else:
        cand = tok
    if "%" in cand:
        cand = cand.split("%", 1)[0]
    cand = cand.rstrip(".")
    if ":" not in cand:
        return False
    try:
        ip = ipaddress.IPv6Address(cand)
    except ValueError:
        return False
    return not ip.is_loopback and not ip.is_unspecified


def _is_valid_hostname_labels(host: str) -> bool:
    if "." not in host or not any(_is_ascii_alpha(c) for c in host):
        return False
    labels = host.split(".")
    if len(labels) < 2:
        return False
    for lbl in labels:
        if not lbl or len(lbl) > 63:
            return False
        if not (_is_ascii_alnum(lbl[0]) and _is_ascii_alnum(lbl[-1])):
            return False
        if not all(_is_ascii_alnum(c) or c == "-" for c in lbl):
            return False
    last = labels[-1]
    return len(last) >= 2 and all(_is_ascii_alpha(c) for c in last)


def is_non_loopback_host_port(tok: str) -> bool:
    if ":" not in tok:
        return False
    raw_host, port_str = tok.rsplit(":", 1)
    p_clean = port_str.rstrip(".")
    if not p_clean.isdigit():
        return False
    port = int(p_clean)
    host = raw_host.rstrip(".")
    if port <= 0 or port > 65535 or not host or host.lower() == "localhost" or host == "127.0.0.1":
        return False
    if host.rsplit(".", 1)[-1].lower() in _SAFE_FILE_EXTS:
        return False
    return _is_valid_hostname_labels(host)


def is_bare_non_loopback_hostname(tok: str) -> bool:
    host = tok.rstrip(".")
    if len(host) < 4 or len(host) > 253 or host.lower() == "localhost":
        return False
    if not _is_valid_hostname_labels(host):
        return False
    labels = host.split(".")
    tld = labels[-1].lower()
    if tld in _SAFE_FILE_EXTS:
        return False
    if tld in _COMMON_TLDS:
        return True
    return len(labels) >= 3 and 2 <= len(tld) <= 12 and all(_is_ascii_alpha(c) for c in tld)


def _transform_atomic(tok: str, counters: Dict[str, int]) -> str:
    clean = tok.rstrip(".")
    if is_strict_placeholder(clean):
        return tok
    if has_secret_token_prefix(clean) or is_jwt_token(clean):
        counters["secrets"] += 1
        return "[REDACTED_TOKEN]"
    if is_wg_base64_key(clean):
        counters["secrets"] += 1
        return "[REDACTED_WG_KEY]"
    if is_uuid_token(clean):
        counters["secrets"] += 1
        return "[REDACTED_UUID]"
    if is_non_loopback_ipv4(tok):
        counters["ips"] += 1
        return "[REDACTED_IP]"
    if is_non_loopback_ipv6(tok):
        counters["ips"] += 1
        return "[REDACTED_IPV6]"
    if is_non_loopback_host_port(tok):
        counters["ips"] += 1
        return "[REDACTED_HOST_PORT]"
    if is_bare_non_loopback_hostname(tok):
        counters["ips"] += 1
        return "[REDACTED_HOST]"
    return tok


def _transform_token(tok: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    rest = tok
    while True:
        dot_trim = rest.rstrip(".")
        if is_strict_placeholder(dot_trim) or is_wg_base64_key(dot_trim):
            out.append(_transform_atomic(rest, counters))
            break
        if "=" in rest:
            lhs, rhs = rest.split("=", 1)
            out.append(_transform_atomic(lhs, counters))
            out.append("=")
            rest = rhs
        else:
            out.append(_transform_atomic(rest, counters))
            break
    return "".join(out)


def redact_tokens_ips_and_hosts(s: str, counters: Dict[str, int]) -> str:
    out: List[str] = []
    buf: List[str] = []
    for ch in s:
        if ch.isspace() or ord(ch) >= 128 or ch in "\"',;&(){}<>":
            if buf:
                out.append(_transform_token("".join(buf), counters))
                buf.clear()
            out.append(ch)
        else:
            buf.append(ch)
    if buf:
        out.append(_transform_token("".join(buf), counters))
    return "".join(out)


def verify_token_chain(raw_tok: str) -> Optional[str]:
    rest = raw_tok.strip("\"',;(){}<>")
    while rest:
        dot_trim = rest.rstrip(".")
        if is_strict_placeholder(dot_trim):
            return None
        if is_wg_base64_key(dot_trim):
            return "unredacted WireGuard key detected"
        if "=" in rest:
            lhs, rhs = rest.split("=", 1)
            err = _verify_atomic(lhs)
            if err is not None:
                return err
            rest = rhs
        else:
            return _verify_atomic(rest)
    return None


def _verify_atomic(raw_seg: str) -> Optional[str]:
    seg = raw_seg.strip("\"',;(){}<>")
    if not seg or is_strict_placeholder(seg.rstrip(".")):
        return None
    if seg.startswith("[REDACTED_"):
        close = seg.find("]")
        if close > 0 and is_strict_placeholder(seg[: close + 1]):
            seg = seg[close + 1 :]
    if not seg:
        return None
    if is_non_loopback_ipv6(seg):
        return "unredacted IPv6 detected"
    tok = seg.strip("[]")
    if not tok:
        return None
    clean = tok.rstrip(".")
    if is_non_loopback_ipv4(tok) or is_non_loopback_ipv6(tok):
        return "unredacted IP or CIDR detected"
    if is_non_loopback_host_port(tok) or is_bare_non_loopback_hostname(tok):
        return "unredacted hostname detected"
    if has_secret_token_prefix(clean) or is_wg_base64_key(clean) or is_jwt_token(clean) or is_uuid_token(clean):
        return "unredacted key, UUID, or secret token detected"
    return None
