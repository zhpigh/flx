// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS NEXT Wave 83-85 capability summary models & zero fake `0 ms` formatter.
 * Mirrors `flx_ffi_l1_summary_json()` from `packaging/ffi/flx_core.h`.
 */

export const FLX_L1_SUMMARY_SCHEMA_V1 = 'flx.ffi.l1_summary.v1';
export const FLX_MULTIPATH_ROAM_TARGET_MS = 300;
export const FLX_CAPTURE_HAR_VERSION = '1.2';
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

export interface FlxL1Summary {
  schema: string;
  abiVersion: number;
  protocolLadder: FlxProtocolLadderSummary;
  l1Observability: FlxL1ObservabilitySummary;
  multipathDtn: FlxMultipathDtnSummary;
  captureHar: FlxCaptureHarSummary;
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

export function parseFlxL1Summary(rawJson: string): FlxL1Summary | null {
  try {
    const parsed = JSON.parse(rawJson) as Record<string, unknown>;
    const ladder = (parsed.protocol_ladder ?? {}) as Record<string, unknown>;
    const obs = (parsed.l1_observability ?? {}) as Record<string, unknown>;
    const dtn = (parsed.multipath_dtn ?? {}) as Record<string, unknown>;
    const cap = (parsed.capture_har ?? {}) as Record<string, unknown>;
    const tiers = Array.isArray(ladder.tiers) ? ladder.tiers.map(String) : [];
    return {
      schema: String(parsed.schema ?? ''),
      abiVersion: Number(parsed.abi_version ?? 0),
      protocolLadder: {
        tiers,
        defaultTier: String(ladder.default_tier ?? ''),
        strictHoldSupported: ladder.strict_hold_supported === true
      },
      l1Observability: {
        activeTunnels: obs.active_tunnels === true,
        splitDns: obs.split_dns === true,
        zeroFake0msProbe: obs.zero_fake_0ms_probe === true
      },
      multipathDtn: {
        enabled: dtn.enabled === true,
        roamTargetMs: Number(dtn.roam_target_ms ?? 0),
        boundedOutageQueue: dtn.bounded_outage_queue === true
      },
      captureHar: {
        failClosedPrivacyBypass: cap.fail_closed_privacy_bypass === true,
        harVersion: String(cap.har_version ?? '')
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
