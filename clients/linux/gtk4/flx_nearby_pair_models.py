#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""1:1 mgo-aligned Add Device / Share Link, Nearby LAN Discovery, 6-digit SAS,
5-category Connection Help, Scene 0/1/2 empty states, and chevron/toast specs for Linux GTK4.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Dict, List, Optional, Tuple

_SHORT_CODE_RE = re.compile(r"^FLX-[A-Z0-9]{4}-[A-Z0-9]{4}$", re.IGNORECASE)
_CIDR_RE = re.compile(r"^\d{1,3}(\.\d{1,3}){3}/\d{1,2}$")
_LAN_IP_RE = re.compile(r"^\d{1,3}(\.\d{1,3}){3}(:\d+)?$")

CHEVRON_COLLAPSED = "\u203A"
CHEVRON_COLLAPSED_RTL = "\u2039"
CHEVRON_EXPANDED = "\u2304"

PAIR_MODAL_SPEC: Dict[str, object] = {
    "default_tab_on_add": "join",
    "segment_tabs_have_icons": False,
    "tab1_zh": "添加设备",
    "tab2_zh": "分享链接",
    "share_first_label_zh": "配对链接",
    "share_second_label_zh": "配对短码",
    "nearby_max_height_px": 152,
    "toast_logo_free": True,
    "toast_single_line_radius_px": 999,
    "toast_multi_line_radius_px": 14,
}

EMPTY_STATE_SPEC: Dict[str, str] = {
    "scene0_title_zh": "开始使用 flx",
    "scene0_subtitle_zh": "导入订阅开启加密代理，或将你的所有设备连成专属私密网络",
    "proxy_empty_title_zh": "尚未添加订阅或节点",
    "proxy_empty_subtitle_zh": "导入订阅链接或单个节点，按规则加密访问互联网",
    "proxy_primary_cta_zh": "+ 添加订阅或节点",
    "mesh_empty_title_zh": "连接你的所有设备",
    "mesh_empty_subtitle_zh": "将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连",
    "mesh_primary_cta_zh": "+ 添加设备",
    "mesh_secondary_cta_zh": "\u2191 分享链接",
}


def chevron_glyph(expanded: bool, is_rtl: bool = False) -> str:
    if expanded:
        return CHEVRON_EXPANDED
    return CHEVRON_COLLAPSED_RTL if is_rtl else CHEVRON_COLLAPSED


def detect_pair_input(raw: str) -> Tuple[str, str, str]:
    s = (raw or "").strip()
    if not s:
        return ("none", "", "")
    lower = s.lower()
    if lower.startswith("flx://") or "flx://pair" in lower:
        return ("link", "flx 配对链接", "flx Pair Link")
    if _SHORT_CODE_RE.match(s):
        return ("code", "配对短码", "Pair Short Code")
    if _CIDR_RE.match(s):
        return ("cidr", "局域网子网段", "LAN Subnet CIDR")
    if _LAN_IP_RE.match(s):
        return ("lan_ip", "局域网地址", "LAN Address")
    return ("raw", "配对凭证", "Pair Token")


@dataclass(frozen=True)
class NearbyDevice:
    node_id: str
    display_name: str
    os_kind: str
    pubkey_hex: str
    pubkey_fingerprint: str
    lan_ip: str
    port: int
    trusted: bool
    source: str
    sas_code: str = ""


def build_pair_help_categories(pair_uri: str, short_code: str) -> List[Dict[str, object]]:
    token = (short_code or "").strip() or "FLX-A4F9-C2E1"
    uri = (pair_uri or "").strip() or f"flx://pair?code={token}"
    return [
        {
            "id": "desktop",
            "title_zh": "电脑",
            "title_en": "Desktop",
            "desc_zh": "macOS / Windows / Linux / 鸿蒙 PC",
            "steps_zh": [
                "在目标电脑打开 flx，进入「设备组网」点击「添加设备」。",
                "扫描二维码，或粘贴配对链接 / 配对短码。",
                "确认双方 6 位安全核对码一致后同意入网。",
            ],
        },
        {
            "id": "mobile",
            "title_zh": "手机与平板",
            "title_en": "Phone & Tablet",
            "desc_zh": "iOS / Android / 鸿蒙",
            "steps_zh": [
                "打开 flx 移动端，点击「+ 添加设备」进入扫码。",
                "同一 Wi-Fi 下也可直接在底部「附近的设备」一键直连。",
            ],
        },
        {
            "id": "server",
            "title_zh": "Linux 服务器 / Docker",
            "title_en": "Linux Server / Docker",
            "desc_zh": "Linux 命令行 | Docker 自动带当前令牌",
            "cli_command": f'curl -fsSL https://get.flx.network/install.sh | sh && flx mesh join "{uri}"',
            "docker_command": (
                'docker run -d --name flx --restart unless-stopped --net=host '
                f'--cap-add=NET_ADMIN ghcr.io/zhpigh/flx:latest mesh join "{uri}"'
            ),
        },
        {
            "id": "lan_devices",
            "title_zh": "免装 flx 访问内网设备",
            "title_en": "LAN Devices (No App)",
            "desc_zh": "NAS / 打印机 / 摄像头 — 子网路由引导",
            "steps_zh": [
                "在内网常在线主机上开启「共享本地子网」并填入内网网段（如 192.168.1.0/24）。",
                "其余组网设备即可免装软件直连 NAS、打印机和摄像头。",
            ],
        },
        {
            "id": "router",
            "title_zh": "路由器",
            "title_en": "Router",
            "desc_zh": "OpenWrt / 软路由网关一键命令与子网广播",
            "cli_command": f'opkg update && opkg install flx && flx mesh join "{uri}" --advertise-routes=192.168.1.0/24',
        },
    ]


def build_pair_modal_model(pair_uri: str, short_code: str, nearby: Optional[List[NearbyDevice]] = None) -> Dict[str, object]:
    return {
        "spec": dict(PAIR_MODAL_SPEC),
        "empty_states": dict(EMPTY_STATE_SPEC),
        "pair_uri": pair_uri,
        "short_code": short_code,
        "nearby_devices": [d.__dict__ for d in (nearby or [])],
        "help_categories": build_pair_help_categories(pair_uri, short_code),
    }
