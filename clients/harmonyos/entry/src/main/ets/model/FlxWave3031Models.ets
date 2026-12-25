// SPDX-License-Identifier: Apache-2.0

import type { FlxOutboundNode } from './FlxWave18Models';
import { isPlaceholderNode } from './FlxWave18Models';
import type { RedactionCounters } from './FlxFeedbackSanitizerCore';
import {
  MAX_SANITIZE_INPUT_CHARS,
  redactKnownTerms,
  redactPemBlocks,
  redactUrlsAndProxyUris,
  stripControlCharsBounded
} from './FlxFeedbackSanitizerCore';
import {
  NODE_HOST_KV_KEYS,
  SENSITIVE_KV_KEYS,
  redactAuthHeaders,
  redactPaths,
  redactSensitiveKv
} from './FlxFeedbackSanitizerKv';
import {
  computeFnv64Hex,
  redactTokensIpsAndHosts,
  trimTrailingIncompletePercent,
  truncateCodePoints,
  utf8ByteLength,
  verifyClean
} from './FlxFeedbackSanitizerTokens';

/**
 * HarmonyOS NEXT Wave 30 (Sovereign Feedback) & Wave 31 (Multi-Circle Hard Isolation +
 * Custom Outbound Groups) canonical models aligned with daemon RPC contracts.
 */

export const FEEDBACK_SCHEMA_VERSION = 'sovereign.feedback.v1';
export const DEFAULT_GITHUB_REPO = 'flx-network/flx';
export const DEFAULT_FEEDBACK_EMAIL = 'feedback@flx.network';
export const DEFAULT_RELAY_URL = 'https://feedback.flx.network/v1/submit';
export const MAX_ANONYMOUS_PAYLOAD_BYTES = 16384;
export const MAX_SUMMARY_CHARS = 500;
export const MAX_GITHUB_URL_LEN = 2000;
export const MAX_MAILTO_URL_LEN = 1800;
export const STRICT_HOLD_REJECT_OUTBOUND = 'reject:strict_hold';

export const RESERVED_SLUGS: ReadonlySet<string> = new Set([
  'localhost', 'local', 'flx', 'mesh', 'default', 'all', 'any',
  'system', 'admin', 'root', 'direct', 'reject'
]);

export type FlxVpnShareMode = 'disabled' | 'exit_only' | 'full_sub_sync';
export type FlxOutboundGroupStrategy = 'fastest' | 'failover' | 'load_balance';
export type FlxOutagePolicy = 'strict_hold' | 'fallback_default';
export type FlxFeedbackKind = 'bug' | 'feature' | 'friction' | 'crash';
export type FlxFeedbackChannel = 'anonymous-relay' | 'github-url' | 'mailto' | 'local-bundle' | 'dry-run';

export interface FlxCircle {
  circleId: string;
  displayName: string;
  enabled: boolean;
  subnetSlot: number;
  subnetCidr: string;
  gatewayIp: string;
  dnsSuffix: string;
  isolationPolicy: string;
  vpnShareMode: FlxVpnShareMode;
  vpnShareTargetGroupId: string;
  peerCount: number;
}

export interface FlxOutboundGroup {
  groupId: string;
  name: string;
  kind: string;
  enabled: boolean;
  nodeIds: string[];
  strategy: FlxOutboundGroupStrategy;
  outagePolicy: FlxOutagePolicy;
  bindings: string[];
}

export interface FlxActiveExitSummary {
  activeGroupCount: number;
  borrowedCircleCount: number;
  ephemeralPoolActive: boolean;
  capsuleVisible: boolean;
}

export interface FlxRedactionSummary {
  urlsStripped: number;
  secretsStripped: number;
  pathsStripped: number;
  ipsStripped: number;
  totalRedactions: number;
  verified: boolean;
}

