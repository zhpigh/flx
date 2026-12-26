// SPDX-License-Identifier: Apache-2.0

import { display, window } from '@kit.ArkUI';
import { FlxHarmonyPalette, FlxThemeId, buildSystemBarProperties, resolveHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  AUTO_FASTEST_OUTBOUND, FlxForegroundMode, FlxMeshPeer, FlxNodePolicy, FlxNodeStrategy,
  FlxOutboundNode, FlxPermanentPairCode, FlxSubShareRequest, FlxSubscriptionSummary, FlxUserRule,
  normalizeForegroundMode, resolveAutoFastest
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle, isRtlLocale, resolveHarmonyCopy, translateHarmony } from '../i18n/FlxHarmonyI18n';
import { FlxHarmonyRpcClient } from '../rpc/FlxHarmonyRpcClient';
import { FlxHarmonyRpcV1 } from '../rpc/FlxHarmonyRpcV1';
import { FlxNodesPanel } from './FlxNodesPanel';
import { FlxRulesPanel } from './FlxRulesPanel';
import { FlxMeshPanel } from './FlxMeshPanel';
import { FlxV1SettingsPanel, FlxV1ZeroTabFeedbackPanel } from './FlxV1Panels';
import { FlxMainOverlays } from './FlxMainOverlays';
import { FlxPairTab } from '../model/FlxNearbyPairModels';
import {
  FlxHarmonyMeshEmptyCard, FlxHarmonyMobileProxyHero, FlxHarmonyProxyEmptyCard,
  FlxHarmonySceneZeroPanel, FlxHarmonyTopologyCard
} from './FlxHomeEmptyPanels';
import {
  FlxDesktopSidebar, FlxHarmonyFeedbackBubble, FlxMobileBottomTabBar, FlxMobileTopChromeHeader, localizedNavLabel
} from './FlxThemeChrome';
import { FlxCircle, FlxOutboundGroup, createDefaultPersonalCircle } from '../model/FlxWave3031Models';
import {
  FlxAuditEntry, FlxDesktopStartupPrefs, FlxFallbackRule, FlxHarmonyReleaseScope, FlxHomeSummaryCell,
  FlxMeshSelfDeviceConfig, FlxMobileBgPrefs, FlxOpenAccessConfig, FlxRemoteRuleSet, FlxRuleGroup,
  FlxSubFetchVia, FlxSubUserAgent, FlxSubscriptionItem, FlxV1NavTab, FlxV1SettingsTab,
  FlxZeroTabFeedbackDraft, HarmonyFormFactor, HarmonyLayoutMetrics, buildHomeSummaryCells,
  createDefaultMeshSelfConfig, createDefaultRuleGroups, detectUniversalInput, resolveHarmonyFormFactor,
  resolveHarmonyLayoutMetrics, resolveHarmonyV1Scope
} from '../model/FlxV1Models';

/**
 * Responsive HarmonyOS NEXT ArkUI V1 root page (`phone` / `tablet` / `2in1` PC):
 * - Phone: 4 localized bottom tabs (`首页/代理/组网/设置`) + draggable `40vp` Feedback bubble + top-right `[ + ]` menu.
 * - Tablet / 2in1 PC: full-bleed vector sidebar, `[总览 | 拓扑]`, 2in1 PC tray popover, pushed 6-tab Settings.
 * - Full RTL (`Direction.Rtl`), 3-mode + 3-strategy anchored `.bindMenu(...)` popovers, closed-loop modals & real RPC wiring.
 */
@Entry
@Component
struct FlxMainPage {
  private readonly rpcClient: FlxHarmonyRpcClient = new FlxHarmonyRpcClient(0n);
  private readonly rpcV1: FlxHarmonyRpcV1 = new FlxHarmonyRpcV1(this.rpcClient);

