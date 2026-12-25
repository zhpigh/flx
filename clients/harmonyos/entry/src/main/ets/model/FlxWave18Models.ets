// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS NEXT (Phone / Tablet / 2in1 / TV) Wave 18B canonical models.
 * Aligned 1:1 with macOS core and `contracts/rpc-contract-vectors.json`.
 */

export type FlxRoutingMode = 'rule' | 'global' | 'direct';
export type FlxForegroundMode = 'rule' | 'global' | 'direct';
export const FLX_UI_ROUTING_MODES: ReadonlyArray<FlxForegroundMode> = ['rule', 'global', 'direct'];
export type FlxNodeStrategy = 'fastest' | 'failover' | 'random';
export const FLX_NODE_STRATEGIES: ReadonlyArray<FlxNodeStrategy> = ['fastest', 'failover', 'random'];
export const AUTO_FASTEST_OUTBOUND = 'auto:fastest';

export type FlxNodeSortMode = 'default' | 'latency' | 'name' | 'region';
export type FlxNodeFilterScope = 'all' | 'reachable' | 'region' | 'protocol';
export type FlxMatchedLayer = 'anti_self_lockout' | 'node_policy' | 'user_rule' | 'global_default';
export type FlxNodePolicyMode = 'follow_global' | 'force_global' | 'rule_only';
export type FlxRuleConditionType =
  | 'service_pack'
  | 'app_process'
  | 'domain_suffix'
  | 'ip_cidr'
  | 'api_endpoint'
  | 'process_and_target';
export type FlxMeshDeviceState = 'pending_approval' | 'connected' | 'disconnected';
export type FlxDeviceOwnership = 'mine' | 'other';
export type FlxSubscriptionShareDecision = 'nodes_only' | 'full' | 'reject';

export interface FlxOutboundNode {
  name: string;
  server: string;
  port: number;
  protocol: string;
  regionIso: string;
  group: string;
  lastRttMs: number | null;
  isBuiltin: boolean;
  isInfoNode: boolean;
}

export interface FlxRuleCondition {
  type: FlxRuleConditionType;
  value: string;
  host?: string;
  port?: number;
  pathPrefix?: string;
  process?: string;
  targetHost?: string;
  includeChildren?: boolean;
}

export interface FlxUserRule {
  id: string;
  enabled: boolean;
  condition: FlxRuleCondition;
  outbound: string;
}

export interface FlxNodePolicy {
  nodeName: string;
  modeOverride: FlxNodePolicyMode;
  allowOnly: FlxRuleCondition[];
  directBypass: FlxRuleCondition[];
}

export interface FlxRuleTestOutcome {
  inputTarget: string;
  canonicalHost: string;
  matchedLayer: FlxMatchedLayer;
  matchedRuleId: string | null;
  resolvedOutbound: string;
  failClosed: boolean;
  fallbackCandidates: string[];
}

export interface FlxPermanentPairCode {
  uri: string;
  routingTag: string;
  pubkeyFingerprint: string;
  ttlSecs: number;
  permanent: boolean;
  relayAutoSelected: boolean;
  showAdvancedRelay: boolean;
}

export interface FlxMeshPeer {
  peerId: string;
  displayName: string;
  virtualIp: string;
  medium: string;
  rttMs: number | null;
  lifecycleState: FlxMeshDeviceState;
  ownership: FlxDeviceOwnership;
  sharesEgress: boolean;
  circleId?: string;
}

export interface FlxSubscriptionSummary {
  group: string;
  nodeCount: number;
  regionTags: string[];
  urlHidden: boolean;
  autoSyncOwnDevices: boolean;
}

export interface FlxSubShareRequest {
  requestId: string;
  peerId: string;
  peerDisplayName: string;
  group: string;
  ownership: FlxDeviceOwnership;
}

export interface FlxHarmonyNetworkGuide {
  backgroundRunningAllowed: boolean;
  localNetworkReady: boolean;
  steps: string[];
}

const PLACEHOLDER_KEYWORDS: ReadonlyArray<string> = [
  'traffic reset', 'expire date', 'expiration', 'remaining', 'days left',
  'next reset', 'reset date', '剩余流量', '流量剩余', '套餐到期',
  '到期时间', '过期时间', '距离下次重置', '下次重置', '官网', '重置',
  '永久域名', '最新地址', '公告', '续费', '有效期', '节点更新'
];

