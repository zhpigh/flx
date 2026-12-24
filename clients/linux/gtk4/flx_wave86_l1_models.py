#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 83-88 capability summary models, optional C-ABI ctypes bridge, and zero-fake-0ms formatter for Linux."""

from __future__ import annotations

import ctypes
import json
from dataclasses import dataclass
from typing import Any, Dict, Optional, Tuple

L1_SUMMARY_SCHEMA_V1 = "flx.ffi.l1_summary.v1"
MULTIPATH_ROAM_TARGET_MS = 300
CAPTURE_HAR_VERSION = "1.2"
ANTI_DPI_MORPH_MAX_OVERHEAD_PCT = 15
UTUN_SELF_HEAL_ROAM_TARGET_MS = 300
UNMEASURED_LATENCY_PLACEHOLDER = "—"

EXPECTED_FFI_SYMBOLS: Tuple[str, ...] = (
    "flx_abi_version",
    "flx_engine_create",
    "flx_engine_destroy",
    "flx_tunnel_set_protect_callback",
    "flx_tunnel_start_with_fd",
    "flx_tunnel_stop",
    "flx_engine_handle_rpc",
    "flx_ffi_l1_summary_json",
    "flx_string_free",
    "flx_json_buffer_free",
)


def format_latency_ms(rtt_ms: Optional[int]) -> str:
    """Zero fake `0 ms` latency formatter: unmeasured (`None`) or `<= 0` renders as `—`."""
    if rtt_ms is None or rtt_ms <= 0:
        return UNMEASURED_LATENCY_PLACEHOLDER
    return f"{int(rtt_ms)} ms"


@dataclass(frozen=True)
class ProtocolLadderSummary:
    tiers: Tuple[str, ...]
    default_tier: str
    strict_hold_supported: bool


@dataclass(frozen=True)
class L1ObservabilitySummary:
    active_tunnels: bool
    split_dns: bool
    zero_fake_0ms_probe: bool


@dataclass(frozen=True)
class MultipathDtnSummary:
    enabled: bool
    roam_target_ms: int
    bounded_outage_queue: bool


@dataclass(frozen=True)
class CaptureHarSummary:
    fail_closed_privacy_bypass: bool
    har_version: str


@dataclass(frozen=True)
class Routing5dSummary:
    mn_multi_exit: bool
    geo_hot_reload: bool
    magicdns_flx_isolated: bool


@dataclass(frozen=True)
class AntiDpiMorphSummary:
    enabled: bool
    max_overhead_pct: int


@dataclass(frozen=True)
class UtunSelfHealSummary:
    anti_loopback_tcp_udp_quic: bool
    roam_target_ms: int


@dataclass(frozen=True)
class NatTraversalSummary:
    multi_stun: bool
    upnp_pcp: bool
    relay_zero_sec_p2p_upgrade: bool


@dataclass(frozen=True)
class L1Summary:
    schema: str
    abi_version: int
    protocol_ladder: ProtocolLadderSummary
    l1_observability: L1ObservabilitySummary
    multipath_dtn: MultipathDtnSummary
    capture_har: CaptureHarSummary
    routing_5d: Routing5dSummary = Routing5dSummary(False, False, False)
    anti_dpi_morph: AntiDpiMorphSummary = AntiDpiMorphSummary(False, 0)
    utun_self_heal: UtunSelfHealSummary = UtunSelfHealSummary(False, 0)
    nat_traversal: NatTraversalSummary = NatTraversalSummary(False, False, False)

    @property
    def is_wave86_compliant(self) -> bool:
        return (
            self.schema == L1_SUMMARY_SCHEMA_V1
            and self.protocol_ladder.strict_hold_supported
            and len(self.protocol_ladder.tiers) >= 4
            and self.l1_observability.active_tunnels
            and self.l1_observability.split_dns
            and self.l1_observability.zero_fake_0ms_probe
            and self.multipath_dtn.enabled
            and self.multipath_dtn.roam_target_ms == MULTIPATH_ROAM_TARGET_MS
            and self.multipath_dtn.bounded_outage_queue
            and self.capture_har.fail_closed_privacy_bypass
            and self.capture_har.har_version == CAPTURE_HAR_VERSION
        )

    @property
    def is_wave88_compliant(self) -> bool:
        return (
            self.is_wave86_compliant
            and self.routing_5d.mn_multi_exit
            and self.routing_5d.geo_hot_reload
            and self.routing_5d.magicdns_flx_isolated
            and self.anti_dpi_morph.enabled
            and self.anti_dpi_morph.max_overhead_pct == ANTI_DPI_MORPH_MAX_OVERHEAD_PCT
            and self.utun_self_heal.anti_loopback_tcp_udp_quic
            and self.utun_self_heal.roam_target_ms == UTUN_SELF_HEAL_ROAM_TARGET_MS
            and self.nat_traversal.multi_stun
            and self.nat_traversal.upnp_pcp
            and self.nat_traversal.relay_zero_sec_p2p_upgrade
        )