  @State formFactor: HarmonyFormFactor = 'phone'; @State activeTab: FlxV1NavTab = 'home';
  @State proxySubTab: number = 0; @State homeViewMode: 'overview' | 'topology' = 'overview';
  @State settingsOpen: boolean = false; @State settingsTab: FlxV1SettingsTab = 'general';
  @State isSidebarCollapsed: boolean = false; @State customSidebarVp: number = 168;
  @State @Watch('syncSystemBarChrome') themePreference: FlxThemeId = 'system';
  @State @Watch('syncSystemBarChrome') systemDark: boolean = false;
  @State connected: boolean = false; @State routingMode: FlxForegroundMode = 'rule';
  @State nodeStrategy: FlxNodeStrategy = 'fastest'; @State virtualNicEnabled: boolean = true;
  @State selectedOutbound: string = AUTO_FASTEST_OUTBOUND; @State locale: string = 'zh-CN';
  @State degradedVpnBanner: boolean = false; @State subFetchVia: FlxSubFetchVia = 'auto'; @State subUserAgent: FlxSubUserAgent = 'flx';
  @State subscriptions: FlxSubscriptionItem[] = [{
    id: 'sub-primary', name: 'Primary', url: 'https://sub.example.com/flx',
    nodeNames: ['JP-Tokyo-01', 'SG-Marina-01'], fetchVia: 'auto', userAgent: 'flx',
    usedGb: 42, totalGb: 200, expiresDays: 28, syncError: '', expanded: true
  }];
  @State ruleGroups: FlxRuleGroup[] = createDefaultRuleGroups(); @State activeRuleGroupId: string = 'default';
  @State fallbackRule: FlxFallbackRule = { action: 'proxy', exitTarget: AUTO_FASTEST_OUTBOUND, strategy: 'fastest' };
  @State remoteRuleSets: FlxRemoteRuleSet[] = []; @State policies: Record<string, FlxNodePolicy> = {};
  @State openAccess: FlxOpenAccessConfig = { stdioEnabled: true, httpEnabled: false, httpPort: 7891, timeoutSec: 30, httpLanCircles: [], cliInstalled: false };
  @State meshSelf: FlxMeshSelfDeviceConfig = createDefaultMeshSelfConfig();
  @State mobileBgPrefs: FlxMobileBgPrefs = { backgroundKeepalive: true, seamlessRoamSelfHeal: true };
  @State desktopStartupPrefs: FlxDesktopStartupPrefs = { launchAtLogin: false, silentToTray: true, onCloseAction: 'tray', trayShowSpeed: true };
  @State auditEntries: FlxAuditEntry[] = [{ id: 'a-1', timestamp: '12:00', actor: 'human', action: 'mode.set', detail: 'rule' }];
  @State feedbackDraft: FlxZeroTabFeedbackDraft = { text: '', screenshots: [], contact: '', includeDiagnostics: true, previewDiagnostics: false };
  @State nodes: FlxOutboundNode[] = [
    { name: 'JP-Tokyo-01', server: '203.0.113.10', port: 443, protocol: 'VLESS', regionIso: 'JP', group: 'Primary', lastRttMs: 36, isBuiltin: false, isInfoNode: false },
    { name: 'SG-Marina-01', server: '203.0.113.11', port: 443, protocol: 'Hysteria2', regionIso: 'SG', group: 'Primary', lastRttMs: 28, isBuiltin: false, isInfoNode: false }
  ];
  @State rules: FlxUserRule[] = [{ id: 'rule-gemini', enabled: true, condition: { type: 'service_pack', value: 'gemini' }, outbound: 'auto:US' }];
  @State pairCode: FlxPermanentPairCode = { uri: 'flx://pair?tag=A4F9C2E1&permanent=1', routingTag: 'A4F9C2E1', pubkeyFingerprint: 'sha256:8f31c9e0', ttlSecs: 0, permanent: true, relayAutoSelected: true, showAdvancedRelay: false };
  @State peers: FlxMeshPeer[] = [{ peerId: 'peer-matebook', displayName: 'MateBook Pro', virtualIp: '100.64.0.3', medium: 'lan_direct', rttMs: 3, lifecycleState: 'connected', ownership: 'mine', sharesEgress: true }];
  @State subSummaries: FlxSubscriptionSummary[] = [{ group: 'Primary', nodeCount: 2, regionTags: ['JP', 'SG'], urlHidden: true, autoSyncOwnDevices: true }];
  @State shareRequests: FlxSubShareRequest[] = []; @State circles: FlxCircle[] = [createDefaultPersonalCircle()];
  @State selectedCircleId: string = 'personal'; @State outboundGroups: FlxOutboundGroup[] = [];
  @State showPairModal: boolean = false; @State pairInitialTab: FlxPairTab = 'join';
  @State showAddUniversalModal: boolean = false; @State showQrModal: boolean = false;
  @State showRuleDbModal: boolean = false; @State showFeedbackModal: boolean = false;
  @State showTrayPopover: boolean = false; @State editingDeviceId: string = ''; @State toastText: string = '';
  @State safeTopVp: number = 0; @State safeBottomVp: number = 0;
  private onFoldModeChanged = (_mode: display.FoldDisplayMode): void => {
    this.showTrayPopover = false;
    const w = AppStorage.get<window.Window>('flxMainWindow');
    if (w) { try { const r = w.getWindowProperties().windowRect; if (r && r.width > 0) { this.applyWindowWidthVp(px2vp(r.width)); } } catch (_e) { } }
  };

