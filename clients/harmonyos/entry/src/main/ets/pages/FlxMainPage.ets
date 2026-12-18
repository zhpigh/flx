// SPDX-License-Identifier: Apache-2.0

import { FLX_THEME_IDS, FlxHarmonyPalette, FlxThemeId, resolveHarmonyPalette } from '../theme/FlxThemeTokens';
import { FLX_YOUKUN_MOTION_SPEC, FlxYoukunMotionThrottle } from '../theme/FlxYoukunMotion';
import {
  AUTO_FASTEST_OUTBOUND,
  FLX_UI_ROUTING_MODES,
  FlxForegroundMode,
  FlxMeshPeer,
  FlxNodePolicy,
  FlxOutboundNode,
  FlxPermanentPairCode,
  FlxSubShareRequest,
  FlxSubscriptionSummary,
  FlxUserRule,
  normalizeForegroundMode,
  resolveAutoFastest
} from '../model/FlxWave18Models';
import { resolveHarmonyCopy } from '../i18n/FlxHarmonyI18n';
import { FlxNodesPanel } from './FlxNodesPanel';
import { FlxRulesPanel } from './FlxRulesPanel';
import { FlxMeshPanel } from './FlxMeshPanel';
import { FlxFeedbackSection } from './FlxWave3031Panels';
import {
  FlxCircle,
  FlxOutboundGroup,
  computeActiveExitSummary,
  createDefaultPersonalCircle
} from '../model/FlxWave3031Models';
import { formatLatencyMs } from '../model/FlxWave86L1Models';

type DeviceBreakpoint = 'phone' | 'pc' | 'tv';
type MainTab = 'connect' | 'nodes' | 'rules' | 'mesh';

interface DistributedProfilePayload {
  schemaVersion: number;
  routingMode: FlxForegroundMode;
  selectedOutbound: string;
  themeId: FlxThemeId;
  locale: string;
}

/**
 * Responsive HarmonyOS NEXT ArkUI root page (Phone / Tablet / 2in1 PC / Smart TV):
 * - Pure 2-mode foreground switch (`rule` | `global`)
 * - Pinned `Auto Select (Fastest)` (`auto:fastest`) skipping info banner nodes
 * - 4-tab navigation (Connect / Nodes / Rules / Mesh) with zero bare trash icons
 * - 6 canonical themes + BCP-47 multi-language + distributed continuation (`onContinue`).
 */
@Entry
@Component
struct FlxMainPage {
  @State breakpoint: DeviceBreakpoint = 'phone';
  @State activeTab: MainTab = 'connect';
  @State themePreference: FlxThemeId = 'system';
  @State systemDark: boolean = true;
  @State connected: boolean = false;
  @State routingMode: FlxForegroundMode = 'rule';
  @State selectedOutbound: string = AUTO_FASTEST_OUTBOUND;
  @State activeAiLeases: number = 0;
  @State locale: string = 'zh-Hans';
  @State focusedControl: string = 'power';
  @State brandSurged: boolean = false;
  @State reduceMotion: boolean = false;
  private brandThrottle: FlxYoukunMotionThrottle = new FlxYoukunMotionThrottle();

  @State nodes: FlxOutboundNode[] = [
    { name: 'JP-Tokyo-01', server: '203.0.113.10', port: 443, protocol: 'VLESS', regionIso: 'JP', group: 'Primary', lastRttMs: 36, isBuiltin: false, isInfoNode: false },
    { name: 'SG-Marina-01', server: '203.0.113.11', port: 443, protocol: 'Hysteria2', regionIso: 'SG', group: 'Primary', lastRttMs: 28, isBuiltin: false, isInfoNode: false }
  ];
  @State policies: Record<string, FlxNodePolicy> = {};
  @State rules: FlxUserRule[] = [
    { id: 'rule-gemini', enabled: true, condition: { type: 'service_pack', value: 'gemini' }, outbound: 'auto:US' }
  ];
  @State pairCode: FlxPermanentPairCode = {
    uri: 'flx://pair?tag=A4F9C2E1&permanent=1',
    routingTag: 'A4F9C2E1',
    pubkeyFingerprint: 'sha256:8f31c9e0',
    ttlSecs: 0,
    permanent: true,
    relayAutoSelected: true,
    showAdvancedRelay: false
  };
  @State peers: FlxMeshPeer[] = [
    { peerId: 'peer-matebook', displayName: 'MateBook Pro', virtualIp: '100.64.0.3', medium: 'lan_direct', rttMs: 3, lifecycleState: 'connected', ownership: 'mine', sharesEgress: true }
  ];
  @State subSummaries: FlxSubscriptionSummary[] = [
    { group: 'Primary', nodeCount: 2, regionTags: ['JP', 'SG'], urlHidden: true, autoSyncOwnDevices: true }
  ];
  @State shareRequests: FlxSubShareRequest[] = [];
  @State circles: FlxCircle[] = [createDefaultPersonalCircle()];
  @State selectedCircleId: string = 'personal';
  @State outboundGroups: FlxOutboundGroup[] = [];

