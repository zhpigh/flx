// SPDX-License-Identifier: Apache-2.0

import { AUTO_FASTEST_OUTBOUND } from './FlxWave18Models';
import type { FlxForegroundMode, FlxOutboundNode } from './FlxWave18Models';
import { formatLatencyMs } from './FlxWave86L1Models';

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
export const MOBILE_BOTTOM_TABS: ReadonlyArray<FlxV1NavTab> = ['home', 'proxy', 'mesh', 'feedback', 'settings'];
export const V1_SETTINGS_TABS: ReadonlyArray<FlxV1SettingsTab> = [
  'general', 'open_access', 'permissions', 'logs', 'advanced', 'about'
];

export interface FlxHomeSummaryCell {
  id: string;
  line1Label: string;
  line2Value: string;
  line3Detail: string;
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
}

export const HARMONY_SYSTEM_PERMISSIONS: ReadonlyArray<FlxHarmonyPermissionItem> = [
  {
    id: 'vpn_extension',
    title: 'HarmonyOS VPN Extension',
    technicalKey: 'VpnExtensionAbility (@kit.NetworkKit)',
    detail: 'System TUN packet takeover with socket protect() loop prevention and Fake-IP DNS.'
  },
  {
    id: 'background_task',
    title: 'Continuous Background Task',
    technicalKey: 'ohos.permission.KEEP_BACKGROUND_RUNNING',
    detail: 'Keep VPN tunnel, mesh keepalives, and local HTTP MCP alive in background.'
  },
  {
    id: 'distributed_sync',
    title: 'Distributed Device Continuation',
    technicalKey: 'ohos.permission.DISTRIBUTED_DATASYNC',
    detail: 'Continuity handoff across HarmonyOS Phone, Tablet, and 2in1 PC.'
  },
  {
    id: 'local_network',
    title: 'Local Network Mesh Discovery',
    technicalKey: 'ohos.permission.INTERNET (LAN P2P)',
    detail: 'Direct LAN peer discovery and per-circle HTTP MCP whitelist.'
  }
];

export function buildHomeSummaryCells(
  connected: boolean,
  routingMode: FlxForegroundMode,
  selectedOutbound: string,
  activeNode: FlxOutboundNode | null,
  totalNodes: number,
  totalRules: number
): FlxHomeSummaryCell[] {
  const isAuto = selectedOutbound.toLowerCase() === AUTO_FASTEST_OUTBOUND;
  const rtt = formatLatencyMs(activeNode ? activeNode.lastRttMs : null);
  return [
    {
      id: 'mode',
      line1Label: 'Proxy Mode',
      line2Value: routingMode === 'global' ? 'Global' : 'Rule',
      line3Detail: routingMode === 'global' ? 'All traffic via proxy' : `${totalRules} active rules`
    },
    {
      id: 'scope',
      line1Label: 'Exit Scope',
      line2Value: isAuto ? 'All Nodes' : (activeNode ? activeNode.regionIso : 'Manual'),
      line3Detail: `${totalNodes} available nodes`
    },
    {
      id: 'strategy',
      line1Label: 'Node Strategy',
      line2Value: isAuto ? 'Fastest' : 'Pinned',
      line3Detail: isAuto ? 'Auto pick lowest RTT' : 'Fixed single node'
    },
    {
      id: 'exit',
      line1Label: 'Active Exit',
      line2Value: connected ? (activeNode ? activeNode.name : 'Auto') : 'Off',
      line3Detail: connected ? `${rtt} · ${activeNode ? activeNode.protocol : 'VLESS'}` : 'Enable VPN to route'
    }
  ];
}
