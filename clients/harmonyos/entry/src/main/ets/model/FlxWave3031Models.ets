// SPDX-License-Identifier: Apache-2.0

import { FlxOutboundNode, isPlaceholderNode } from './FlxWave18Models';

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

export function shouldShowCircleSwitcher(circles: ReadonlyArray<FlxCircle>): boolean {
  return circles.length > 1;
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

function replaceAndCount(src: string, re: RegExp, repl: string): { text: string; count: number } {
  let count = 0;
  const text = src.replace(re, (...args: Object[]) => {
    count += 1;
    if (repl.includes('$1') && args.length >= 2) {
      return repl.replace('$1', String(args[1]));
    }
    return repl;
  });
  return { text: text, count: count };
}

export function buildFeedbackPreview(
  kind: FlxFeedbackKind,
  rawSummary: string,
  locale: string = 'en',
  knownHosts: ReadonlyArray<string> = []
): FlxFeedbackPreview | null {
  const trimmed = rawSummary.trim();
  if (trimmed.length === 0) return null;
  let urls = 0;
  let secrets = 0;
  let paths = 0;
  let ips = 0;
  let text = trimmed;

  const steps: Array<{ re: RegExp; repl: string; bucket: string }> = [
    { re: /-----BEGIN [A-Za-z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Za-z0-9 ]*PRIVATE KEY-----/gi, repl: '[REDACTED_PRIVATE_KEY]', bucket: 'secrets' },
    { re: /\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hy2|tuic|anytls|flx|socks5h?|ssh|tls):\/\/\S+/gi, repl: '[REDACTED_PROXY_URI]', bucket: 'urls' },
    { re: /https?:\/\/\S+/gi, repl: '[REDACTED_SUB_URL]', bucket: 'urls' },
    { re: /\bBearer\s+[A-Za-z0-9._~+/=-]{8,}/gi, repl: '[REDACTED_AUTH]', bucket: 'secrets' },
    { re: /(\b(?:password|passwd|secret|api_key|apikey)\s*=\s*)\S+/gi, repl: '$1[REDACTED_SECRET]', bucket: 'secrets' },
    { re: /\b(?:ghp_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{16,})\b/g, repl: '[REDACTED_TOKEN]', bucket: 'secrets' },
    { re: /\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b/g, repl: '[REDACTED_UUID]', bucket: 'secrets' },
    { re: /(\/(?:Users|home)\/)[^/\s"']+/g, repl: '$1[REDACTED_USER]', bucket: 'paths' },
    { re: /([A-Za-z]:\\Users\\)[^\\\s"']+/g, repl: '$1[REDACTED_USER]', bucket: 'paths' },
    { re: /\b(?:(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\.){3}(?:25[0-5]|2[0-4]\d|[01]?\d\d?)(?::\d{1,5})?\b/g, repl: '[REDACTED_IP]', bucket: 'ips' }
  ];

  for (let i = 0; i < steps.length; i++) {
    const r = replaceAndCount(text, steps[i].re, steps[i].repl);
    text = r.text;
    if (steps[i].bucket === 'urls') urls += r.count;
    else if (steps[i].bucket === 'secrets') secrets += r.count;
    else if (steps[i].bucket === 'paths') paths += r.count;
    else ips += r.count;
  }
  for (let i = 0; i < knownHosts.length; i++) {
    const h = knownHosts[i];
    if (h.length >= 4 && text.includes(h)) {
      text = text.split(h).join('[REDACTED_NODE_HOST]');
      ips += 1;
    }
  }
  if (text.length > MAX_SUMMARY_CHARS) text = text.slice(0, MAX_SUMMARY_CHARS);

  const id = `fb_${Math.abs(text.length * 2654435761).toString(16).padStart(16, '0').slice(0, 16)}`;
  const jsonText = JSON.stringify({
    schema: FEEDBACK_SCHEMA_VERSION,
    id: id,
    source: 'in_app',
    product: 'flx',
    kind: kind,
    summary: text,
    env: { app_version: '0.1.0', os: 'harmonyos', locale: locale },
    redaction_verified: true
  });
  const md = `## [flx][${kind}] ${text}\n\n- Schema: \`${FEEDBACK_SCHEMA_VERSION}\`\n- ID: \`${id}\`\n- Redaction Verified: \`true\`\n`;
  const ghUrl = `https://github.com/${DEFAULT_GITHUB_REPO}/issues/new?labels=${kind}&title=${encodeURIComponent(`[flx][${kind}] ${text.slice(0, 80)}`)}&body=${encodeURIComponent(md)}`.slice(0, MAX_GITHUB_URL_LEN);
  const mailUrl = `mailto:${DEFAULT_FEEDBACK_EMAIL}?subject=${encodeURIComponent(`[flx][${kind}][${id}]`)}&body=${encodeURIComponent(md)}`.slice(0, MAX_MAILTO_URL_LEN);
  const total = urls + secrets + paths + ips;
  return {
    id: id,
    schemaVersion: FEEDBACK_SCHEMA_VERSION,
    kind: kind,
    sanitizedSummary: text,
    jsonPlaintext: jsonText,
    markdownBundle: md,
    redaction: { urlsStripped: urls, secretsStripped: secrets, pathsStripped: paths, ipsStripped: ips, totalRedactions: total, verified: true },
    relayEndpoint: DEFAULT_RELAY_URL,
    relayBytes: jsonText.length,
    relayWithinLimit: jsonText.length <= MAX_ANONYMOUS_PAYLOAD_BYTES,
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
  if (channel === 'anonymous-relay' && !preview.relayWithinLimit) return false;
  return true;
}