  private currentPalette(): FlxHarmonyPalette {
    return resolveHarmonyPalette(this.themePreference, this.systemDark);
  }

  private isTv(): boolean {
    return this.breakpoint === 'tv';
  }

  exportDistributedPayload(): string {
    const payload: DistributedProfilePayload = {
      schemaVersion: 2,
      routingMode: normalizeForegroundMode(this.routingMode),
      selectedOutbound: this.selectedOutbound,
      themeId: this.themePreference,
      locale: this.locale
    };
    return JSON.stringify(payload);
  }

  private triggerYoukunBrandMotion(): void {
    if (!this.brandThrottle.canTrigger(Date.now(), this.reduceMotion)) return;
    this.brandSurged = true;
    setTimeout(() => {
      this.brandSurged = false;
    }, Math.round(FLX_YOUKUN_MOTION_SPEC.durationMs * 0.38));
  }

  build() {
    const palette = this.currentPalette();
    const copy = resolveHarmonyCopy(this.locale);
    const fastest = resolveAutoFastest(this.nodes, this.policies);
    const activeExits = computeActiveExitSummary(this.outboundGroups, this.circles);
    const padInline = this.isTv() ? 96 : 20;
    const padBlock = this.isTv() ? 54 : 20;
    const bodySize = this.isTv() ? 24 : 15;
    const headingSize = this.isTv() ? 38 : 24;
    const controlHeight = this.isTv() ? 68 : 48;

    Column({ space: this.isTv() ? 24 : 16 }) {
      // Top bar: official dual-theme Youkun brand mark + 6-theme cycler
      Row() {
        Row({ space: 8 }) {
          Image(
            palette.themeId === 'light' || palette.themeId === 'warm-paper'
              ? $r('app.media.app_icon_light')
              : $r('app.media.app_icon_dark')
          )
            .width(this.isTv() ? 36 : 22)
            .height(this.isTv() ? 36 : 22)
            .scale({ x: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakScale : 1.0, y: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakScale : 1.0 })
            .rotate({ angle: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakRotateDeg : 0 })
            .translate({ x: this.brandSurged ? 1.0 : 0, y: this.brandSurged ? -0.7 : 0 })
            .onClick(() => { this.triggerYoukunBrandMotion(); })
          Text('flx')
            .fontSize(this.isTv() ? 28 : 18)
            .fontWeight(FontWeight.Medium)
            .fontColor(palette.textPrimary)
        }
        Blank()
        Button(this.themePreference)
          .height(controlHeight)
          .fontSize(this.isTv() ? 20 : 13)
          .fontColor(palette.textSecondary)
          .backgroundColor(palette.bgSubtle)
          .onClick(() => {
            const idx = FLX_THEME_IDS.indexOf(this.themePreference);
            this.themePreference = FLX_THEME_IDS[(idx + 1) % FLX_THEME_IDS.length];
          })
      }
      .width('100%')

      // Navigation tabs
      Row({ space: 6 }) {
        ForEach(['connect', 'nodes', 'rules', 'mesh'] as MainTab[], (tab: MainTab) => {
          Button(tab === 'connect' ? copy.tabConnect : tab === 'nodes' ? copy.tabNodes : tab === 'rules' ? copy.tabRules : copy.tabMesh)
            .layoutWeight(1)
            .height(44)
            .fontColor(this.activeTab === tab ? palette.textPrimary : palette.textSecondary)
            .backgroundColor(this.activeTab === tab ? palette.bgRaised : palette.bgSubtle)
            .borderRadius(8)
            .onClick(() => { this.activeTab = tab; })
        })
      }
      .width('100%')

      if (this.activeTab === 'connect') {
        Column({ space: this.isTv() ? 24 : 16 }) {
          Row({ space: 12 }) {
            Text(fastest ? fastest.regionIso : 'AUTO')
              .fontSize(this.isTv() ? 24 : 13)
              .fontWeight(FontWeight.Medium)
              .fontColor(palette.textPrimary)
              .backgroundColor(palette.bgSubtle)
              .padding({ left: 10, right: 10, top: 4, bottom: 4 })
              .borderRadius(6)
            Text(this.selectedOutbound === AUTO_FASTEST_OUTBOUND ? copy.autoSelectTitle : this.selectedOutbound)
              .fontSize(headingSize)
              .fontWeight(FontWeight.Medium)
              .fontColor(palette.textPrimary)
          }

          Text(this.connected ? `${formatLatencyMs(fastest?.lastRttMs)}  ${fastest?.protocol ?? 'VLESS'}  198.18.0.1` : 'Disconnected')
            .fontSize(bodySize)
            .fontColor(palette.textSecondary)

          Button(this.connected ? copy.disconnect : copy.connect)
            .width('100%')
            .height(this.isTv() ? 72 : 50)
            .fontSize(this.isTv() ? 24 : 16)
            .fontWeight(FontWeight.Medium)
            .fontColor(palette.accentContrast)
            .backgroundColor(palette.accent)
            .borderRadius(12)
            .onClick(() => { this.connected = !this.connected; })

          // Pure 2-mode foreground switch: Rule | Global
          Row({ space: this.isTv() ? 24 : 8 }) {
            ForEach(FLX_UI_ROUTING_MODES as FlxForegroundMode[], (mode: FlxForegroundMode) => {
              Button(mode === 'rule' ? copy.modeRule : copy.modeGlobal)
                .layoutWeight(1)
                .height(controlHeight)
                .fontSize(this.isTv() ? 22 : 14)
                .fontColor(this.routingMode === mode ? palette.textPrimary : palette.textSecondary)
                .backgroundColor(this.routingMode === mode ? palette.bgRaised : palette.bgElevated)
                .borderRadius(10)
                .onClick(() => { this.routingMode = mode; })
            })
          }
          .width('100%')

          Row() {
            Text('AI Temporary Leases').fontSize(bodySize).fontColor(palette.textPrimary)
            Blank()
            if (this.activeAiLeases === 0) {
              Text('None active').fontSize(13).fontColor(palette.textSecondary)
            } else {
              Button('Preempt & Rollback')
                .height(controlHeight)
                .fontColor(palette.statusAmber)
                .backgroundColor(Color.Transparent)
                .onClick(() => { this.activeAiLeases = 0; })
            }
          }
          .width('100%')
          .padding({ top: 12, bottom: 12 })
          .borderWidth(this.isTv() ? 0 : { top: 1, bottom: 1 })
          .borderColor(palette.borderHairline)

          if (activeExits.capsuleVisible) {
            Row() {
              Text('Active Exits').fontSize(13).fontColor(palette.textPrimary)
              Blank()
              Text(`G:${activeExits.activeGroupCount} C:${activeExits.borrowedCircleCount}`).fontSize(12).fontColor(palette.textSecondary)
            }.width('100%').padding(10).backgroundColor(palette.bgSubtle).borderRadius(8)
          }

          FlxFeedbackSection({
            palette: palette,
            copy: copy,
            locale: this.locale,
            knownHosts: this.nodes.map((n) => n.server)
          })
        }
        .width('100%')
        .layoutWeight(1)
        .alignItems(HorizontalAlign.Start)
      } else if (this.activeTab === 'nodes') {
        FlxNodesPanel({ palette: palette, copy: copy, selectedOutbound: $selectedOutbound, nodes: $nodes, policies: $policies, outboundGroups: $outboundGroups, circles: $circles })
          .layoutWeight(1)
      } else if (this.activeTab === 'rules') {
        FlxRulesPanel({ palette: palette, rules: $rules, policies: $policies })
          .layoutWeight(1)
      } else {
        FlxMeshPanel({
          palette: palette,
          copy: copy,
          pairCode: $pairCode,
          peers: $peers,
          subSummaries: $subSummaries,
          shareRequests: $shareRequests,
          circles: $circles,
          selectedCircleId: $selectedCircleId,
          outboundGroups: this.outboundGroups
        })
          .layoutWeight(1)
      }
    }
    .width('100%')
    .height('100%')
    .backgroundColor(palette.bgCanvas)
    .padding({ left: padInline, right: padInline, top: padBlock, bottom: padBlock })
  }
}
