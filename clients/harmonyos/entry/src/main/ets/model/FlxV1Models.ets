// SPDX-License-Identifier: Apache-2.0

import { AUTO_FASTEST_OUTBOUND } from './FlxWave18Models';
import type { FlxForegroundMode, FlxNodeStrategy, FlxOutboundNode } from './FlxWave18Models';
import { formatLatencyMs } from './FlxWave86L1Models';
import { translateHarmony } from '../i18n/FlxHarmonyI18n';

export type HarmonyFormFactor = 'phone' | 'tablet' | '2in1';
export type FlxV1NavTab = 'home' | 'proxy' | 'mesh' | 'feedback' | 'settings';
export type FlxV1SettingsTab = 'general' | 'open_access' | 'permissions' | 'logs' | 'advanced' | 'about';
export type FlxSubFetchVia = 'auto' | 'direct' | 'proxy';
export type FlxSubUserAgent = 'flx' | 'clash' | 'shadowrocket';

export interface FlxHarmonyReleaseScope {
  showBuiltinAi: boolean;
  showLiveConns: boolean;
  showV2Devices: boolean;
  showTrafficTakeoverToggle: boolean;
  openAccessHttpOnly: boolean;
  usesDesktopSidebar: boolean;
}

export function resolveHarmonyFormFactor(widthVp: number): HarmonyFormFactor {
  if (widthVp >= 900) {
    return '2in1';
  }
  if (widthVp >= 600) {
    return 'tablet';
  }
  return 'phone';
}

export interface HarmonyLayoutMetrics {
  usesSidebar: boolean;
  isExpanded: boolean;
  sidebarWidthVp: number;
  stageMaxWidthVp: number;
  stagePadVp: number;
  modalMaxWidthVp: number;
  meshGridCols: number;
}

export function resolveHarmonyLayoutMetrics(
  formFactor: HarmonyFormFactor,
  collapsed: boolean,
  customSidebarVp: number = 168
): HarmonyLayoutMetrics {
  const isExpanded = formFactor === '2in1';
  const usesSidebar = formFactor !== 'phone';
  const clampedSb = Math.max(156, Math.min(260, customSidebarVp > 0 ? customSidebarVp : 168));
  return {
    usesSidebar: usesSidebar,
    isExpanded: isExpanded,
    sidebarWidthVp: collapsed ? 72 : (isExpanded ? clampedSb : 168),
    stageMaxWidthVp: isExpanded ? 820 : 0,
    stagePadVp: isExpanded ? 24 : (usesSidebar ? 18 : 16),
    modalMaxWidthVp: usesSidebar ? 468 : 0,
    meshGridCols: isExpanded ? 2 : 1
  };
}

export function resolveHarmonyV1Scope(formFactor: HarmonyFormFactor): FlxHarmonyReleaseScope {
  const isPc = formFactor === '2in1';
  const isDesktopSidebar = formFactor === '2in1' || formFactor === 'tablet';
  return {
    showBuiltinAi: false,
    showLiveConns: false,
    showV2Devices: false,
    showTrafficTakeoverToggle: isPc,
    openAccessHttpOnly: !isPc,
    usesDesktopSidebar: isDesktopSidebar
  };
}

export const DESKTOP_PRIMARY_NAV: ReadonlyArray<FlxV1NavTab> = ['home', 'proxy', 'mesh'];
export const DESKTOP_FOOTER_NAV: ReadonlyArray<FlxV1NavTab> = ['feedback', 'settings'];
/** Phone uses 4 bottom tabs (`home | proxy | mesh | settings`) + draggable 40vp Feedback floating bubble. */
export const MOBILE_BOTTOM_TABS: ReadonlyArray<FlxV1NavTab> = ['home', 'proxy', 'mesh', 'settings'];
export const V1_SETTINGS_TABS: ReadonlyArray<FlxV1SettingsTab> = [
  'general', 'open_access', 'permissions', 'logs', 'advanced', 'about'
];

export interface FlxHomeSummaryCell {
  id: string;
  line1Label: string;
  line2Value: string;
  line3Detail: string;
}

export interface FlxSubscriptionItem {
  id: string;
  name: string;
  url: string;
  nodeNames: string[];
  fetchVia: FlxSubFetchVia;
  userAgent: FlxSubUserAgent;
  usedGb: number;
  totalGb: number;
  expiresDays: number;
  syncError: string;
  expanded: boolean;
}

export interface FlxRuleEntry {
  id: string;
  name: string;
  addresses: string[];
  apps: string[];
  action: 'proxy' | 'direct' | 'reject';
  exitTarget: string;
  strategy: FlxNodeStrategy;
  enabled: boolean;
}

