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
import { HarmonyCopyBundle, resolveHarmonyCopy } from '../i18n/FlxHarmonyI18n';
import { FlxNodesPanel } from './FlxNodesPanel';
import { FlxRulesPanel } from './FlxRulesPanel';
import { FlxMeshPanel } from './FlxMeshPanel';
import { FlxV1SettingsPanel, FlxV1ZeroTabFeedbackPanel } from './FlxV1Panels';
import {
  FlxActiveExitSummary,
  FlxCircle,
  FlxOutboundGroup,
  computeActiveExitSummary,
  createDefaultPersonalCircle
} from '../model/FlxWave3031Models';
import {
  DESKTOP_FOOTER_NAV,
  DESKTOP_PRIMARY_NAV,
  FlxHarmonyReleaseScope,
  FlxHomeSummaryCell,
  FlxMeshSelfDeviceConfig,
  FlxOpenAccessConfig,
  FlxRemoteRuleSet,
  FlxSubFetchVia,
  FlxSubUserAgent,
  FlxV1NavTab,
  FlxV1SettingsTab,
  FlxZeroTabFeedbackDraft,
  HarmonyFormFactor,
  MOBILE_BOTTOM_TABS,
  buildHomeSummaryCells,
  resolveHarmonyV1Scope
} from '../model/FlxV1Models';