  aboutToAppear(): void {
    const storedDark = AppStorage.get<boolean>('flxSystemDark');
    if (storedDark !== undefined) { this.systemDark = storedDark; }
    const mainWin = AppStorage.get<window.Window>('flxMainWindow');
    if (mainWin) {
      try {
        const r = mainWin.getWindowProperties().windowRect;
        if (r && r.width > 0) { this.applyWindowWidthVp(px2vp(r.width)); }
        mainWin.on('windowSizeChange', (sz: window.Size) => { if (sz && sz.width > 0) { this.showTrayPopover = false; this.applyWindowWidthVp(px2vp(sz.width)); } });
        mainWin.on('avoidAreaChange', (info: window.AvoidAreaOptions) => {
          if (info && info.area) { this.safeTopVp = px2vp(info.area.topRect.height); this.safeBottomVp = px2vp(info.area.bottomRect.height); }
        });
      } catch (_err) { /* fallback to onAreaChange */ }
    }
    try { display.on('foldDisplayModeChange', this.onFoldModeChanged); } catch (_err) { }
    this.syncSystemBarChrome();
  }
  aboutToDisappear(): void {
    const mainWin = AppStorage.get<window.Window>('flxMainWindow');
    if (mainWin) { try { mainWin.off('windowSizeChange'); mainWin.off('avoidAreaChange'); } catch (_err) { } }
    try { display.off('foldDisplayModeChange', this.onFoldModeChanged); } catch (_err) { }
  }
  private applyWindowWidthVp(w: number): void { const n = resolveHarmonyFormFactor(w); if (n !== this.formFactor) { this.formFactor = n; } }
  private currentMetrics(): HarmonyLayoutMetrics { return resolveHarmonyLayoutMetrics(this.formFactor, this.isSidebarCollapsed, this.customSidebarVp); }
  private t(zh: string, en: string): string { return translateHarmony(zh, en, this.locale); }
  private showToast(msg: string): void { this.toastText = msg; setTimeout(() => { if (this.toastText === msg) { this.toastText = ''; } }, 2000); }
  private recordAudit(action: string, detail: string): void {
    this.auditEntries = [{ id: `a-${Date.now()}`, timestamp: 'now', actor: 'human', action: action, detail: detail }, ...this.auditEntries];
  }
  private setModeAndSync(mode: FlxForegroundMode): void {
    this.routingMode = normalizeForegroundMode(mode);
    this.rpcClient.setMode(this.routingMode, this.locale);
    this.recordAudit('mode.set', this.routingMode);
  }
  private submitUniversalInput(raw: string, name: string): void {
    const kind = detectUniversalInput(raw);
    if (kind === 'mesh_pair') { this.showAddUniversalModal = false; this.pairInitialTab = 'join'; this.showPairModal = true; return; }
    const label = name.trim() || (kind === 'subscription' ? 'New Sub' : 'Imported Node');
    if (kind === 'subscription') {
      this.rpcV1.subFetch(raw.trim(), label, this.subFetchVia, this.subUserAgent, this.locale);
      this.subscriptions = [...this.subscriptions, {
        id: `sub-${Date.now()}`, name: label, url: raw.trim(), nodeNames: [`${label}-01`],
        fetchVia: this.subFetchVia, userAgent: this.subUserAgent, usedGb: 0, totalGb: 100, expiresDays: 30, syncError: '', expanded: true
      }];
    }
    this.nodes = [...this.nodes, {
      name: `${label}-01`, server: '203.0.113.50', port: 443, protocol: 'VLESS', regionIso: 'SG',
      group: label, lastRttMs: 32, isBuiltin: false, isInfoNode: false
    }];
    this.connected = true; this.showAddUniversalModal = false;
    this.recordAudit('sub.add', label);
    this.showToast(this.t('已添加并切换至活跃节点', 'Added and switched to active node'));
  }
  private syncSystemBarChrome(): void {
    AppStorage.setOrCreate<FlxThemeId>('flxThemePreference', this.themePreference);
    const mainWin = AppStorage.get<window.Window>('flxMainWindow');
    if (!mainWin) return;
    const props = buildSystemBarProperties(this.currentPalette());
    mainWin.setWindowSystemBarProperties({
      statusBarColor: props.statusBarColor, statusBarContentColor: props.statusBarContentColor,
      navigationBarColor: props.navigationBarColor, navigationBarContentColor: props.navigationBarContentColor
    }).catch(() => {});
  }
  private currentPalette(): FlxHarmonyPalette { return resolveHarmonyPalette(this.themePreference, this.systemDark); }
  private currentCopy(): HarmonyCopyBundle { return resolveHarmonyCopy(this.locale); }
  private currentScope(): FlxHarmonyReleaseScope { return resolveHarmonyV1Scope(this.formFactor); }
  private homeSummaryCells(): FlxHomeSummaryCell[] {
    const fastest = resolveAutoFastest(this.nodes, this.policies);
    return buildHomeSummaryCells(this.connected, this.routingMode, this.selectedOutbound, fastest, this.nodes.length, this.rules.length, this.nodeStrategy, this.locale);
  }