export interface FlxRuleGroup {
  id: string;
  name: string;
  kind: 'builtin' | 'custom' | 'subscription';
  rules: FlxRuleEntry[];
}

export function createDefaultRuleGroups(): FlxRuleGroup[] {
  return [
    {
      id: 'default',
      name: '默认规则',
      kind: 'builtin',
      rules: [
        { id: 'r-cn', name: '国内直连', addresses: ['geosite:cn', 'geoip:cn'], apps: [], action: 'direct', exitTarget: AUTO_FASTEST_OUTBOUND, strategy: 'fastest', enabled: true },
        { id: 'r-ai', name: 'AI 服务', addresses: ['openai.com', 'anthropic.com'], apps: [], action: 'proxy', exitTarget: AUTO_FASTEST_OUTBOUND, strategy: 'fastest', enabled: true }
      ]
    }
  ];
}

export interface FlxFallbackRule {
  action: 'proxy' | 'direct' | 'reject';
  exitTarget: string;
  strategy: FlxNodeStrategy;
}

export interface FlxAuditEntry {
  id: string;
  timestamp: string;
  actor: 'human' | 'ai' | 'system';
  action: string;
  detail: string;
}

export interface FlxMobileBgPrefs {
  backgroundKeepalive: boolean;
  seamlessRoamSelfHeal: boolean;
}

export interface FlxDesktopStartupPrefs {
  launchAtLogin: boolean;
  silentToTray: boolean;
  onCloseAction: 'tray' | 'quit';
  trayShowSpeed: boolean;
}

export interface FlxRemoteRuleSet {
  id: string;
  name: string;
  url: string;
  format: string;
  outbound: string;
  updateIntervalHours: number;
}

export interface FlxMeshSelfDeviceConfig {
  deviceName: string;
  shieldsUp: boolean;
  allowExitNode: boolean;
  subnetSharingEnabled: boolean;
  subnetRoutes: string[];
  customRelayUrl: string;
  circleIds: string[];
  lanIps: Record<string, string>;
}

export function createDefaultMeshSelfConfig(): FlxMeshSelfDeviceConfig {
  const lanIps: Record<string, string> = {};
  lanIps['personal'] = '100.64.1.3';
  return {
    deviceName: 'My HarmonyOS Device',
    shieldsUp: false,
    allowExitNode: false,
    subnetSharingEnabled: false,
    subnetRoutes: ['192.168.1.0/24'],
    customRelayUrl: '',
    circleIds: ['personal'],
    lanIps: lanIps
  };
}

export interface FlxOpenAccessConfig {
  stdioEnabled: boolean;
  httpEnabled: boolean;
  httpPort: number;
  timeoutSec: number;
  httpLanCircles: string[];
  cliInstalled: boolean;
}

export interface FlxZeroTabFeedbackDraft {
  text: string;
  screenshots: string[];
  contact: string;
  includeDiagnostics: boolean;
  previewDiagnostics: boolean;
}

export interface FlxHarmonyPermissionItem {
  id: string;
  title: string;
  technicalKey: string;
  detail: string;
  granted: boolean;
}

export const HARMONY_SYSTEM_PERMISSIONS: ReadonlyArray<FlxHarmonyPermissionItem> = [
  { id: 'vpn_extension', title: 'HarmonyOS VPN Extension', technicalKey: 'VpnExtensionAbility (@kit.NetworkKit)', detail: 'System TUN packet takeover with socket protect() loop prevention and Fake-IP DNS.', granted: false },
  { id: 'background_task', title: 'Continuous Background Task', technicalKey: 'ohos.permission.KEEP_BACKGROUND_RUNNING', detail: 'Keep VPN tunnel, mesh keepalives, and local HTTP MCP alive in background.', granted: true },
  { id: 'distributed_sync', title: 'Distributed Device Continuation', technicalKey: 'ohos.permission.DISTRIBUTED_DATASYNC', detail: 'Continuity handoff across HarmonyOS Phone, Tablet, and 2in1 PC.', granted: true },
  { id: 'local_network', title: 'Local Network Mesh Discovery', technicalKey: 'ohos.permission.INTERNET (LAN P2P)', detail: 'Direct LAN peer discovery and per-circle HTTP MCP whitelist.', granted: true }
];

export interface FlxPcTrayPopoverModel {
  proxyEmpty: boolean;
  meshEmpty: boolean;
  proxyEmptyCta: string;
  meshEmptyCta: string;
  meshEmptySubtitle: string;
  routingMode: FlxForegroundMode;
  takeoverMode: 'sysproxy' | 'tun';
  openMainWindowLabel: string;
}