export interface FlxFeedbackPreview {
  id: string;
  schemaVersion: string;
  kind: FlxFeedbackKind;
  sanitizedSummary: string;
  jsonPlaintext: string;
  markdownBundle: string;
  redaction: FlxRedactionSummary;
  relayEndpoint: string;
  relayBytes: number;
  relayWithinLimit: boolean;
  githubIssueUrl: string;
  mailtoUrl: string;
}

export function createDefaultPersonalCircle(): FlxCircle {
  return {
    circleId: 'personal',
    displayName: 'Personal',
    enabled: true,
    subnetSlot: 1,
    subnetCidr: '100.64.1.0/24',
    gatewayIp: '100.64.1.1',
    dnsSuffix: 'personal.flx',
    isolationPolicy: 'hard_isolated',
    vpnShareMode: 'disabled',
    vpnShareTargetGroupId: '',
    peerCount: 0
  };
}

export function createIsolatedCircle(circleId: string, displayName: string, slot: number): FlxCircle {
  const safe = Math.max(2, Math.min(250, slot));
  return {
    circleId: circleId,
    displayName: displayName,
    enabled: true,
    subnetSlot: safe,
    subnetCidr: `100.64.${safe}.0/24`,
    gatewayIp: `100.64.${safe}.1`,
    dnsSuffix: `${circleId}.flx`,
    isolationPolicy: 'hard_isolated',
    vpnShareMode: 'disabled',
    vpnShareTargetGroupId: '',
    peerCount: 0
  };
}

export function makeSafeSlug(raw: string, prefix: string, existing: ReadonlySet<string>): string {
  const collapsed = raw.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '');
  let base = (collapsed.length === 0 || RESERVED_SLUGS.has(collapsed))
    ? `${prefix}-${computeFnv64Hex(raw).slice(0, 4)}`
    : collapsed.slice(0, 26).replace(/-+$/g, '');
  if (base.length === 0 || RESERVED_SLUGS.has(base)) {
    base = `${prefix}-${computeFnv64Hex(raw).slice(0, 4)}`;
  }
  let candidate = base;
  let n = 2;
  while (existing.has(candidate) || RESERVED_SLUGS.has(candidate)) {
    candidate = `${base.slice(0, 24)}-${n}`;
    n += 1;
  }
  return candidate;
}

export function shouldShowCircleSwitcher(circles: ReadonlyArray<FlxCircle>): boolean {
  return circles.length > 1;
}

export function resolveVpnShareTargetGroup(
  groups: ReadonlyArray<FlxOutboundGroup>,
  preferredGroupId?: string
): string | null {
  const pref = (preferredGroupId ?? '').trim();
  if (pref.length > 0 && groups.some((g) => g.groupId === pref)) return pref;
  return groups.length > 0 ? groups[0].groupId : null;
}

export interface FlxSanitizeFeedbackResult {
  text: string;
  report: FlxRedactionSummary;
}

interface FlxFeedbackEnvPayload {
  app_version: string;
  os: string;
  locale: string;
}

interface FlxFeedbackWirePayload {
  schema: string;
  id: string;
  source: string;
  product: string;
  kind: FlxFeedbackKind;
  summary: string;
  env: FlxFeedbackEnvPayload;
  redaction_verified: boolean;
}

export function cloneCircleWithVpnShare(
  c: FlxCircle,
  mode: FlxVpnShareMode,
  targetGroupId: string
): FlxCircle {
  return {
    circleId: c.circleId,
    displayName: c.displayName,
    enabled: c.enabled,
    subnetSlot: c.subnetSlot,
    subnetCidr: c.subnetCidr,
    gatewayIp: c.gatewayIp,
    dnsSuffix: c.dnsSuffix,
    isolationPolicy: c.isolationPolicy,
    vpnShareMode: mode,
    vpnShareTargetGroupId: targetGroupId,
    peerCount: c.peerCount
  };
}

