// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS NEXT Wave 83-88 capability summary models & zero fake `0 ms` formatter.
 * Mirrors `flx_ffi_l1_summary_json()` from `packaging/ffi/flx_core.h`.
 */

export const FLX_L1_SUMMARY_SCHEMA_V1 = 'flx.ffi.l1_summary.v1';
export const FLX_MULTIPATH_ROAM_TARGET_MS = 300;
export const FLX_CAPTURE_HAR_VERSION = '1.2';
export const FLX_ANTI_DPI_MORPH_MAX_OVERHEAD_PCT = 15;
export const FLX_UTUN_SELF_HEAL_ROAM_TARGET_MS = 300;
export const FLX_UNMEASURED_LATENCY = '—';

export interface FlxProtocolLadderSummary {
  tiers: string[];
  defaultTier: string;
  strictHoldSupported: boolean;
}

export interface FlxL1ObservabilitySummary {
  activeTunnels: boolean;
  splitDns: boolean;
  zeroFake0msProbe: boolean;
}

export interface FlxMultipathDtnSummary {
  enabled: boolean;
  roamTargetMs: number;
  boundedOutageQueue: boolean;
}

export interface FlxCaptureHarSummary {
  failClosedPrivacyBypass: boolean;
  harVersion: string;
}

export interface FlxRouting5dSummary {
  mnMultiExit: boolean;
  geoHotReload: boolean;
  magicdnsFlxIsolated: boolean;
}

export interface FlxAntiDpiMorphSummary {
  enabled: boolean;
  maxOverheadPct: number;
}

export interface FlxUtunSelfHealSummary {
  antiLoopbackTcpUdpQuic: boolean;
  roamTargetMs: number;
}

export interface FlxNatTraversalSummary {
  multiStun: boolean;
  upnpPcp: boolean;
  relayZeroSecP2pUpgrade: boolean;
}

export interface FlxL1Summary {
  schema: string;
  abiVersion: number;
  protocolLadder: FlxProtocolLadderSummary;
  l1Observability: FlxL1ObservabilitySummary;
  multipathDtn: FlxMultipathDtnSummary;
  captureHar: FlxCaptureHarSummary;
  routing5d: FlxRouting5dSummary;
  antiDpiMorph: FlxAntiDpiMorphSummary;
  utunSelfHeal: FlxUtunSelfHealSummary;
  natTraversal: FlxNatTraversalSummary;
}

/**
 * Zero fake `0 ms` latency presentation contract:
 * unmeasured (`null` / `undefined` / `NaN`) or non-positive (`<= 0`) values render as `"—"`.
 */
export function formatLatencyMs(rttMs: number | null | undefined): string {
  if (typeof rttMs !== 'number' || !Number.isFinite(rttMs) || rttMs <= 0) {
    return FLX_UNMEASURED_LATENCY;
  }
  return `${Math.round(rttMs)} ms`;
}

interface FlxProtocolLadderWire {
  tiers?: string[];
  default_tier?: string;
  strict_hold_supported?: boolean;
}

interface FlxL1ObservabilityWire {
  active_tunnels?: boolean;
  split_dns?: boolean;
  zero_fake_0ms_probe?: boolean;
}

interface FlxMultipathDtnWire {
  enabled?: boolean;
  roam_target_ms?: number;
  bounded_outage_queue?: boolean;
}

interface FlxCaptureHarWire {
  fail_closed_privacy_bypass?: boolean;
  har_version?: string;
}

interface FlxRouting5dWire {
  mn_multi_exit?: boolean;
  geo_hot_reload?: boolean;
  magicdns_flx_isolated?: boolean;
}

interface FlxAntiDpiMorphWire {
  enabled?: boolean;
  max_overhead_pct?: number;
}

interface FlxUtunSelfHealWire {
  anti_loopback_tcp_udp_quic?: boolean;
  roam_target_ms?: number;
}

interface FlxNatTraversalWire {
  multi_stun?: boolean;
  upnp_pcp?: boolean;
  relay_zero_sec_p2p_upgrade?: boolean;
}

interface FlxL1SummaryWire {
  schema?: string;
  abi_version?: number;
  protocol_ladder?: FlxProtocolLadderWire;
  l1_observability?: FlxL1ObservabilityWire;
  multipath_dtn?: FlxMultipathDtnWire;
  capture_har?: FlxCaptureHarWire;
  routing_5d?: FlxRouting5dWire;
  anti_dpi_morph?: FlxAntiDpiMorphWire;
  utun_self_heal?: FlxUtunSelfHealWire;
  nat_traversal?: FlxNatTraversalWire;
}