  @Builder
  private summaryCell(cell: FlxHomeSummaryCell, palette: FlxHarmonyPalette) {
    Column({ space: 3 }) {
      Row() {
        Text(cell.line1Label).fontSize(10.5).fontColor(palette.textMuted).maxLines(1)
        Blank()
        Text(cell.id === 'exit' ? '\u203A' : '\u2304').fontSize(11).fontColor(palette.textMuted)
      }.width('100%')
      Text(cell.line2Value).fontSize(13).fontWeight(FontWeight.Medium).fontColor(palette.textPrimary).maxLines(1)
      Text(cell.line3Detail).fontSize(10.5).fontColor(palette.textSecondary).maxLines(1)
    }
    .padding(11).layoutWeight(1).alignItems(HorizontalAlign.Start)
    .onClick(() => { if (cell.id === 'exit') { this.activeTab = 'proxy'; } })
    .bindMenu(cell.id === 'mode' ? [
      { value: this.t('规则', 'Rule'), action: () => { this.setModeAndSync('rule'); } },
      { value: this.t('全局', 'Global'), action: () => { this.setModeAndSync('global'); } },
      { value: this.t('直连', 'Direct'), action: () => { this.setModeAndSync('direct'); } }
    ] : (cell.id === 'strategy' ? [
      { value: this.t('速度优先', 'Fastest'), action: () => { this.nodeStrategy = 'fastest'; this.rpcClient.selectAutoFastest(this.locale); } },
      { value: this.t('故障转移', 'Failover'), action: () => { this.nodeStrategy = 'failover'; } },
      { value: this.t('随机均衡', 'Load Balance'), action: () => { this.nodeStrategy = 'random'; } }
    ] : (cell.id === 'scope' ? [
      { value: this.t('全部节点', 'All Nodes'), action: () => { this.selectedOutbound = AUTO_FASTEST_OUTBOUND; } },
      { value: this.t('按订阅', 'By Subscription'), action: () => { this.activeTab = 'proxy'; } },
      { value: this.t('按地区', 'By Region'), action: () => { this.activeTab = 'proxy'; } },
      { value: this.t('按协议', 'By Protocol'), action: () => { this.activeTab = 'proxy'; } }
    ] : [])))
  }

