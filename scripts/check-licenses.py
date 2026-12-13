#!/usr/bin/env python3
"""Zero-dependency SPDX license & supply-chain gate for flx.

Parses `cargo metadata --format-version 1` and verifies:
1. Every resolved crate has a license expression satisfying the permissive allowlist.
2. Zero copyleft / forbidden licenses (GPL, AGPL, LGPL, SSPL) are accepted.
3. Zero forbidden upstream proxy-core packages (mihomo, sing-box, clash-verge).
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from typing import List, Tuple

ALLOWED_LICENSES = {
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "MIT",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Zlib",
    "CDLA-Permissive-2.0",
    "BSL-1.0",
    "0BSD",
}

FORBIDDEN_LICENSE_RE = re.compile(r"\b(A?GPL|LGPL|SSPL)(?:-[0-9.]+)?(?:-only|-or-later)?\b", re.IGNORECASE)
FORBIDDEN_CRATES = {"mihomo", "sing-box", "sing_box", "clash-verge", "clash_verge", "clash"}


def tokenize_spdx(expr: str) -> List[str]:
    """Tokenize an SPDX license expression into parentheses, AND/OR, and license IDs."""
    # Normalize legacy `/` separators used by some older crates as OR
    normalized = expr.replace("/", " OR ")
    tokens: List[str] = []
    i = 0
    n = len(normalized)
    while i < n:
        ch = normalized[i]
        if ch.isspace():
            i += 1
            continue
        if ch in "()":
            tokens.append(ch)
            i += 1
            continue
        start = i
        while i < n and not normalized[i].isspace() and normalized[i] not in "()":
            i += 1
        word = normalized[start:i]
        # Merge `<LICENSE> WITH <EXCEPTION>` into a single license token
        if word == "WITH" and tokens:
            # Read exception token
            while i < n and normalized[i].isspace():
                i += 1
            exc_start = i
            while i < n and not normalized[i].isspace() and normalized[i] not in "()":
                i += 1
            exc = normalized[exc_start:i]
            tokens[-1] = f"{tokens[-1]} WITH {exc}"
        else:
            tokens.append(word)
    return tokens


class SpdxParser:
    """Recursive-descent SPDX expression evaluator against ALLOWED_LICENSES."""

    def __init__(self, tokens: List[str]) -> None:
        self.tokens = tokens
        self.pos = 0

    def peek(self) -> str | None:
        return self.tokens[self.pos] if self.pos < len(self.tokens) else None

    def consume(self) -> str:
        tok = self.tokens[self.pos]
        self.pos += 1
        return tok

    def parse_or(self) -> Tuple[bool, List[str]]:
        ok, rejected = self.parse_and()
        while self.peek() == "OR":
            self.consume()
            rhs_ok, rhs_rej = self.parse_and()
            if ok or rhs_ok:
                ok = True
                rejected = []
            else:
                rejected = rejected + rhs_rej
        return ok, rejected

    def parse_and(self) -> Tuple[bool, List[str]]:
        ok, rejected = self.parse_atom()
        while self.peek() == "AND":
            self.consume()
            rhs_ok, rhs_rej = self.parse_atom()
            ok = ok and rhs_ok
            rejected = rejected + rhs_rej
        return ok, rejected

    def parse_atom(self) -> Tuple[bool, List[str]]:
        tok = self.peek()
        if tok is None:
            return False, ["<empty>"]
        if tok == "(":
            self.consume()
            ok, rejected = self.parse_or()
            if self.peek() != ")":
                return False, ["<unclosed-paren>"]
            self.consume()
            return ok, rejected
        lic = self.consume()
        if FORBIDDEN_LICENSE_RE.search(lic):
            return False, [f"FORBIDDEN:{lic}"]
        if lic in ALLOWED_LICENSES:
            return True, []
        return False, [lic]


def evaluate_spdx(expr: str) -> Tuple[bool, List[str]]:
    """Return (is_allowed, rejected_tokens).

    An expression like `MIT OR Apache-2.0` is allowed if at least one OR-branch
    uses only allowlisted licenses. An expression like `GPL-3.0-only` or
    `MIT AND GPL-2.0` is strictly rejected.
    """
    if not expr or not expr.strip():
        return False, ["<missing-license>"]
    tokens = tokenize_spdx(expr.strip())
    if not tokens:
        return False, ["<empty>"]
    parser = SpdxParser(tokens)
    ok, rejected = parser.parse_or()
    if parser.peek() is not None:
        return False, [f"<unexpected:{parser.peek()}>"]
    return ok, rejected


def run_selftest() -> int:
    cases = [
        ("Apache-2.0", True),
        ("MIT OR Apache-2.0", True),
        ("(MIT OR Apache-2.0) AND Unicode-3.0", True),
        ("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT", True),
        ("BSD-3-Clause", True),
        ("GPL-3.0-only", False),
        ("AGPL-3.0-or-later", False),
        ("LGPL-2.1-only", False),
        ("SSPL-1.0", False),
        ("MIT AND GPL-3.0-only", False),
        ("MIT OR GPL-3.0-only", True),  # Dual-licensed: MIT branch satisfies permissive requirement
        ("GPL-3.0-only OR AGPL-3.0-only", False),
        ("MPL-2.0", False),
        ("", False),
    ]
    for expr, expected in cases:
        ok, rejected = evaluate_spdx(expr)
        if ok != expected:
            print(f"FAIL selftest: {expr!r} -> ok={ok} (expected {expected}), rejected={rejected}", file=sys.stderr)
            return 1
    print(f"PASS check-licenses.py --selftest ({len(cases)} SPDX cases verified)")
    return 0


def check_workspace() -> int:
    proc = subprocess.run(
        ["cargo", "metadata", "--format-version", "1"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        print(f"ERROR running cargo metadata:\n{proc.stderr}", file=sys.stderr)
        return proc.returncode

    meta = json.loads(proc.stdout)
    packages = meta.get("packages", [])
    violations: List[str] = []

    for pkg in packages:
        name = pkg.get("name", "<unknown>")
        version = pkg.get("version", "0.0.0")
        lic = pkg.get("license")
        lic_file = pkg.get("license_file")

        if name.lower() in FORBIDDEN_CRATES:
            violations.append(f"{name} {version}: forbidden upstream crate")
            continue

        if not lic:
            violations.append(f"{name} {version}: missing SPDX license field (license_file={lic_file})")
            continue

        ok, rejected = evaluate_spdx(lic)
        if not ok:
            violations.append(f"{name} {version}: disallowed license {lic!r} (rejected: {rejected})")

    if violations:
        print("LICENSE GATE FAILED:", file=sys.stderr)
        for v in violations:
            print(f"  - {v}", file=sys.stderr)
        return 1

    print(f"PASS license check ({len(packages)} resolved packages verified against Apache-2.0 permissive allowlist)")
    return 0


def main() -> int:
    if "--selftest" in sys.argv:
        return run_selftest()
    return check_workspace()


if __name__ == "__main__":
    raise SystemExit(main())