export function parseFlxL1Summary(rawJson: string): FlxL1Summary | null {
  try {
    const parsed = JSON.parse(rawJson) as FlxL1SummaryWire;
    const ladder = parsed.protocol_ladder;
    const obs = parsed.l1_observability;
    const dtn = parsed.multipath_dtn;
    const cap = parsed.capture_har;
    const r5d = parsed.routing_5d;
    const dpi = parsed.anti_dpi_morph;
    const utun = parsed.utun_self_heal;
    const nat = parsed.nat_traversal;
    const tiers = ladder && Array.isArray(ladder.tiers) ? ladder.tiers.map((t: string) => String(t)) : [];
    return {
      schema: String(parsed.schema ?? ''),
      abiVersion: Number(parsed.abi_version ?? 0),
      protocolLadder: {
        tiers,
        defaultTier: String(ladder?.default_tier ?? ''),
        strictHoldSupported: ladder?.strict_hold_supported === true
      },
      l1Observability: {
        activeTunnels: obs?.active_tunnels === true,
        splitDns: obs?.split_dns === true,
        zeroFake0msProbe: obs?.zero_fake_0ms_probe === true
      },
      multipathDtn: {
        enabled: dtn?.enabled === true,
        roamTargetMs: Number(dtn?.roam_target_ms ?? 0),
        boundedOutageQueue: dtn?.bounded_outage_queue === true
      },
      captureHar: {
        failClosedPrivacyBypass: cap?.fail_closed_privacy_bypass === true,
        harVersion: String(cap?.har_version ?? '')
      },
      routing5d: {
        mnMultiExit: r5d?.mn_multi_exit === true,
        geoHotReload: r5d?.geo_hot_reload === true,
        magicdnsFlxIsolated: r5d?.magicdns_flx_isolated === true
      },
      antiDpiMorph: {
        enabled: dpi?.enabled === true,
        maxOverheadPct: Number(dpi?.max_overhead_pct ?? 0)
      },
      utunSelfHeal: {
        antiLoopbackTcpUdpQuic: utun?.anti_loopback_tcp_udp_quic === true,
        roamTargetMs: Number(utun?.roam_target_ms ?? 0)
      },
      natTraversal: {
        multiStun: nat?.multi_stun === true,
        upnpPcp: nat?.upnp_pcp === true,
        relayZeroSecP2pUpgrade: nat?.relay_zero_sec_p2p_upgrade === true
      }
    };
  } catch {
    return null;
  }
}

export function isWave86SummaryCompliant(summary: FlxL1Summary | null): boolean {
  if (!summary) return false;
  return summary.schema === FLX_L1_SUMMARY_SCHEMA_V1
    && summary.protocolLadder.strictHoldSupported
    && summary.protocolLadder.tiers.length >= 4
    && summary.l1Observability.activeTunnels
    && summary.l1Observability.splitDns
    && summary.l1Observability.zeroFake0msProbe
    && summary.multipathDtn.enabled
    && summary.multipathDtn.roamTargetMs === FLX_MULTIPATH_ROAM_TARGET_MS
    && summary.multipathDtn.boundedOutageQueue
    && summary.captureHar.failClosedPrivacyBypass
    && summary.captureHar.harVersion === FLX_CAPTURE_HAR_VERSION;
}

export function isWave88SummaryCompliant(summary: FlxL1Summary | null): boolean {
  if (!isWave86SummaryCompliant(summary) || !summary) return false;
  return summary.routing5d.mnMultiExit
    && summary.routing5d.geoHotReload
    && summary.routing5d.magicdnsFlxIsolated
    && summary.antiDpiMorph.enabled
    && summary.antiDpiMorph.maxOverheadPct === FLX_ANTI_DPI_MORPH_MAX_OVERHEAD_PCT
    && summary.utunSelfHeal.antiLoopbackTcpUdpQuic
    && summary.utunSelfHeal.roamTargetMs === FLX_UTUN_SELF_HEAL_ROAM_TARGET_MS
    && summary.natTraversal.multiStun
    && summary.natTraversal.upnpPcp
    && summary.natTraversal.relayZeroSecP2pUpgrade;
}