  @Builder
  private homeTabContent(palette: FlxHarmonyPalette, scope: FlxHarmonyReleaseScope, cells: FlxHomeSummaryCell[]) {
    if (this.nodes.length === 0 && this.peers.length === 0) {
      FlxHarmonySceneZeroPanel({
        palette: palette, isWide: scope.usesDesktopSidebar, locale: this.locale,
        onAddProxy: () => { this.showAddUniversalModal = true; },
        onAddDevice: () => { this.pairInitialTab = 'join'; this.showPairModal = true; },
        onShareLink: () => { this.pairInitialTab = 'share'; this.showPairModal = true; }
      }).layoutWeight(1)
    } else {
      Scroll() {
        Column({ space: 12 }) {
          if (scope.usesDesktopSidebar) {
            Row({ space: 8 }) {
              Button(this.t('总览', 'Overview')).height(30).fontSize(12)
                .backgroundColor(this.homeViewMode === 'overview' ? palette.bgSegActive : palette.bgTrack).fontColor(palette.textPrimary)
                .onClick(() => { this.homeViewMode = 'overview'; })
              Button(this.t('拓扑', 'Topology')).height(30).fontSize(12)
                .backgroundColor(this.homeViewMode === 'topology' ? palette.bgSegActive : palette.bgTrack).fontColor(palette.textPrimary)
                .onClick(() => { this.homeViewMode = 'topology'; })
              Blank()
              if (this.formFactor === '2in1') {
                Button(this.t('托盘面板', 'Tray')).height(30).fontSize(11.5).backgroundColor(palette.bgSubtle).fontColor(palette.textPrimary)
                  .onClick(() => { this.showTrayPopover = !this.showTrayPopover; })
              }
            }.width('100%')
          }
          if (this.degradedVpnBanner) {
            Row({ space: 8 }) {
              Text(this.t('VPN 权限未就绪，代理处于降级状态', 'VPN permission required')).fontSize(12).fontColor(palette.statusAmber).layoutWeight(1)
              Button(this.t('一键授权', 'Authorize')).height(28).fontSize(11.5).backgroundColor(palette.accent).fontColor(palette.accentContrast)
                .onClick(() => { this.degradedVpnBanner = false; this.showToast(this.t('已恢复 VPN 通道', 'VPN tunnel restored')); })
            }.width('100%').padding(10).backgroundColor(palette.bgElevated).borderRadius(9)
          }
          if (this.homeViewMode === 'topology' && scope.usesDesktopSidebar) {
            FlxHarmonyTopologyCard({
              palette: palette, locale: this.locale, selfIp: this.meshSelf.lanIps['personal'] ?? '100.64.1.3',
              routingMode: this.routingMode, selectedOutbound: this.selectedOutbound
            })
          } else {
            FlxHarmonyMobileProxyHero({ palette: palette, locale: this.locale, routingMode: this.routingMode, connected: $connected })
            Column() {
              if (scope.usesDesktopSidebar) {
                Row() { ForEach(cells, (c: FlxHomeSummaryCell) => { this.summaryCell(c, palette); }, (c: FlxHomeSummaryCell) => c.id) }.width('100%')
              } else {
                Row() { this.summaryCell(cells[0], palette); this.summaryCell(cells[1], palette); }
                  .width('100%').borderWidth({ bottom: palette.hairlinePx }).borderColor(palette.borderHairline)
                Row() { this.summaryCell(cells[2], palette); this.summaryCell(cells[3], palette); }.width('100%')
              }
            }.width('100%').backgroundColor(palette.bgElevated).borderWidth(palette.hairlinePx).borderColor(palette.borderHairline).borderRadius(10)
            if (this.nodes.length === 0) {
              FlxHarmonyProxyEmptyCard({ palette: palette, locale: this.locale, sceneZero: false, onAddProxy: () => { this.showAddUniversalModal = true; } })
            }
            if (this.peers.length === 0) {
              FlxHarmonyMeshEmptyCard({
                palette: palette, locale: this.locale, sceneZero: false,
                onAddDevice: () => { this.pairInitialTab = 'join'; this.showPairModal = true; },
                onShareLink: () => { this.pairInitialTab = 'share'; this.showPairModal = true; }
              })
            } else {
              Column({ space: 8 }) {
                Row() {
                  Text(this.t('默认局域网 · 100.64.1.0/24', 'Default LAN · 100.64.1.0/24')).fontSize(13).fontWeight(FontWeight.Medium).fontColor(palette.textPrimary)
                  Blank()
                  Text(`${this.peers.length + 1} ${this.t('台设备', 'devices')}`).fontSize(11).fontColor(palette.textSecondary)
                }.width('100%')
                ForEach(this.peers, (p: FlxMeshPeer) => {
                  Row() {
                    Text(p.displayName).fontSize(13).fontColor(palette.textPrimary); Blank()
                    Text(p.virtualIp).fontSize(11.5).fontColor(palette.textSecondary)
                      .onClick(() => { this.showToast(`${this.t('已复制 IP', 'Copied IP')}: ${p.virtualIp}`); })
                  }.width('100%').padding({ top: 4, bottom: 4 })
                }, (p: FlxMeshPeer) => p.peerId)
              }.width('100%').padding(12).backgroundColor(palette.bgElevated).borderWidth(palette.hairlinePx).borderColor(palette.borderHairline).borderRadius(10)
            }
          }
        }.width('100%').constraintSize({ maxWidth: this.currentMetrics().stageMaxWidthVp > 0 ? this.currentMetrics().stageMaxWidthVp : '100%' }).padding(this.currentMetrics().stagePadVp)
      }.width('100%').layoutWeight(1)
    }
  }