/** 2in1 PC system tray quick-control popover model (Scene 0 + Active parity). */
export function buildPcTrayPopoverModel(
  hasNodes: boolean,
  hasPeers: boolean,
  routingMode: FlxForegroundMode,
  virtualNicEnabled: boolean,
  locale: string
): FlxPcTrayPopoverModel {
  const t = (zh: string, en: string): string => translateHarmony(zh, en, locale);
  return {
    proxyEmpty: !hasNodes,
    meshEmpty: !hasPeers,
    proxyEmptyCta: `+ ${t('添加', 'Add')}`,
    meshEmptyCta: `+ ${t('添加', 'Add')}`,
    meshEmptySubtitle: t('尚未连接其他设备', 'No other devices connected'),
    routingMode: routingMode,
    takeoverMode: virtualNicEnabled ? 'tun' : 'sysproxy',
    openMainWindowLabel: t('打开主窗口', 'Open Main Window')
  };
}

export function detectUniversalInput(raw: string): 'empty' | 'subscription' | 'node' | 'mesh_pair' | 'unknown' {
  const trimmed = (raw || '').trim();
  if (trimmed.length === 0) {
    return 'empty';
  }
  const lower = trimmed.toLowerCase();
  if (lower.startsWith('flx://pair') || /^[a-z0-9]{4}-[a-z0-9]{4}$/i.test(trimmed)) {
    return 'mesh_pair';
  }
  if (lower.startsWith('http://') || lower.startsWith('https://')) {
    return 'subscription';
  }
  const protos = ['vless://', 'vmess://', 'trojan://', 'hysteria2://', 'hy2://', 'ss://', 'tuic://', 'wireguard://'];
  for (let i = 0; i < protos.length; i++) {
    if (lower.startsWith(protos[i])) {
      return 'node';
    }
  }
  return 'unknown';
}

export function buildHomeSummaryCells(
  connected: boolean,
  routingMode: FlxForegroundMode,
  selectedOutbound: string,
  activeNode: FlxOutboundNode | null,
  totalNodes: number,
  totalRules: number,
  nodeStrategy: FlxNodeStrategy = 'fastest',
  locale: string = 'en'
): FlxHomeSummaryCell[] {
  const t = (zh: string, en: string): string => translateHarmony(zh, en, locale);
  const isAuto = selectedOutbound.toLowerCase() === AUTO_FASTEST_OUTBOUND;
  const rtt = formatLatencyMs(activeNode ? activeNode.lastRttMs : null);
  const modeVal = routingMode === 'global' ? t('全局', 'Global') : (routingMode === 'direct' ? t('直连', 'Direct') : t('规则', 'Rule'));
  const modeSub = routingMode === 'global' ? t('全部流量走代理', 'All traffic via proxy')
    : (routingMode === 'direct' ? t('全部流量直接连接', 'All traffic direct') : `${totalRules} ${t('条规则', 'active rules')}`);
  const stratVal = !isAuto ? t('手动固定', 'Pinned')
    : (nodeStrategy === 'failover' ? t('故障转移', 'Failover') : (nodeStrategy === 'random' ? t('随机均衡', 'Load Balance') : t('速度优先', 'Fastest')));
  const stratSub = !isAuto ? t('固定单一节点', 'Fixed single node')
    : (nodeStrategy === 'failover' ? t('主节点异常时自动顺延切换', 'Auto fail over on error')
      : (nodeStrategy === 'random' ? t('在可用节点间随机分摊流量', 'Distribute randomly') : t('自动选择延迟最低节点', 'Auto pick lowest RTT')));
  return [
    { id: 'mode', line1Label: t('代理模式', 'Proxy Mode'), line2Value: modeVal, line3Detail: modeSub },
    { id: 'scope', line1Label: t('出口范围', 'Exit Scope'), line2Value: isAuto ? t('全部节点', 'All Nodes') : (activeNode ? activeNode.regionIso : t('手动', 'Manual')), line3Detail: `${totalNodes} ${t('个可用节点', 'available nodes')}` },
    { id: 'strategy', line1Label: t('节点策略', 'Node Strategy'), line2Value: stratVal, line3Detail: stratSub },
    { id: 'exit', line1Label: t('当前出口', 'Active Exit'), line2Value: connected ? (activeNode ? activeNode.name : t('自动', 'Auto')) : t('未开启', 'Off'), line3Detail: connected ? `${rtt} · ${activeNode ? activeNode.protocol : 'VLESS'}` : t('当前不经过 flx 代理，全部流量直接连接', 'Direct connection without flx proxy') }
  ];
}
