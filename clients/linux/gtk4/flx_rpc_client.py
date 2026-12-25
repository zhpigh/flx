#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Linux / FreeBSD UDS JSON-RPC 2.0 client & optional C-ABI (`libflx_core.so`) wrapper.

Aligned 1:1 with `contracts/rpc-contract-vectors.json` and `packaging/ffi/flx_core.h`.
"""

from __future__ import annotations

import ctypes
import json
import socket
from typing import Any, Dict, Optional, Sequence

from flx_wave18_models import (
    AUTO_FASTEST_OUTBOUND,
    NodePolicy,
    RuleCondition,
    SUBSCRIPTION_SHARE_DECISIONS,
    normalize_foreground_mode,
)
from flx_wave3031_models import (
    FEEDBACK_CHANNELS,
    FEEDBACK_KINDS,
    GROUP_STRATEGIES,
    OUTAGE_POLICIES,
    OutboundGroup,
    VPN_SHARE_MODES,
)


class FlxJsonBuffer(ctypes.Structure):
    _fields_ = [
        ("data", ctypes.c_void_p),
        ("len", ctypes.c_size_t),
        ("status_code", ctypes.c_int32),
    ]


class FlxLinuxFfiBridge:
    """Optional in-process `dlopen("libflx_core.so")` bridge matching `flx_core.h`."""

    REQUIRED_SYMBOLS = (
        "flx_abi_version",
        "flx_engine_create",
        "flx_engine_destroy",
        "flx_tunnel_set_protect_callback",
        "flx_tunnel_start_with_fd",
        "flx_tunnel_stop",
        "flx_engine_handle_rpc",
        "flx_string_free",
        "flx_json_buffer_free",
    )

    def __init__(self, library_path: str = "libflx_core.so") -> None:
        self._lib = ctypes.CDLL(library_path)
        self._lib.flx_abi_version.restype = ctypes.c_uint32
        self._lib.flx_engine_create.argtypes = [ctypes.c_char_p]
        self._lib.flx_engine_create.restype = ctypes.c_void_p
        self._lib.flx_engine_destroy.argtypes = [ctypes.c_void_p]
        self._lib.flx_tunnel_start_with_fd.argtypes = [ctypes.c_void_p, ctypes.c_ssize_t, ctypes.c_char_p]
        self._lib.flx_tunnel_start_with_fd.restype = ctypes.c_int32
        self._lib.flx_tunnel_stop.argtypes = [ctypes.c_void_p]
        self._lib.flx_tunnel_stop.restype = ctypes.c_int32
        self._lib.flx_engine_handle_rpc.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        self._lib.flx_engine_handle_rpc.restype = FlxJsonBuffer
        self._lib.flx_json_buffer_free.argtypes = [FlxJsonBuffer]


class FlxLinuxRpcClient:
    """UDS JSON-RPC 2.0 client covering all Wave 16-18 desktop methods."""

    def __init__(self, socket_path: str = "/run/flx/flx.sock", token: Optional[str] = None) -> None:
        self.socket_path = socket_path
        self.token = token
        self._next_id = 0

    def build_request(self, method: str, params: Optional[Dict[str, Any]] = None, locale: Optional[str] = None) -> Dict[str, Any]:
        self._next_id += 1
        req: Dict[str, Any] = {
            "jsonrpc": "2.0",
            "id": self._next_id,
            "method": method,
            "params": params or {},
        }
        if self.token:
            req["token"] = self.token
        if locale:
            req["locale"] = locale
        return req

    def call(self, method: str, params: Optional[Dict[str, Any]] = None, locale: Optional[str] = None) -> Dict[str, Any]:
        raw = (json.dumps(self.build_request(method, params, locale), separators=(",", ":")) + "\n").encode("utf-8")
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
            sock.settimeout(2.5)
            sock.connect(self.socket_path)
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

    def _human_params(self, extra: Dict[str, Any]) -> Dict[str, Any]:
        out = {"actor_kind": "human", "actor_id": "linux-gtk4", "trust": "trusted_user"}
        out.update(extra)
        return out

    def set_routing_mode(self, mode: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("mode.set", self._human_params({"mode": normalize_foreground_mode(mode)}), locale)

    def select_auto_fastest(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("node.select", self._human_params({"outbound": AUTO_FASTEST_OUTBOUND}), locale)

    def list_rules(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("rules.list", {}, locale)

    def upsert_rule(self, rule_id: str, condition: RuleCondition, outbound: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call(
            "rules.set",
            self._human_params({"action": "upsert", "id": rule_id, "condition": condition.to_wire(), "outbound": outbound}),
            locale,
        )

    def set_node_policy(self, policy: NodePolicy, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call(
            "rules.set",
            self._human_params({"action": "set_node_policy", "node_name": policy.node_name, "node_policy": policy.to_wire()}),
            locale,
        )

    def test_rule(self, target: str, app_process: Optional[str] = None, locale: Optional[str] = None) -> Dict[str, Any]:
        params: Dict[str, Any] = {"target": target}
        if app_process:
            params["app"] = app_process
        return self.call("rules.test", params, locale)

    def create_permanent_pair(self, custom_relay_url: Optional[str] = None, locale: Optional[str] = None) -> Dict[str, Any]:
        params: Dict[str, Any] = {"ttl_secs": 0, "permanent": True, "require_first_approval": True}
        if custom_relay_url:
            params["relay_url"] = custom_relay_url.strip()
        return self.call("pair.create", self._human_params(params), locale)

    def regenerate_pair(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("pair.regenerate", self._human_params({"ttl_secs": 0, "permanent": True}), locale)

    def approve_peer(self, peer_id: str, approve: bool, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("pair.approve", self._human_params({"peer_id": peer_id, "approve": approve}), locale)

    def disconnect_peer_keep_record(self, peer_id: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("mesh.disconnect", self._human_params({"peer_id": peer_id, "keep_record": True}), locale)

    def reconnect_peer(self, peer_id: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("mesh.reconnect", self._human_params({"peer_id": peer_id}), locale)

    def forget_peer(self, peer_id: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("mesh.forget", self._human_params({"peer_id": peer_id}), locale)

    def mesh_nearby_discover(self, timeout_ms: int = 400, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("mesh.nearby_discover", self._human_params({"timeout_ms": int(timeout_ms)}), locale)

    def mesh_sas_code(self, peer_pubkey_hex: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("mesh.sas_code", self._human_params({"peer_pubkey_hex": peer_pubkey_hex}), locale)

    def decide_subscription_share(self, request_id: str, decision: str, locale: Optional[str] = None) -> Dict[str, Any]:
        wire = decision if decision in SUBSCRIPTION_SHARE_DECISIONS else "reject"
        return self.call(
            "sub.share.decide",
            self._human_params({"request_id": request_id, "decision": wire, "summary_only_default": True}),
            locale,
        )

    def run_firewall_retest(self, target: str = "127.0.0.1:443", locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call(
            "heal.run",
            self._human_params({"target": target, "timeout_ms": 1200, "min_throughput_kbps": 1, "client_plane": "user"}),
            locale,
        )

    # Wave 31: Multi-Circle Hard Isolation
    def circle_list(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("circle.list", self._human_params({}), locale)

    def circle_create(self, circle_id: str, display_name: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call(
            "circle.create",
            self._human_params({"circle_id": circle_id, "display_name": display_name}),
            locale,
        )

    def circle_toggle(self, circle_id: str, enabled: bool, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call(
            "circle.toggle",
            self._human_params({"circle_id": circle_id, "enabled": bool(enabled)}),
            locale,
        )

    def circle_set_vpn_share(
        self,
        circle_id: str,
        mode: str,
        target_group_id: Optional[str] = None,
        locale: Optional[str] = None,
    ) -> Dict[str, Any]:
        safe_mode = mode if mode in VPN_SHARE_MODES else "disabled"
        extra: Dict[str, Any] = {"circle_id": circle_id, "mode": safe_mode}
        if target_group_id:
            extra["target_group_id"] = target_group_id
        return self.call("circle.set_vpn_share", self._human_params(extra), locale)

    def circle_add_bridge(
        self,
        src_circle: str,
        src_peer: str,
        dst_circle: str,
        dst_peer: str,
        dst_port: int,
        locale: Optional[str] = None,
    ) -> Dict[str, Any]:
        port = int(dst_port)
        if port < 0 or port > 65535:
            raise ValueError(f"dst_port out of u16 range: {port}")
        return self.call(
            "circle.add_bridge",
            self._human_params({
                "src_circle": src_circle,
                "src_peer": src_peer,
                "dst_circle": dst_circle,
                "dst_peer": dst_peer,
                "dst_port": port,
            }),
            locale,
        )

    # Wave 31: Custom Outbound Groups & Concurrent Active Exits
    def group_list(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("group.list", self._human_params({}), locale)

    def group_upsert(self, group: OutboundGroup, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call(
            "group.upsert",
            self._human_params({
                "group_id": group.group_id,
                "name": group.name,
                "enabled": group.enabled,
                "node_ids": list(group.node_ids),
                "strategy": group.strategy if group.strategy in GROUP_STRATEGIES else "fastest",
                "outage_policy": group.outage_policy if group.outage_policy in OUTAGE_POLICIES else "strict_hold",
                "bindings": list(group.bindings),
            }),
            locale,
        )

    def group_toggle(self, group_id: str, enabled: bool, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("group.toggle", self._human_params({"group_id": group_id, "enabled": bool(enabled)}), locale)

    def group_delete(self, group_id: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("group.delete", self._human_params({"group_id": group_id}), locale)

    def group_select_pool(
        self,
        node_ids: Sequence[str],
        strategy: str = "fastest",
        outage_policy: str = "strict_hold",
        enabled: bool = True,
        locale: Optional[str] = None,
    ) -> Dict[str, Any]:
        return self.call(
            "group.select_pool",
            self._human_params({
                "node_ids": list(node_ids),
                "strategy": strategy if strategy in GROUP_STRATEGIES else "fastest",
                "outage_policy": outage_policy if outage_policy in OUTAGE_POLICIES else "strict_hold",
                "enabled": bool(enabled),
            }),
            locale,
        )

    def route_active_exits(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("route.active_exits", self._human_params({}), locale)

    # Wave 30: Sovereign Feedback (Zero Silent Reporting)
    def feedback_preview(
        self,
        summary: str,
        kind: str = "bug",
        repro_steps: Sequence[str] = (),
        include_env: bool = True,
        locale: Optional[str] = None,
    ) -> Dict[str, Any]:
        extra: Dict[str, Any] = {
            "kind": kind if kind in FEEDBACK_KINDS else "bug",
            "summary": summary,
            "include_env": bool(include_env),
        }
        if repro_steps:
            extra["repro_steps"] = list(repro_steps)
        return self.call("feedback.preview", self._human_params(extra), locale)

    def feedback_submit(
        self,
        channel: str,
        user_consented: bool,
        summary: str,
        kind: str = "bug",
        from_pending_crash: bool = False,
        locale: Optional[str] = None,
    ) -> Dict[str, Any]:
        safe_ch = channel if channel in FEEDBACK_CHANNELS else "dry-run"
        return self.call(
            "feedback.submit",
            self._human_params({
                "channel": safe_ch,
                "user_consented": bool(user_consented),
                "from_pending_crash": bool(from_pending_crash),
                "kind": kind if kind in FEEDBACK_KINDS else "bug",
                "summary": summary,
            }),
            locale,
        )

    def feedback_crash_pending(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("feedback.crash_pending", self._human_params({}), locale)

    def feedback_crash_dismiss(self, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("feedback.crash_dismiss", self._human_params({}), locale)

    def feedback_report_friction(self, summary: str, locale: Optional[str] = None) -> Dict[str, Any]:
        return self.call("feedback.report_friction", self._human_params({"summary": summary}), locale)