export function cloneGroupWithPolicy(
  g: FlxOutboundGroup,
  enabled: boolean,
  outagePolicy: FlxOutagePolicy
): FlxOutboundGroup {
  return {
    groupId: g.groupId,
    name: g.name,
    kind: g.kind,
    enabled: enabled,
    nodeIds: g.nodeIds,
    strategy: g.strategy,
    outagePolicy: outagePolicy,
    bindings: g.bindings
  };
}

export function clearCirclesForDeletedGroup(circles: ReadonlyArray<FlxCircle>, groupId: string): FlxCircle[] {
  return circles.map((c) =>
    c.vpnShareTargetGroupId === groupId
      ? cloneCircleWithVpnShare(c, 'disabled', '')
      : c
  );
}

export function resolveOutboundGroupExit(
  group: FlxOutboundGroup,
  nodes: ReadonlyArray<FlxOutboundNode>,
  defaultOutbound: string
): string {
  if (!group.enabled) return defaultOutbound;
  const pool = nodes.filter((n) =>
    group.nodeIds.includes(n.name) && n.lastRttMs !== null && n.lastRttMs > 0 && !isPlaceholderNode(n)
  );
  if (pool.length === 0) {
    return group.outagePolicy === 'strict_hold' ? STRICT_HOLD_REJECT_OUTBOUND : defaultOutbound;
  }
  if (group.strategy === 'fastest') {
    pool.sort((a, b) => (a.lastRttMs ?? 999999) - (b.lastRttMs ?? 999999));
  }
  return pool[0].name;
}

export function computeActiveExitSummary(
  groups: ReadonlyArray<FlxOutboundGroup>,
  circles: ReadonlyArray<FlxCircle>
): FlxActiveExitSummary {
  const activeG = groups.filter((g) => g.enabled && g.nodeIds.length > 0).length;
  const ephemeral = groups.some((g) => g.enabled && g.kind === 'ephemeral_pool' && g.nodeIds.length > 0);
  const sharedC = circles.filter((c) => c.enabled && c.vpnShareMode !== 'disabled').length;
  return {
    activeGroupCount: activeG,
    borrowedCircleCount: sharedC,
    ephemeralPoolActive: ephemeral,
    capsuleVisible: activeG > 0 || sharedC > 0 || ephemeral
  };
}

export function sanitizeFeedbackText(
  input: string,
  knownHosts: ReadonlyArray<string> = [],
  maxChars: number = MAX_SUMMARY_CHARS
): FlxSanitizeFeedbackResult {
  const counters: RedactionCounters = { urls: 0, secrets: 0, paths: 0, ips: 0 };
  const scanCap = Math.min(MAX_SANITIZE_INPUT_CHARS, Math.max(512, maxChars * 4));
  let text = stripControlCharsBounded(input, scanCap);
  text = redactPemBlocks(text, counters);
  text = redactUrlsAndProxyUris(text, counters);
  text = redactKnownTerms(text, knownHosts, counters);
  text = redactAuthHeaders(text, counters);
  text = redactSensitiveKv(text, SENSITIVE_KV_KEYS, '[REDACTED_SECRET]', true, counters);
  text = redactSensitiveKv(text, NODE_HOST_KV_KEYS, '[REDACTED_NODE_HOST]', false, counters);
  text = redactPaths(text, counters);
  text = redactTokensIpsAndHosts(text, counters);
  text = truncateCodePoints(text, maxChars);
  const verified = verifyClean(text, knownHosts) === null;
  const total = counters.urls + counters.secrets + counters.paths + counters.ips;
  return {
    text: text,
    report: {
      urlsStripped: counters.urls,
      secretsStripped: counters.secrets,
      pathsStripped: counters.paths,
      ipsStripped: counters.ips,
      totalRedactions: total,
      verified: verified
    }
  };
}

export { verifyClean } from './FlxFeedbackSanitizerTokens';