export function normalizeForegroundMode(raw: string): FlxForegroundMode {
  const v = raw.trim().toLowerCase();
  if (v === 'global') {
    return 'global';
  }
  if (v === 'direct') {
    return 'direct';
  }
  return 'rule';
}

export function isPlaceholderServer(server: string): boolean {
  const s = server.trim().toLowerCase();
  if (!s || s === 'localhost' || s.endsWith('.localhost')) return true;
  if (s === '::' || s === '::1' || s === '[::]' || s === '[::1]') return true;
  const parts = s.split('.');
  if (parts.length === 4) {
    const o0 = Number(parts[0]);
    const o1 = Number(parts[1]);
    if (!Number.isNaN(o0) && !Number.isNaN(o1)) {
      if (o0 === 0 || o0 === 127) return true;
      if (o0 === 198 && (o1 === 18 || o1 === 19)) return true;
    }
  }
  return false;
}

export function isPlaceholderNode(node: FlxOutboundNode): boolean {
  if (node.isBuiltin) return false;
  const lower = node.name.trim().toLowerCase();
  if (lower === 'direct' || lower === 'reject') return false;
  if (node.isInfoNode || node.port <= 0 || isPlaceholderServer(node.server)) return true;
  if (PLACEHOLDER_KEYWORDS.some((kw) => lower.includes(kw))) return true;
  const compact = lower.replace(/\s+/g, '');
  return compact.includes('gb|') || compact.includes('tb|') || compact.includes('gb/') || compact.includes('tb/');
}

export function resolveAutoFastest(
  nodes: ReadonlyArray<FlxOutboundNode>,
  policies: Record<string, FlxNodePolicy>
): FlxOutboundNode | null {
  const eligible = nodes.filter((n) => {
    if (n.isBuiltin || isPlaceholderNode(n)) return false;
    const pol = policies[n.name];
    return !pol || pol.modeOverride !== 'rule_only';
  });
  if (eligible.length === 0) return null;
  const measured = eligible.filter((n) => n.lastRttMs !== null && n.lastRttMs > 0);
  if (measured.length > 0) {
    measured.sort((a, b) => (a.lastRttMs ?? 999999) - (b.lastRttMs ?? 999999));
    return measured[0];
  }
  return eligible[0];
}

export function filterAndSortNodes(
  nodes: ReadonlyArray<FlxOutboundNode>,
  filterScope: FlxNodeFilterScope,
  filterValue: string,
  query: string,
  sortMode: FlxNodeSortMode
): FlxOutboundNode[] {
  let out = nodes.filter((n) => !n.isBuiltin && !isPlaceholderNode(n));
  if (filterScope === 'reachable') {
    out = out.filter((n) => n.lastRttMs !== null && n.lastRttMs > 0);
  } else if (filterScope === 'region' && filterValue) {
    out = out.filter((n) => n.regionIso.toLowerCase() === filterValue.toLowerCase());
  } else if (filterScope === 'protocol' && filterValue) {
    out = out.filter((n) => n.protocol.toLowerCase() === filterValue.toLowerCase());
  }
  const needle = query.trim().toLowerCase();
  if (needle) {
    out = out.filter((n) =>
      n.name.toLowerCase().includes(needle)
      || n.regionIso.toLowerCase().includes(needle)
      || n.protocol.toLowerCase().includes(needle)
    );
  }
  if (sortMode === 'latency') {
    out.sort((a, b) => (a.lastRttMs ?? 999999) - (b.lastRttMs ?? 999999));
  } else if (sortMode === 'name') {
    out.sort((a, b) => a.name.localeCompare(b.name));
  } else if (sortMode === 'region') {
    out.sort((a, b) => a.regionIso.localeCompare(b.regionIso));
  }
  return out;
}

export function formatShortPairCode(routingTag: string): string {
  const clean = routingTag.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, 8);
  return clean.length > 4 ? `${clean.slice(0, 4)}-${clean.slice(4)}` : clean;
}

export const HARMONY_NETWORK_GUIDE_STEPS: ReadonlyArray<string> = [
  '1. Enable Settings -> Apps -> flx -> Battery -> Allow background activity (KEEP_BACKGROUND_RUNNING).',
  '2. Allow Local Network & WLAN discovery in HarmonyOS Privacy Settings for LAN P2P mesh.',
  '3. Tap Retest Connectivity to verify bidirectional Mesh & VPN reachability.'
];