function createDefaultMeshSelfConfig(): FlxMeshSelfDeviceConfig {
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

interface DistributedProfilePayload {
  schemaVersion: number;
  routingMode: FlxForegroundMode;
  selectedOutbound: string;
  themeId: FlxThemeId;
  locale: string;
}

/**
 * Responsive HarmonyOS NEXT ArkUI V1 root page supporting 3-way form factors:
 * - `phone`: 5 bottom tabs (`home | proxy | mesh | feedback | settings`), Home 2x2 3-line uniform grid,
 *   Open Access HTTP-only, hides desktop System Proxy | Virtual NIC toggle.
 * - `tablet`: full-bleed 3-nav sidebar (`home | proxy | mesh` + footer `feedback | settings`),
 *   pushed 6-tab Settings, 4-column 3-line Home summary, hides desktop proxy/TUN toggle.
 * - `2in1` PC: full-bleed 3-nav sidebar, pushed 6-tab Settings, 4-column 3-line Home summary,
 *   Desktop `System Proxy | Virtual NIC` toggle, stdio+HTTP+CLI Open Access.
 */
@Entry
@Component
struct FlxMainPage {
  @State formFactor: HarmonyFormFactor = 'phone';
  @State activeTab: FlxV1NavTab = 'home';
  @State proxySubTab: number = 0;
  @State settingsOpen: boolean = false;
  @State settingsTab: FlxV1SettingsTab = 'general';
  @State themePreference: FlxThemeId = 'system';
  @State systemDark: boolean = true;
  @State connected: boolean = false;
  @State routingMode: FlxForegroundMode = 'rule';
  @State virtualNicEnabled: boolean = true;
  @State selectedOutbound: string = AUTO_FASTEST_OUTBOUND;
  @State locale: string = 'zh-Hans';
  @State brandSurged: boolean = false;
  @State reduceMotion: boolean = false;
  private brandThrottle: FlxYoukunMotionThrottle = new FlxYoukunMotionThrottle();

  @State subFetchVia: FlxSubFetchVia = 'auto';
  @State subUserAgent: FlxSubUserAgent = 'flx';
  @State remoteRuleSets: FlxRemoteRuleSet[] = [];
  @State openAccess: FlxOpenAccessConfig = {
    stdioEnabled: true,
    httpEnabled: false,
    httpPort: 7891,
    timeoutSec: 30,
    httpLanCircles: [],
    cliInstalled: false
  };
  @State meshSelf: FlxMeshSelfDeviceConfig = createDefaultMeshSelfConfig();
  @State feedbackDraft: FlxZeroTabFeedbackDraft = {
    text: '',
    screenshots: [],
    contact: '',
    includeDiagnostics: true,
    previewDiagnostics: false
  };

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

  private currentCopy(): HarmonyCopyBundle {
    return resolveHarmonyCopy(this.locale);
  }

  private currentScope(): FlxHarmonyReleaseScope {
    return resolveHarmonyV1Scope(this.formFactor);
  }

  private homeSummaryCells(): FlxHomeSummaryCell[] {
    const fastest = resolveAutoFastest(this.nodes, this.policies);
    return buildHomeSummaryCells(
      this.connected,
      this.routingMode,
      this.selectedOutbound,
      fastest,
      this.nodes.length,
      this.rules.length
    );
  }

  private activeExitSummary(): FlxActiveExitSummary {
    return computeActiveExitSummary(this.outboundGroups, this.circles);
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
    setTimeout(() => { this.brandSurged = false; }, Math.round(FLX_YOUKUN_MOTION_SPEC.durationMs * 0.38));
  }

  @Builder
  summaryCell(cell: FlxHomeSummaryCell, palette: FlxHarmonyPalette) {
    Column({ space: 3 }) {
      Text(cell.line1Label).fontSize(10.5).fontColor(palette.textMuted).maxLines(1)
      Text(cell.line2Value).fontSize(13).fontWeight(FontWeight.Medium).fontColor(palette.textPrimary).maxLines(1)
      Text(cell.line3Detail).fontSize(10.5).fontColor(palette.textSecondary).maxLines(1)
    }
    .padding(11)
    .layoutWeight(1)
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  stageContent(
    palette: FlxHarmonyPalette,
    copy: HarmonyCopyBundle,
    scope: FlxHarmonyReleaseScope,
    cells: FlxHomeSummaryCell[],
    activeExits: FlxActiveExitSummary
  ) {
    if (this.activeTab === 'home') {
      Column({ space: 14 }) {
        Row() {
          Row({ space: 8 }) {
            Image(palette.isDark ? $r('app.media.app_icon_dark') : $r('app.media.app_icon_light'))
              .width(22).height(22)
              .scale({ x: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakScale : 1.0, y: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakScale : 1.0 })
              .onClick(() => { this.triggerYoukunBrandMotion(); })
            Text('flx').fontSize(18).fontWeight(FontWeight.Medium).fontColor(palette.textPrimary)
          }
          Blank()
          Button(this.connected ? copy.disconnect : copy.connect)
            .height(36)
            .fontColor(palette.accentContrast)
            .backgroundColor(palette.accent)
            .borderRadius(8)
            .onClick(() => { this.connected = !this.connected; })
        }.width('100%')

        // Home Summary Grid: 4-col 3-line on Tablet/2in1 PC; 2x2 uniform 3-line on Phone
        Column() {
          if (scope.usesDesktopSidebar) {
            Row() {
              ForEach(cells, (c: FlxHomeSummaryCell) => { this.summaryCell(c, palette); }, (c: FlxHomeSummaryCell) => c.id)
            }.width('100%')
          } else {
            Row() {
              this.summaryCell(cells[0], palette);
              this.summaryCell(cells[1], palette);
            }.width('100%').borderWidth({ bottom: palette.hairlineVp }).borderColor(palette.borderHairline)
            Row() {
              this.summaryCell(cells[2], palette);
              this.summaryCell(cells[3], palette);
            }.width('100%')
          }
        }
        .width('100%')
        .backgroundColor(palette.bgElevated)
        .borderWidth(palette.hairlineVp)
        .borderColor(palette.borderHairline)
        .borderRadius(10)

        Row({ space: 6 }) {
          ForEach(FLX_UI_ROUTING_MODES as FlxForegroundMode[], (mode: FlxForegroundMode) => {
            Button(mode === 'rule' ? copy.modeRule : copy.modeGlobal)
              .layoutWeight(1).height(38)
              .fontColor(this.routingMode === mode ? palette.textPrimary : palette.textSecondary)
              .backgroundColor(this.routingMode === mode ? palette.bgSegActive : palette.bgTrack)
              .borderRadius(8)
              .onClick(() => { this.routingMode = mode; })
          }, (mode: FlxForegroundMode) => mode)
        }.width('100%')

        if (activeExits.capsuleVisible) {
          Row() {
            Text('Active Exits').fontSize(12).fontColor(palette.textPrimary)
            Blank()
            Text(`G:${activeExits.activeGroupCount} C:${activeExits.borrowedCircleCount}`).fontSize(11).fontColor(palette.textSecondary)
          }.width('100%').padding(10).backgroundColor(palette.bgElevated).borderRadius(8)
        }
      }
      .width('100%').padding(16).alignItems(HorizontalAlign.Start)
    } else if (this.activeTab === 'proxy') {
      Column({ space: 8 }) {
        Row({ space: 6 }) {
          Button('Nodes & Subs').height(32)
            .backgroundColor(this.proxySubTab === 0 ? palette.bgSegActive : palette.bgTrack)
            .fontColor(palette.textPrimary).onClick(() => { this.proxySubTab = 0; })
          Button('Rules & Rule DB').height(32)
            .backgroundColor(this.proxySubTab === 1 ? palette.bgSegActive : palette.bgTrack)
            .fontColor(palette.textPrimary).onClick(() => { this.proxySubTab = 1; })
        }.padding({ left: 16, top: 10 })
        if (this.proxySubTab === 0) {
          FlxNodesPanel({ palette: palette, copy: copy, selectedOutbound: $selectedOutbound, nodes: $nodes, policies: $policies, outboundGroups: $outboundGroups, circles: $circles }).layoutWeight(1)
        } else {
          FlxRulesPanel({ palette: palette, rules: $rules, policies: $policies }).layoutWeight(1)
        }
      }.width('100%').layoutWeight(1)
    } else if (this.activeTab === 'mesh') {
      FlxMeshPanel({
        palette: palette, copy: copy, pairCode: $pairCode, peers: $peers,
        subSummaries: $subSummaries, shareRequests: $shareRequests,
        circles: $circles, selectedCircleId: $selectedCircleId, outboundGroups: this.outboundGroups
      }).layoutWeight(1)
    } else if (this.activeTab === 'feedback') {
      FlxV1ZeroTabFeedbackPanel({ palette: palette, draft: $feedbackDraft })
    } else {
      FlxV1SettingsPanel({
        palette: palette, scope: scope, themePreference: $themePreference, settingsTab: $settingsTab,
        virtualNicEnabled: $virtualNicEnabled, subFetchVia: $subFetchVia, subUserAgent: $subUserAgent,
        openAccess: $openAccess, meshSelf: $meshSelf, remoteRuleSets: $remoteRuleSets,
        onBack: () => { this.settingsOpen = false; }
      })
    }
  }

  build() {
    Column() {
      if (this.currentScope().usesDesktopSidebar) {
        if (this.settingsOpen) {
          Column() {
            FlxV1SettingsPanel({
              palette: this.currentPalette(), scope: this.currentScope(), themePreference: $themePreference, settingsTab: $settingsTab,
              virtualNicEnabled: $virtualNicEnabled, subFetchVia: $subFetchVia, subUserAgent: $subUserAgent,
              openAccess: $openAccess, meshSelf: $meshSelf, remoteRuleSets: $remoteRuleSets,
              onBack: () => { this.settingsOpen = false; }
            })
          }.width('100%').height('100%').backgroundColor(this.currentPalette().bgCanvas)
        } else {
          Row() {
            Column({ space: 4 }) {
              Text('flx').fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.currentPalette().textPrimary).padding(10)
              ForEach(DESKTOP_PRIMARY_NAV as FlxV1NavTab[], (tab: FlxV1NavTab) => {
                Button(tab).width('100%').height(36)
                  .fontColor(this.activeTab === tab ? this.currentPalette().textPrimary : this.currentPalette().textSecondary)
                  .backgroundColor(this.activeTab === tab ? this.currentPalette().bgSidebarActive : Color.Transparent)
                  .borderRadius(7)
                  .onClick(() => { this.activeTab = tab; })
              }, (tab: FlxV1NavTab) => tab)
              Blank()
              ForEach(DESKTOP_FOOTER_NAV as FlxV1NavTab[], (tab: FlxV1NavTab) => {
                Button(tab).width('100%').height(36)
                  .fontColor(this.currentPalette().textSecondary).backgroundColor(Color.Transparent).borderRadius(7)
                  .onClick(() => {
                    if (tab === 'settings') { this.settingsOpen = true; } else { this.activeTab = tab; }
                  })
              }, (tab: FlxV1NavTab) => tab)
            }
            .width(156).height('100%').padding(8).backgroundColor(this.currentPalette().bgSidebar)
            .borderWidth({ right: this.currentPalette().hairlineVp }).borderColor(this.currentPalette().borderHairline)

            Column() {
              this.stageContent(
                this.currentPalette(),
                this.currentCopy(),
                this.currentScope(),
                this.homeSummaryCells(),
                this.activeExitSummary()
              );
            }
              .layoutWeight(1).height('100%').backgroundColor(this.currentPalette().bgCanvas)
          }.width('100%').height('100%')
        }
      } else {
        Column() {
          Column() {
            this.stageContent(
              this.currentPalette(),
              this.currentCopy(),
              this.currentScope(),
              this.homeSummaryCells(),
              this.activeExitSummary()
            );
          }.layoutWeight(1).width('100%')
          Row({ space: 4 }) {
            ForEach(MOBILE_BOTTOM_TABS as FlxV1NavTab[], (tab: FlxV1NavTab) => {
              Button(tab).layoutWeight(1).height(44).fontSize(11)
                .fontColor(this.activeTab === tab ? this.currentPalette().textPrimary : this.currentPalette().textSecondary)
                .backgroundColor(this.activeTab === tab ? this.currentPalette().bgSidebarActive : Color.Transparent)
                .onClick(() => { this.activeTab = tab; })
            }, (tab: FlxV1NavTab) => tab)
          }
          .width('100%').padding(6).backgroundColor(this.currentPalette().bgSidebar)
          .borderWidth({ top: this.currentPalette().hairlineVp }).borderColor(this.currentPalette().borderHairline)
        }.width('100%').height('100%').backgroundColor(this.currentPalette().bgCanvas)
      }
    }.width('100%').height('100%')
  }
}