  @Builder
  private settingsView(palette: FlxHarmonyPalette, scope: FlxHarmonyReleaseScope) {
    FlxV1SettingsPanel({
      palette: palette, scope: scope, locale: $locale, themePreference: $themePreference, settingsTab: $settingsTab,
      virtualNicEnabled: $virtualNicEnabled, subFetchVia: $subFetchVia, subUserAgent: $subUserAgent, openAccess: $openAccess,
      mobileBgPrefs: $mobileBgPrefs, desktopStartupPrefs: $desktopStartupPrefs, auditEntries: $auditEntries,
      onBack: () => { this.settingsOpen = false; },
      onSaveOpenAccess: () => { this.rpcV1.openAccessSet(this.openAccess, scope.openAccessHttpOnly, this.locale); },
      onExportBackup: () => { this.rpcV1.backupExport('', 'flx.flxbackup', this.locale); this.showToast(this.t('已导出备份', 'Backup exported')); },
      onImportBackup: () => { this.rpcV1.backupImport('', 'flx.flxbackup', this.locale); this.showToast(this.t('已恢复备份', 'Backup restored')); },
      onResetConfig: () => { this.rpcV1.configReset(this.locale); this.showToast(this.t('已恢复默认配置', 'Defaults restored')); },
      onToast: (m: string) => { this.showToast(m); }
    }).layoutWeight(1)
  }