def parse_l1_summary(raw_json: str) -> Optional[L1Summary]:
    """Parse a JSON payload returned by `flx_ffi_l1_summary_json()` into `L1Summary`."""
    try:
        data: Dict[str, Any] = json.loads(raw_json)
    except Exception:
        return None
    if not isinstance(data, dict):
        return None
    ladder = data.get("protocol_ladder") or {}
    obs = data.get("l1_observability") or {}
    dtn = data.get("multipath_dtn") or {}
    cap = data.get("capture_har") or {}
    r5d = data.get("routing_5d") or {}
    dpi = data.get("anti_dpi_morph") or {}
    utun = data.get("utun_self_heal") or {}
    nat = data.get("nat_traversal") or {}
    raw_tiers = ladder.get("tiers") or []
    return L1Summary(
        schema=str(data.get("schema") or ""),
        abi_version=int(data.get("abi_version") or 0),
        protocol_ladder=ProtocolLadderSummary(
            tiers=tuple(str(t) for t in raw_tiers),
            default_tier=str(ladder.get("default_tier") or ""),
            strict_hold_supported=ladder.get("strict_hold_supported") is True,
        ),
        l1_observability=L1ObservabilitySummary(
            active_tunnels=obs.get("active_tunnels") is True,
            split_dns=obs.get("split_dns") is True,
            zero_fake_0ms_probe=obs.get("zero_fake_0ms_probe") is True,
        ),
        multipath_dtn=MultipathDtnSummary(
            enabled=dtn.get("enabled") is True,
            roam_target_ms=int(dtn.get("roam_target_ms") or 0),
            bounded_outage_queue=dtn.get("bounded_outage_queue") is True,
        ),
        capture_har=CaptureHarSummary(
            fail_closed_privacy_bypass=cap.get("fail_closed_privacy_bypass") is True,
            har_version=str(cap.get("har_version") or ""),
        ),
        routing_5d=Routing5dSummary(
            mn_multi_exit=r5d.get("mn_multi_exit") is True,
            geo_hot_reload=r5d.get("geo_hot_reload") is True,
            magicdns_flx_isolated=r5d.get("magicdns_flx_isolated") is True,
        ),
        anti_dpi_morph=AntiDpiMorphSummary(
            enabled=dpi.get("enabled") is True,
            max_overhead_pct=int(dpi.get("max_overhead_pct") or 0),
        ),
        utun_self_heal=UtunSelfHealSummary(
            anti_loopback_tcp_udp_quic=utun.get("anti_loopback_tcp_udp_quic") is True,
            roam_target_ms=int(utun.get("roam_target_ms") or 0),
        ),
        nat_traversal=NatTraversalSummary(
            multi_stun=nat.get("multi_stun") is True,
            upnp_pcp=nat.get("upnp_pcp") is True,
            relay_zero_sec_p2p_upgrade=nat.get("relay_zero_sec_p2p_upgrade") is True,
        ),
    )


class FlxLinuxFfiBridge:
    """Thin optional `ctypes` loader for `libflx_core.so` / `libflx_ffi.so` mirroring `packaging/ffi/flx_core.h`."""

    def __init__(self, lib_path: str = "libflx_core.so") -> None:
        self._lib_path = lib_path
        self._lib: Optional[ctypes.CDLL] = None

    def try_load(self) -> bool:
        if self._lib is not None:
            return True
        try:
            lib = ctypes.CDLL(self._lib_path)
            lib.flx_abi_version.restype = ctypes.c_uint32
            lib.flx_ffi_l1_summary_json.restype = ctypes.c_void_p
            lib.flx_string_free.argtypes = [ctypes.c_void_p]
            self._lib = lib
            return True
        except OSError:
            return False

    def load_l1_summary(self) -> Optional[L1Summary]:
        if not self.try_load() or self._lib is None:
            return None
        ptr = self._lib.flx_ffi_l1_summary_json()
        if not ptr:
            return None
        try:
            raw = ctypes.string_at(ptr).decode("utf-8")
            return parse_l1_summary(raw)
        finally:
            self._lib.flx_string_free(ptr)
