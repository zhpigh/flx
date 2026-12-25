// SPDX-License-Identifier: Apache-2.0

import { window } from '@kit.ArkUI';
import {
  FlxHarmonyPalette, FlxThemeId, buildSystemBarProperties, resolveHarmonyPalette
} from '../theme/FlxThemeTokens';
import { FLX_YOUKUN_MOTION_SPEC, FlxYoukunMotionThrottle } from '../theme/FlxYoukunMotion';
import {
  AUTO_FASTEST_OUTBOUND, FLX_UI_ROUTING_MODES, FlxForegroundMode, FlxMeshPeer, FlxNodePolicy,
  FlxOutboundNode, FlxPermanentPairCode, FlxSubShareRequest, FlxSubscriptionSummary, FlxUserRule,
  normalizeForegroundMode, resolveAutoFastest
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle, resolveHarmonyCopy } from '../i18n/FlxHarmonyI18n';
import { FlxNodesPanel } from './FlxNodesPanel';
import { FlxRulesPanel } from './FlxRulesPanel';
import { FlxMeshPanel } from './FlxMeshPanel';
import { FlxV1SettingsPanel, FlxV1ZeroTabFeedbackPanel } from './FlxV1Panels';
import { FlxPairTab } from '../model/FlxNearbyPairModels';
import {
  FlxHarmonyMeshEmptyCard, FlxHarmonyMobileProxyHero, FlxHarmonyProxyEmptyCard,
  FlxHarmonySceneZeroPanel, FlxHarmonyToastOverlay
} from './FlxHomeEmptyPanels';
import { FlxPairModal } from './FlxPairModal';
import { FlxDesktopSidebar, FlxMobileBottomTabBar, FlxMobileTopChromeHeader } from './FlxThemeChrome';
import {
  FlxActiveExitSummary, FlxCircle, FlxOutboundGroup, computeActiveExitSummary, createDefaultPersonalCircle
} from '../model/FlxWave3031Models';
import {
  FlxHarmonyReleaseScope, FlxHomeSummaryCell, FlxMeshSelfDeviceConfig, FlxOpenAccessConfig,
  FlxRemoteRuleSet, FlxSubFetchVia, FlxSubUserAgent, FlxV1NavTab, FlxV1SettingsTab,
  FlxZeroTabFeedbackDraft, HarmonyFormFactor, buildHomeSummaryCells, createDefaultMeshSelfConfig,
  resolveHarmonyV1Scope
} from '../model/FlxV1Models';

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
  @State isSidebarCollapsed: boolean = false;
  @State @Watch('syncSystemBarChrome') themePreference: FlxThemeId = 'system';
  @State @Watch('syncSystemBarChrome') systemDark: boolean = false;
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
  @State openAccess: FlxOpenAccessConfig = { stdioEnabled: true, httpEnabled: false, httpPort: 7891, timeoutSec: 30, httpLanCircles: [], cliInstalled: false };
  @State meshSelf: FlxMeshSelfDeviceConfig = createDefaultMeshSelfConfig();
  @State feedbackDraft: FlxZeroTabFeedbackDraft = { text: '', screenshots: [], contact: '', includeDiagnostics: true, previewDiagnostics: false };
  @State nodes: FlxOutboundNode[] = [
    { name: 'JP-Tokyo-01', server: '203.0.113.10', port: 443, protocol: 'VLESS', regionIso: 'JP', group: 'Primary', lastRttMs: 36, isBuiltin: false, isInfoNode: false },
    { name: 'SG-Marina-01', server: '203.0.113.11', port: 443, protocol: 'Hysteria2', regionIso: 'SG', group: 'Primary', lastRttMs: 28, isBuiltin: false, isInfoNode: false }
  ];
  @State policies: Record<string, FlxNodePolicy> = {};
  @State rules: FlxUserRule[] = [{ id: 'rule-gemini', enabled: true, condition: { type: 'service_pack', value: 'gemini' }, outbound: 'auto:US' }];
  @State pairCode: FlxPermanentPairCode = { uri: 'flx://pair?tag=A4F9C2E1&permanent=1', routingTag: 'A4F9C2E1', pubkeyFingerprint: 'sha256:8f31c9e0', ttlSecs: 0, permanent: true, relayAutoSelected: true, showAdvancedRelay: false };
  @State peers: FlxMeshPeer[] = [{ peerId: 'peer-matebook', displayName: 'MateBook Pro', virtualIp: '100.64.0.3', medium: 'lan_direct', rttMs: 3, lifecycleState: 'connected', ownership: 'mine', sharesEgress: true }];
  @State subSummaries: FlxSubscriptionSummary[] = [{ group: 'Primary', nodeCount: 2, regionTags: ['JP', 'SG'], urlHidden: true, autoSyncOwnDevices: true }];
  @State shareRequests: FlxSubShareRequest[] = [];
  @State circles: FlxCircle[] = [createDefaultPersonalCircle()];
  @State selectedCircleId: string = 'personal';
  @State outboundGroups: FlxOutboundGroup[] = [];
  @State showPairModal: boolean = false;
  @State pairInitialTab: FlxPairTab = 'join';
  @State toastText: string = '';

  aboutToAppear(): void {
    const storedDark = AppStorage.get<boolean>('flxSystemDark');
    if (storedDark !== undefined) {
      this.systemDark = storedDark;
    }
    this.syncSystemBarChrome();
  }

  private showToast(msg: string): void {
    this.toastText = msg;
    setTimeout(() => {
      if (this.toastText === msg) {
        this.toastText = '';
      }
    }, 2000);
  }

  private openPairModal(tab: FlxPairTab): void {
    this.pairInitialTab = tab;
    this.showPairModal = true;
  }

  private isEnglish(): boolean {
    return this.locale.toLowerCase().startsWith('en');
  }

  private syncSystemBarChrome(): void {
    AppStorage.setOrCreate<FlxThemeId>('flxThemePreference', this.themePreference);
    const mainWin = AppStorage.get<window.Window>('flxMainWindow');
    if (!mainWin) {
      return;
    }
    const props = buildSystemBarProperties(this.currentPalette());
    mainWin.setWindowSystemBarProperties({
      statusBarColor: props.statusBarColor,
      statusBarContentColor: props.statusBarContentColor,
      navigationBarColor: props.navigationBarColor,
      navigationBarContentColor: props.navigationBarContentColor
    }).catch(() => {
      // Ignore transient window lifecycle errors.
    });
  }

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
  homeTabContent(
    palette: FlxHarmonyPalette,
    copy: HarmonyCopyBundle,
    scope: FlxHarmonyReleaseScope,
    cells: FlxHomeSummaryCell[],
    activeExits: FlxActiveExitSummary
  ) {
    if (this.nodes.length === 0 && this.peers.length === 0) {
      FlxHarmonySceneZeroPanel({
        palette: palette, isWide: scope.usesDesktopSidebar, isEn: this.isEnglish(),
        onAddProxy: () => { this.activeTab = 'proxy'; },
        onAddDevice: () => { this.openPairModal('join'); },
        onShareLink: () => { this.openPairModal('share'); }
      }).layoutWeight(1)
    } else {
      Column({ space: 12 }) {
        if (!scope.usesDesktopSidebar) {
          FlxHarmonyMobileProxyHero({ palette: palette, connected: $connected, isEn: this.isEnglish() })
        } else {
          Row() {
            Row({ space: 8 }) {
              Image(palette.isDark ? $r('app.media.app_icon_dark') : $r('app.media.app_icon_light'))
                .width(22).height(22)
                .scale({ x: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakScale : 1.0, y: this.brandSurged ? FLX_YOUKUN_MOTION_SPEC.wholePeakScale : 1.0 })
                .onClick(() => { this.triggerYoukunBrandMotion(); })
              Text('flx').fontSize(18).fontWeight(FontWeight.Medium).fontColor(palette.textPrimary)
            }
            Blank()
            Button(this.connected ? copy.disconnect : copy.connect).height(36)
              .fontColor(palette.accentContrast).backgroundColor(palette.accent).borderRadius(8)
              .onClick(() => { this.connected = !this.connected; })
          }.width('100%')
        }
        Column() {
          if (scope.usesDesktopSidebar) {
            Row() {
              ForEach(cells, (c: FlxHomeSummaryCell) => { this.summaryCell(c, palette); }, (c: FlxHomeSummaryCell) => c.id)
            }.width('100%')
          } else {
            Row() { this.summaryCell(cells[0], palette); this.summaryCell(cells[1], palette); }
              .width('100%').borderWidth({ bottom: palette.hairlinePx }).borderColor(palette.borderHairline)
            Row() { this.summaryCell(cells[2], palette); this.summaryCell(cells[3], palette); }.width('100%')
          }
        }.width('100%').backgroundColor(palette.bgElevated).borderWidth(palette.hairlinePx).borderColor(palette.borderHairline).borderRadius(10)
        if (this.nodes.length === 0) {
          FlxHarmonyProxyEmptyCard({ palette: palette, isEn: this.isEnglish(), sceneZero: false, onAddProxy: () => { this.activeTab = 'proxy'; } })
        }
        if (this.peers.length === 0) {
          FlxHarmonyMeshEmptyCard({
            palette: palette, isEn: this.isEnglish(), sceneZero: false,
            onAddDevice: () => { this.openPairModal('join'); }, onShareLink: () => { this.openPairModal('share'); }
          })
        }
        Row({ space: 6 }) {
          ForEach(FLX_UI_ROUTING_MODES as FlxForegroundMode[], (mode: FlxForegroundMode) => {
            Button(mode === 'rule' ? copy.modeRule : copy.modeGlobal).layoutWeight(1).height(38)
              .fontColor(this.routingMode === mode ? palette.textPrimary : palette.textSecondary)
              .backgroundColor(this.routingMode === mode ? palette.bgSegActive : palette.bgTrack).borderRadius(8)
              .onClick(() => { this.routingMode = mode; })
          }, (mode: FlxForegroundMode) => mode)
        }.width('100%')
        if (activeExits.capsuleVisible) {
          Row() {
            Text(copy.activeExitsTitle).fontSize(12).fontColor(palette.textPrimary)
            Blank()
            Text(`G:${activeExits.activeGroupCount} C:${activeExits.borrowedCircleCount}`).fontSize(11).fontColor(palette.textSecondary)
          }.width('100%').padding(10).backgroundColor(palette.bgElevated).borderRadius(8)
        }
      }.width('100%').padding(16).alignItems(HorizontalAlign.Start)
    }
  }

  @Builder
  stageContent(palette: FlxHarmonyPalette, copy: HarmonyCopyBundle, scope: FlxHarmonyReleaseScope, cells: FlxHomeSummaryCell[], activeExits: FlxActiveExitSummary) {
    if (this.activeTab === 'home') {
      this.homeTabContent(palette, copy, scope, cells, activeExits);
    } else if (this.activeTab === 'proxy') {
      Column({ space: 8 }) {
        Row({ space: 6 }) {
          Button(copy.nodesAndSubs).height(32).backgroundColor(this.proxySubTab === 0 ? palette.bgSegActive : palette.bgTrack).fontColor(palette.textPrimary).onClick(() => { this.proxySubTab = 0; })
          Button(copy.rulesAndDb).height(32).backgroundColor(this.proxySubTab === 1 ? palette.bgSegActive : palette.bgTrack).fontColor(palette.textPrimary).onClick(() => { this.proxySubTab = 1; })
        }.padding({ left: 16, top: 10 })
        if (this.proxySubTab === 0) {
          FlxNodesPanel({ palette: palette, copy: copy, selectedOutbound: $selectedOutbound, nodes: $nodes, policies: $policies, outboundGroups: $outboundGroups, circles: $circles }).layoutWeight(1)
        } else {
          FlxRulesPanel({ palette: palette, rules: $rules, policies: $policies }).layoutWeight(1)
        }
      }.width('100%').layoutWeight(1)
    } else if (this.activeTab === 'mesh') {
      FlxMeshPanel({
        palette: palette, copy: copy, isEn: this.isEnglish(), pairCode: $pairCode, peers: $peers,
        subSummaries: $subSummaries, shareRequests: $shareRequests, circles: $circles, selectedCircleId: $selectedCircleId,
        outboundGroups: this.outboundGroups, onOpenPairModal: (tab: FlxPairTab) => { this.openPairModal(tab); }
      }).layoutWeight(1)
    } else if (this.activeTab === 'feedback') {
      FlxV1ZeroTabFeedbackPanel({ palette: palette, draft: $feedbackDraft }).layoutWeight(1)
    } else {
      FlxV1SettingsPanel({
        palette: palette, scope: scope, locale: this.locale, themePreference: $themePreference, settingsTab: $settingsTab,
        virtualNicEnabled: $virtualNicEnabled, subFetchVia: $subFetchVia, subUserAgent: $subUserAgent,
        openAccess: $openAccess, meshSelf: $meshSelf, remoteRuleSets: $remoteRuleSets, onBack: () => { this.settingsOpen = false; }
      }).layoutWeight(1)
    }
  }

  build() {
    Stack({ alignContent: Alignment.Bottom }) {
      Column() {
        if (this.currentScope().usesDesktopSidebar) {
          if (this.formFactor === 'tablet') {
            FlxMobileTopChromeHeader({
              palette: this.currentPalette(), title: 'flx', showAction: this.activeTab === 'home',
              actionLabel: this.connected ? this.currentCopy().disconnect : this.currentCopy().connect,
              onAction: () => { this.connected = !this.connected; }
            })
          }
          if (this.settingsOpen) {
            Column() {
              FlxV1SettingsPanel({
                palette: this.currentPalette(), scope: this.currentScope(), locale: this.locale, themePreference: $themePreference, settingsTab: $settingsTab,
                virtualNicEnabled: $virtualNicEnabled, subFetchVia: $subFetchVia, subUserAgent: $subUserAgent,
                openAccess: $openAccess, meshSelf: $meshSelf, remoteRuleSets: $remoteRuleSets,
                onBack: () => { this.settingsOpen = false; }
              })
            }.width('100%').layoutWeight(1).backgroundColor(this.currentPalette().bgCanvas)
          } else {
            Row() {
              FlxDesktopSidebar({
                palette: this.currentPalette(), locale: this.locale, activeTab: $activeTab, settingsOpen: $settingsOpen,
                themePreference: $themePreference, isCollapsed: $isSidebarCollapsed, onThemeChanged: () => { this.syncSystemBarChrome(); }
              })
              Column() {
                this.stageContent(this.currentPalette(), this.currentCopy(), this.currentScope(), this.homeSummaryCells(), this.activeExitSummary());
              }.layoutWeight(1).height('100%').backgroundColor(this.currentPalette().bgCanvas)
            }.width('100%').layoutWeight(1)
          }
        } else {
          Column() {
            FlxMobileTopChromeHeader({
              palette: this.currentPalette(), title: this.activeTab === 'home' ? 'flx' : this.activeTab,
              showAction: this.activeTab === 'home',
              actionLabel: this.connected ? this.currentCopy().disconnect : this.currentCopy().connect,
              onAction: () => { this.connected = !this.connected; }
            })
            Column() {
              this.stageContent(this.currentPalette(), this.currentCopy(), this.currentScope(), this.homeSummaryCells(), this.activeExitSummary());
            }.layoutWeight(1).width('100%').backgroundColor(this.currentPalette().bgCanvas)
            FlxMobileBottomTabBar({ palette: this.currentPalette(), activeTab: $activeTab })
          }.width('100%').height('100%').backgroundColor(this.currentPalette().bgCanvas)
        }
      }.width('100%').height('100%')

      if (this.showPairModal) {
        Column() {
          FlxPairModal({
            palette: this.currentPalette(), isWide: this.currentScope().usesDesktopSidebar, isEn: this.isEnglish(),
            pairCode: $pairCode, initialTab: this.pairInitialTab,
            onClose: () => { this.showPairModal = false; },
            onToast: (msg: string) => { this.showToast(msg); },
            onRegenerate: () => {
              this.pairCode = {
                uri: 'flx://pair?tag=C8E1A4B2&permanent=1', routingTag: 'C8E1A4B2',
                pubkeyFingerprint: this.pairCode.pubkeyFingerprint, ttlSecs: 0, permanent: true,
                relayAutoSelected: true, showAdvancedRelay: this.pairCode.showAdvancedRelay
              };
              this.showToast(this.isEnglish() ? 'Pair link regenerated' : '已重新生成配对链接');
            },
            onJoinSubmit: (raw: string) => {
              if (raw.trim().length > 0) {
                this.showPairModal = false;
                this.showToast(this.isEnglish() ? 'Connecting device...' : '正在连接设备…');
              }
            }
          })
        }.width('100%').height('100%').padding(this.currentScope().usesDesktopSidebar ? 36 : 12).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.toastText.length > 0) {
        Column() {
          FlxHarmonyToastOverlay({ palette: this.currentPalette(), message: this.toastText })
        }.margin({ bottom: 72 }).hitTestBehavior(HitTestMode.None)
      }
    }.width('100%').height('100%')
    .onAreaChange((_oldVal: Area, newVal: Area) => {
      const w = Number(newVal.width);
      if (w > 0) {
        const next: HarmonyFormFactor = w < 600 ? 'phone' : (w < 840 ? 'tablet' : '2in1');
        if (next !== this.formFactor) { this.formFactor = next; }
      }
    })
  }
}