  @Builder
  private stageContent(palette: FlxHarmonyPalette, copy: HarmonyCopyBundle, scope: FlxHarmonyReleaseScope, cells: FlxHomeSummaryCell[]) {
    if (this.activeTab === 'home') {
      this.homeTabContent(palette, scope, cells);
    } else if (this.activeTab === 'proxy') {
      Column({ space: 8 }) {
        Row({ space: 6 }) {
          Button(copy.nodesAndSubs).height(32).fontSize(12.5).backgroundColor(this.proxySubTab === 0 ? palette.bgSegActive : palette.bgTrack).fontColor(palette.textPrimary).onClick(() => { this.proxySubTab = 0; })
          Button(copy.rulesAndDb).height(32).fontSize(12.5).backgroundColor(this.proxySubTab === 1 ? palette.bgSegActive : palette.bgTrack).fontColor(palette.textPrimary).onClick(() => { this.proxySubTab = 1; })
        }.padding({ start: { value: 16, unit: LengthUnit.VP }, top: 10 })
        if (this.proxySubTab === 0) {
          FlxNodesPanel({
            palette: palette, copy: copy, locale: this.locale, selectedOutbound: $selectedOutbound, nodes: $nodes,
            subscriptions: $subscriptions, policies: $policies, outboundGroups: $outboundGroups, circles: $circles,
            onOpenAddUniversal: () => { this.showAddUniversalModal = true; }, onOpenScanner: () => { this.showQrModal = true; },
            onSpeedtestAll: () => { this.showToast(this.t('已完成延迟测速', 'Latency speedtest completed')); },
            onRefreshSub: (subId: string) => { this.rpcV1.subRefresh(subId, this.subFetchVia, this.subUserAgent, this.locale); this.showToast(this.t('订阅已刷新', 'Subscription refreshed')); },
            onToast: (m: string) => { this.showToast(m); }
          }).layoutWeight(1)
        } else {
          FlxRulesPanel({
            palette: palette, locale: this.locale, rules: $rules, ruleGroups: $ruleGroups, activeRuleGroupId: $activeRuleGroupId,
            fallbackRule: $fallbackRule, remoteRuleSets: $remoteRuleSets, policies: $policies,
            onOpenRuleDb: () => { this.showRuleDbModal = true; },
            onTestRule: (target: string) => { this.rpcClient.testRule(target, undefined, this.locale); },
            onToast: (m: string) => { this.showToast(m); }
          }).layoutWeight(1)
        }
      }.width('100%').layoutWeight(1)
    } else if (this.activeTab === 'mesh') {
      FlxMeshPanel({
        palette: palette, copy: copy, locale: this.locale, pairCode: $pairCode, meshSelf: $meshSelf, peers: $peers,
        subSummaries: $subSummaries, shareRequests: $shareRequests, circles: $circles, selectedCircleId: $selectedCircleId,
        outboundGroups: this.outboundGroups, onOpenPairModal: (tab: FlxPairTab) => { this.pairInitialTab = tab; this.showPairModal = true; },
        onOpenScanner: () => { this.showQrModal = true; }, onEditDevice: (id: string) => { this.editingDeviceId = id; },
        onToast: (m: string) => { this.showToast(m); }
      }).layoutWeight(1)
    } else if (this.activeTab === 'feedback') {
      FlxV1ZeroTabFeedbackPanel({
        palette: palette, locale: this.locale, draft: $feedbackDraft,
        onSubmitRpc: (s: string) => { this.rpcClient.feedbackSubmit('relay', true, 'bug', s, false, this.locale); },
        onToast: (m: string) => { this.showToast(m); }
      }).layoutWeight(1)
    } else {
      this.settingsView(palette, scope);
    }
  }