export function buildFeedbackPreview(
  kind: FlxFeedbackKind,
  rawSummary: string,
  locale: string = 'en',
  knownHosts: ReadonlyArray<string> = []
): FlxFeedbackPreview | null {
  const trimmed = rawSummary.trim();
  if (trimmed.length === 0) return null;
  const sumRes = sanitizeFeedbackText(trimmed, knownHosts, MAX_SUMMARY_CHARS);
  if (sumRes.text.trim().length === 0) return null;
  const locRes = sanitizeFeedbackText(locale, knownHosts, 32);

  const id = `fb_${computeFnv64Hex(`${kind}:${sumRes.text}`)}`;
  const envPayload: FlxFeedbackEnvPayload = { app_version: '0.1.0', os: 'harmonyos', locale: locRes.text };
  const verifyPayload: FlxFeedbackWirePayload = {
    schema: FEEDBACK_SCHEMA_VERSION,
    id: id,
    source: 'in_app',
    product: 'flx',
    kind: kind,
    summary: sumRes.text,
    env: envPayload,
    redaction_verified: false
  };
  const verifyJson = JSON.stringify(verifyPayload);
  const verified = verifyClean(verifyJson, knownHosts) === null;
  const finalPayload: FlxFeedbackWirePayload = {
    schema: FEEDBACK_SCHEMA_VERSION,
    id: id,
    source: 'in_app',
    product: 'flx',
    kind: kind,
    summary: sumRes.text,
    env: envPayload,
    redaction_verified: verified
  };
  const jsonText = JSON.stringify(finalPayload);
  const md = `## [flx][${kind}] ${sumRes.text}\n\n- Schema: \`${FEEDBACK_SCHEMA_VERSION}\`\n- ID: \`${id}\`\n- Redaction Verified: \`${verified ? 'true' : 'false'}\`\n`;
  const ghUrl = trimTrailingIncompletePercent(
    `https://github.com/${DEFAULT_GITHUB_REPO}/issues/new?labels=${kind}&title=${encodeURIComponent(`[flx][${kind}] ${truncateCodePoints(sumRes.text, 80)}`)}&body=${encodeURIComponent(md)}`,
    MAX_GITHUB_URL_LEN
  );
  const mailUrl = trimTrailingIncompletePercent(
    `mailto:${DEFAULT_FEEDBACK_EMAIL}?subject=${encodeURIComponent(`[flx][${kind}][${id}]`)}&body=${encodeURIComponent(md)}`,
    MAX_MAILTO_URL_LEN
  );
  const relayBytes = utf8ByteLength(jsonText);
  const urls = sumRes.report.urlsStripped + locRes.report.urlsStripped;
  const secrets = sumRes.report.secretsStripped + locRes.report.secretsStripped;
  const paths = sumRes.report.pathsStripped + locRes.report.pathsStripped;
  const ips = sumRes.report.ipsStripped + locRes.report.ipsStripped;
  return {
    id: id,
    schemaVersion: FEEDBACK_SCHEMA_VERSION,
    kind: kind,
    sanitizedSummary: sumRes.text,
    jsonPlaintext: jsonText,
    markdownBundle: md,
    redaction: {
      urlsStripped: urls,
      secretsStripped: secrets,
      pathsStripped: paths,
      ipsStripped: ips,
      totalRedactions: urls + secrets + paths + ips,
      verified: verified
    },
    relayEndpoint: DEFAULT_RELAY_URL,
    relayBytes: relayBytes,
    relayWithinLimit: relayBytes <= MAX_ANONYMOUS_PAYLOAD_BYTES,
    githubIssueUrl: ghUrl,
    mailtoUrl: mailUrl
  };
}

export function canSubmitFeedback(
  userConsented: boolean,
  channel: FlxFeedbackChannel,
  preview: FlxFeedbackPreview | null
): boolean {
  if (!userConsented || !preview || !preview.redaction.verified) return false;
  if (verifyClean(preview.jsonPlaintext) !== null) return false;
  if (channel === 'anonymous-relay' && !preview.relayWithinLimit) return false;
  return true;
}
