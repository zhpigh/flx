#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Pack verbatim official third-party brand mono SVGs (@lobehub/icons-static-svg@1.107.0, MIT)
into a compact LZMA binary vector table (clients/macos/scripts/brand-icons-mono.lzma).

Zero AI hand-drawn SVGs or letter-box placeholders: every path is mathematically parsed
from upstream official 24x24 mono/*.svg assets, preserving root/path fill-rule (evenodd)
and per-path fill-opacity (e.g. doubao.svg).

Usage:
  python3 clients/macos/scripts/pack-brand-icons.py --src-dir <third-party-brands-dir>
"""

from __future__ import annotations

import argparse
import json
import lzma
import math
import re
import struct
import sys
from pathlib import Path
from typing import List, Tuple

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "scripts" / "brand-icons-mono.lzma"

CORE_BRAND_IDS: Tuple[str, ...] = (
    "antigravity",
    "anthropic",
    "apple",
    "claude",
    "claudecode",
    "codex",
    "cursor",
    "deepseek",
    "doubao",
    "gemini",
    "geminicli",
    "githubcopilot",
    "lmstudio",
    "mcp",
    "ollama",
    "omlx",
    "openai",
    "openclaw",
    "opencode",
    "qwen",
)

NUM_RE = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def arc_to_cubics(
    x1: float, y1: float, rx: float, ry: float, phi_deg: float, fa: int, fs: int, x2: float, y2: float
) -> List[Tuple]:
    if rx == 0.0 or ry == 0.0 or (x1 == x2 and y1 == y2):
        return [("L", x2, y2)]
    rx, ry = abs(rx), abs(ry)
    phi = math.radians(phi_deg % 360.0)
    cp, sp = math.cos(phi), math.sin(phi)
    dx2, dy2 = (x1 - x2) * 0.5, (y1 - y2) * 0.5
    x1p = cp * dx2 + sp * dy2
    y1p = -sp * dx2 + cp * dy2
    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1.0:
        s = math.sqrt(lam)
        rx *= s
        ry *= s
    num = max(0.0, rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p)
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    coef = math.sqrt(num / den) if den > 1e-12 else 0.0
    if fa == fs:
        coef = -coef
    cxp = coef * (rx * y1p / ry)
    cyp = coef * (-ry * x1p / rx)
    cx = cp * cxp - sp * cyp + (x1 + x2) * 0.5
    cy = sp * cxp + cp * cyp + (y1 + y2) * 0.5

    def vec_angle(ux: float, uy: float, vx: float, vy: float) -> float:
        dot = ux * vx + uy * vy
        nrm = math.hypot(ux, uy) * math.hypot(vx, vy)
        ang = math.acos(max(-1.0, min(1.0, dot / nrm))) if nrm > 1e-12 else 0.0
        return -ang if (ux * vy - uy * vx) < 0.0 else ang

    t1 = vec_angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    dt = vec_angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    if fs == 0 and dt > 0.0:
        dt -= 2.0 * math.pi
    if fs == 1 and dt < 0.0:
        dt += 2.0 * math.pi
    segs = max(1, int(math.ceil(abs(dt) / (math.pi * 0.5))))
    delta = dt / segs
    alpha = (4.0 / 3.0) * math.tan(delta * 0.25)

    def tx(px: float, py: float) -> Tuple[float, float]:
        return (cp * rx * px - sp * ry * py + cx, sp * rx * px + cp * ry * py + cy)

    out: List[Tuple] = []
    for idx in range(segs):
        a1 = t1 + idx * delta
        a2 = a1 + delta
        c1, s1 = math.cos(a1), math.sin(a1)
        c2, s2 = math.cos(a2), math.sin(a2)
        q1 = tx(c1 - alpha * s1, s1 + alpha * c1)
        q2 = tx(c2 + alpha * s2, s2 - alpha * c2)
        qe = tx(c2, s2)
        out.append(("C", q1[0], q1[1], q2[0], q2[1], qe[0], qe[1]))
    return out


def parse_svg_d(d: str) -> List[Tuple]:
    i, n = 0, len(d)
    cx = cy = sx = sy = 0.0
    last_c2x = last_c2y = last_q1x = last_q1y = 0.0
    last_cmd = ""
    cmd = ""
    ops: List[Tuple] = []

    def skip_ws() -> None:
        nonlocal i
        while i < n and d[i] in " \t\r\n,":
            i += 1

    def nf() -> float:
        nonlocal i
        skip_ws()
        m = NUM_RE.match(d, i)
        if not m:
            raise ValueError(f"Expected number at {i}: {d[i : i + 20]!r}")
        i = m.end()
        return float(m.group(0))

    def nflag() -> int:
        nonlocal i
        skip_ws()
        if i >= n or d[i] not in "01":
            raise ValueError(f"Expected arc flag at {i}: {d[i : i + 20]!r}")
        v = int(d[i])
        i += 1
        return v

    while True:
        skip_ws()
        if i >= n:
            break
        if d[i].isalpha():
            cmd = d[i]
            i += 1
        elif cmd == "M":
            cmd = "L"
        elif cmd == "m":
            cmd = "l"

        if cmd in ("M", "m"):
            x, y = nf(), nf()
            if cmd == "m":
                x += cx
                y += cy
            cx = sx = x
            cy = sy = y
            ops.append(("M", cx, cy))
        elif cmd in ("L", "l"):
            x, y = nf(), nf()
            if cmd == "l":
                x += cx
                y += cy
            cx, cy = x, y
            ops.append(("L", cx, cy))
        elif cmd in ("H", "h"):
            x = nf()
            cx = cx + x if cmd == "h" else x
            ops.append(("L", cx, cy))
        elif cmd in ("V", "v"):
            y = nf()
            cy = cy + y if cmd == "v" else y
            ops.append(("L", cx, cy))
        elif cmd in ("C", "c"):
            x1, y1, x2, y2, x, y = nf(), nf(), nf(), nf(), nf(), nf()
            if cmd == "c":
                x1 += cx
                y1 += cy
                x2 += cx
                y2 += cy
                x += cx
                y += cy
            ops.append(("C", x1, y1, x2, y2, x, y))
            last_c2x, last_c2y = x2, y2
            cx, cy = x, y
        elif cmd in ("S", "s"):
            x2, y2, x, y = nf(), nf(), nf(), nf()
            if cmd == "s":
                x2 += cx
                y2 += cy
                x += cx
                y += cy
            if last_cmd in ("C", "c", "S", "s"):
                x1, y1 = 2.0 * cx - last_c2x, 2.0 * cy - last_c2y
            else:
                x1, y1 = cx, cy
            ops.append(("C", x1, y1, x2, y2, x, y))
            last_c2x, last_c2y = x2, y2
            cx, cy = x, y
        elif cmd in ("Q", "q"):
            x1, y1, x, y = nf(), nf(), nf(), nf()
            if cmd == "q":
                x1 += cx
                y1 += cy
                x += cx
                y += cy
            ops.append(("Q", x1, y1, x, y))
            last_q1x, last_q1y = x1, y1
            cx, cy = x, y
        elif cmd in ("T", "t"):
            x, y = nf(), nf()
            if cmd == "t":
                x += cx
                y += cy
            if last_cmd in ("Q", "q", "T", "t"):
                x1, y1 = 2.0 * cx - last_q1x, 2.0 * cy - last_q1y
            else:
                x1, y1 = cx, cy
            ops.append(("Q", x1, y1, x, y))
            last_q1x, last_q1y = x1, y1
            cx, cy = x, y
        elif cmd in ("A", "a"):
            rx, ry, rot, fa, fs, x, y = nf(), nf(), nf(), nflag(), nflag(), nf(), nf()
            if cmd == "a":
                x += cx
                y += cy
            ops.extend(arc_to_cubics(cx, cy, rx, ry, rot, fa, fs, x, y))
            cx, cy = x, y
        elif cmd in ("Z", "z"):
            ops.append(("Z",))
            cx, cy = sx, sy
        else:
            raise ValueError(f"Unsupported SVG path command: {cmd!r}")
        last_cmd = cmd
    return ops


def q8(v: float) -> int:
    return max(0, min(255, int(round((v + 2.0) * 9.0))))


def pack_from_dir(src_dir: Path) -> bytes:
    manifest = json.loads((src_dir / "manifest.json").read_text(encoding="utf-8"))
    brands = manifest["brands"]
    buf = bytearray()
    buf += struct.pack("<H", len(CORE_BRAND_IDS))
    for bid in CORE_BRAND_IDS:
        svg = (src_dir / brands[bid]["mono"]).read_text(encoding="utf-8")
        root_even_odd = 1 if re.search(r'<svg\b[^>]*\bfill-rule="evenodd"', svg) else 0
        svg_clean = re.sub(r"<defs>.*?</defs>", "", svg, flags=re.DOTALL)
        paths = []
        for match in re.finditer(r"<path\b([^>]*)/?>", svg_clean):
            attrs = match.group(1)
            d_match = re.search(r'\bd="([^"]+)"', attrs)
            if not d_match:
                continue
            fr_match = re.search(r'(?:fill-rule|clip-rule)="([^"]+)"', attrs)
            fo_match = re.search(r'fill-opacity="([^"]+)"', attrs)
            if fr_match:
                even_odd = 1 if fr_match.group(1) == "evenodd" else 0
            else:
                even_odd = root_even_odd
            alpha = max(1, min(255, int(round(float(fo_match.group(1)) * 255.0)))) if fo_match else 255
            ops = parse_svg_d(d_match.group(1))
            paths.append((even_odd, alpha, ops))
        bid_bytes = bid.encode("ascii")
        buf += struct.pack("<BB", len(bid_bytes), len(paths)) + bid_bytes
        for even_odd, alpha, ops in paths:
            buf += struct.pack("<BBH", even_odd, alpha, len(ops))
            for op in ops:
                k = op[0]
                if k == "M":
                    buf += struct.pack("<BBB", 0, q8(op[1]), q8(op[2]))
                elif k == "L":
                    buf += struct.pack("<BBB", 1, q8(op[1]), q8(op[2]))
                elif k == "Q":
                    buf += struct.pack("<BBBBB", 2, q8(op[1]), q8(op[2]), q8(op[3]), q8(op[4]))
                elif k == "C":
                    buf += struct.pack(
                        "<BBBBBBB", 3, q8(op[1]), q8(op[2]), q8(op[3]), q8(op[4]), q8(op[5]), q8(op[6])
                    )
                elif k == "Z":
                    buf += struct.pack("<B", 4)
    return bytes(buf)


def main() -> int:
    parser = argparse.ArgumentParser(description="Pack official third-party mono brand SVGs to LZMA blob")
    parser.add_argument("--src-dir", type=Path, required=True, help="Directory containing manifest.json and mono/*.svg")
    args = parser.parse_args()
    raw = pack_from_dir(args.src_dir)
    compressed = lzma.compress(raw, preset=9 | lzma.PRESET_EXTREME)
    OUT.write_bytes(compressed)
    print(f"Packed {len(CORE_BRAND_IDS)} official mono brand SVGs: {len(raw):,} B -> {len(compressed):,} B ({OUT.name})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