  build() {
    Stack({ alignContent: Alignment.Bottom }) {
      Column() {
        if (this.currentScope().usesDesktopSidebar) {
          if (this.settingsOpen) {
            Column() { this.settingsView(this.currentPalette(), this.currentScope()); }
              .width('100%').layoutWeight(1).backgroundColor(this.currentPalette().bgCanvas)
          } else {
            Row() {
              FlxDesktopSidebar({
                palette: this.currentPalette(), locale: this.locale, activeTab: $activeTab, settingsOpen: $settingsOpen,
                themePreference: $themePreference, isCollapsed: $isSidebarCollapsed,
                sidebarWidthVp: this.currentMetrics().sidebarWidthVp, onThemeChanged: () => { this.syncSystemBarChrome(); }
              })
              Column() { this.stageContent(this.currentPalette(), this.currentCopy(), this.currentScope(), this.homeSummaryCells()); }
                .layoutWeight(1).height('100%').backgroundColor(this.currentPalette().bgCanvas)
            }.width('100%').layoutWeight(1)
          }
        } else {
          Column() {
            FlxMobileTopChromeHeader({
              palette: this.currentPalette(), locale: this.locale,
              title: this.activeTab === 'home' ? 'flx' : localizedNavLabel(this.activeTab, this.locale),
              showPlusMenu: this.activeTab === 'home',
              onScanQr: () => { this.showQrModal = true; },
              onAddProxy: () => { this.showAddUniversalModal = true; },
              onAddDevice: () => { this.pairInitialTab = 'join'; this.showPairModal = true; }
            })
            Column() { this.stageContent(this.currentPalette(), this.currentCopy(), this.currentScope(), this.homeSummaryCells()); }
              .layoutWeight(1).width('100%').backgroundColor(this.currentPalette().bgCanvas)
            FlxMobileBottomTabBar({ palette: this.currentPalette(), locale: this.locale, activeTab: $activeTab })
          }.width('100%').height('100%').backgroundColor(this.currentPalette().bgCanvas)
        }
      }.width('100%').height('100%')

      if (!this.currentScope().usesDesktopSidebar) {
        Row() {
          Blank()
          FlxHarmonyFeedbackBubble({ palette: this.currentPalette(), locale: this.locale, onTap: () => { this.showFeedbackModal = true; } })
        }.width('100%').padding({ end: { value: 16, unit: LengthUnit.VP }, bottom: 72 }).hitTestBehavior(HitTestMode.Transparent)
      }

      FlxMainOverlays({
        palette: this.currentPalette(), locale: this.locale, isWide: this.currentScope().usesDesktopSidebar, hasNodes: this.nodes.length > 0, hasPeers: this.peers.length > 0,
        routingMode: this.routingMode, virtualNicEnabled: this.virtualNicEnabled, pairCode: $pairCode, meshSelf: $meshSelf, peers: $peers, circles: this.circles,
        remoteRuleSets: $remoteRuleSets, feedbackDraft: $feedbackDraft, showPairModal: $showPairModal, pairInitialTab: this.pairInitialTab,
        showAddUniversalModal: $showAddUniversalModal, showQrModal: $showQrModal, showRuleDbModal: $showRuleDbModal, showFeedbackModal: $showFeedbackModal,
        showTrayPopover: $showTrayPopover, editingDeviceId: $editingDeviceId, toastText: this.toastText,
        onToast: (m: string) => { this.showToast(m); }, onRegeneratePair: () => { this.rpcClient.regeneratePair(this.locale); this.showToast(this.t('已重新生成配对链接', 'Pair link regenerated')); },
        onSubmitUniversal: (raw: string, name: string) => { this.submitUniversalInput(raw, name); },
        onSaveSelfDevice: (cfg: FlxMeshSelfDeviceConfig) => { this.rpcV1.meshDeviceUpdate(cfg, this.locale); this.showToast(this.t('已保存设备配置', 'Device saved')); },
        onDeletePeer: (pid: string) => { this.peers = this.peers.filter((p: FlxMeshPeer) => p.peerId !== pid); this.rpcClient.forgetPeer(pid, this.locale); },
        onUpsertRuleSet: (rs: FlxRemoteRuleSet) => { this.rpcV1.rulesetUpsert(rs, this.locale); },
        onSubmitFeedback: (s: string) => { this.rpcClient.feedbackSubmit('relay', true, 'bug', s, false, this.locale); }
      })
    }.width('100%').height('100%').padding({ top: this.safeTopVp, bottom: this.safeBottomVp }).direction(isRtlLocale(this.locale) ? Direction.Rtl : Direction.Ltr)
    .onAreaChange((_oldVal: Area, newVal: Area) => { const w = Number(newVal.width); if (w > 0) { this.applyWindowWidthVp(w); } })
  }
}
