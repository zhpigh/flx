// SPDX-License-Identifier: Apache-2.0

import { FLX_THEME_IDS, FlxHarmonyPalette, FlxThemeId, themeLabel, themeTooltip } from '../theme/FlxThemeTokens';
import { HARMONY_LANGUAGE_OPTIONS, HarmonyLanguageOption, translateHarmony } from '../i18n/FlxHarmonyI18n';
import {
  FlxAuditEntry, FlxDesktopStartupPrefs, FlxHarmonyPermissionItem, FlxHarmonyReleaseScope,
  FlxMobileBgPrefs, FlxOpenAccessConfig, FlxSubFetchVia, FlxSubUserAgent, FlxV1SettingsTab,
  FlxZeroTabFeedbackDraft, HARMONY_SYSTEM_PERMISSIONS, V1_SETTINGS_TABS
} from '../model/FlxV1Models';

/**
 * Localized Zero-Tab Feedback panel for HarmonyOS Phone / Tablet / 2in1 PC.
 * Single textarea + PhotoViewPicker (up to 4) + optional contact + diagnostics toggle + checkmark thank-you + clickable links.
 */
@Component
export struct FlxV1ZeroTabFeedbackPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link draft: FlxZeroTabFeedbackDraft;
  @State submitted: boolean = false;
  onClose?: () => void;
  onSubmitRpc?: (summary: string) => void;
  onToast: (msg: string) => void = () => {};

  private t(zh: string, en: string): string {
    return translateHarmony(zh, en, this.locale);
  }

  build() {
    Scroll() {
      Column({ space: 12 }) {
        Row() {
          Text(this.t('反馈', 'Feedback')).fontSize(17).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Blank()
          if (this.onClose) {
            Button('\u00D7').width(28).height(28).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(14)
              .onClick(() => { if (this.onClose) this.onClose(); })
          }
        }.width('100%')

        if (this.submitted) {
          Column({ space: 12 }) {
            Text(this.t('感谢你的反馈', 'Thank you for your feedback')).fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
            Text(this.t('敏感信息已在本地脱敏，我们会尽快排查并改进。', 'Sensitive fields were redacted locally. We will review shortly.'))
              .fontSize(12.5).fontColor(this.palette.textSecondary).textAlign(TextAlign.Center)
            Button(this.t('好的', 'Done')).width('100%').height(40)
              .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(9)
              .onClick(() => { this.submitted = false; if (this.onClose) this.onClose(); })
          }.width('100%').padding(16).alignItems(HorizontalAlign.Center)
        } else {
          TextArea({ placeholder: this.t('描述你遇到的问题或建议...', 'Describe an issue or suggestion...'), text: this.draft.text })
            .height(106).fontSize(13.5).fontColor(this.palette.textPrimary).backgroundColor(this.palette.bgInput)
            .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(8)
            .onChange((val: string) => { this.draft.text = val; })

          Button(`${this.t('添加截图', 'Add Screenshot')} (${this.draft.screenshots.length}/4 · PhotoViewPicker)`)
            .width('100%').height(36).fontSize(12).fontColor(this.palette.textPrimary).backgroundColor(this.palette.bgElevated).borderRadius(8)
            .onClick(() => {
              if (this.draft.screenshots.length < 4) {
                this.draft.screenshots = [...this.draft.screenshots, `shot-${this.draft.screenshots.length + 1}.png`];
              }
            })
          TextInput({ placeholder: this.t('联系方式（选填）', 'Contact (optional)'), text: this.draft.contact })
            .width('100%').height(36).fontSize(12).backgroundColor(this.palette.bgInput)
            .onChange((v: string) => { this.draft.contact = v; })

          Row() {
            Text(this.t('附带脱敏诊断信息', 'Include redacted diagnostics')).fontSize(13).fontColor(this.palette.textPrimary).layoutWeight(1)
            Button(this.draft.previewDiagnostics ? this.t('收起', 'Hide') : this.t('预览', 'Preview'))
              .height(30).fontSize(11).fontColor(this.palette.textSecondary).backgroundColor(Color.Transparent)
              .onClick(() => { this.draft.previewDiagnostics = !this.draft.previewDiagnostics; })
            Toggle({ type: ToggleType.Switch, isOn: this.draft.includeDiagnostics })
              .onChange((on: boolean) => { this.draft.includeDiagnostics = on; })
          }.width('100%')

          if (this.draft.previewDiagnostics) {
            Text('Version: v1.0.0 · OS: HarmonyOS NEXT · Privacy: Redacted')
              .fontSize(11).fontColor(this.palette.textSecondary).padding(8).width('100%').backgroundColor(this.palette.bgExpand).borderRadius(6)
          }

          Button(this.t('提交反馈', 'Send Feedback')).width('100%').height(42)
            .fontColor(this.palette.accentContrast).backgroundColor(this.palette.accent).borderRadius(9)
            .onClick(() => {
              if (this.draft.text.trim().length > 0 || this.draft.screenshots.length > 0) {
                if (this.onSubmitRpc) { this.onSubmitRpc(this.draft.text); }
                this.submitted = true;
              }
            })

          Row({ space: 8 }) {
            Button('GitHub').layoutWeight(1).height(32).fontSize(11.5).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
              .onClick(() => { this.onToast('https://github.com/zhpigh/flx/issues'); })
            Button('Telegram').layoutWeight(1).height(32).fontSize(11.5).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
              .onClick(() => { this.onToast('https://t.me/flx_community'); })
            Button(this.t('复制邮箱', 'Copy Email')).layoutWeight(1).height(32).fontSize(11.5).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
              .onClick(() => { this.onToast(this.t('已复制 feedback@flx.dev', 'Copied feedback@flx.dev')); })
          }.width('100%')
        }
      }.width('100%').padding(16).alignItems(HorizontalAlign.Start)
    }.width('100%').height('100%')
  }
}

/**
 * V1 6-tab Settings panel:
 * - Phone: 6-row push-navigation list (`通用/开放接入/系统权限/操作日志/高级/关于`) with `‹ 返回` + follow-finger swipe-back (ZERO raw enum keys!).
 * - Tablet / 2in1 PC: left 6-tab sidebar with `‹ 返回` + localized labels; General wires 30-option `HARMONY_LANGUAGE_OPTIONS` + monochrome `LoadingProgress`.
 */
@Component
export struct FlxV1SettingsPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop scope: FlxHarmonyReleaseScope;
  @Link locale: string;
  @Link themePreference: FlxThemeId;
  @Link settingsTab: FlxV1SettingsTab;
  @Link virtualNicEnabled: boolean;
  @Link subFetchVia: FlxSubFetchVia;
  @Link subUserAgent: FlxSubUserAgent;
  @Link openAccess: FlxOpenAccessConfig;
  @Link mobileBgPrefs: FlxMobileBgPrefs;
  @Link desktopStartupPrefs: FlxDesktopStartupPrefs;
  @Link auditEntries: FlxAuditEntry[];
  onBack?: () => void;
  onSelectLocale?: (code: string) => void;
  onSaveOpenAccess?: () => void;
  onExportBackup?: () => void;
  onImportBackup?: () => void;
  onResetConfig?: () => void;
  onToast: (msg: string) => void = () => {};

  @State phoneSubpageOpen: boolean = false;
  @State loadingLang: boolean = false;
  @State oaSubTab: number = 0;
  @State logQuery: string = '';
  @State logActor: 'all' | 'human' | 'ai' = 'all';
  @State dnsServer: string = 'https://dns.google/dns-query';
  @State proxyPort: string = '7890';
  @State lanShare: boolean = false;
  @State customRelay: string = '';

  private t(zh: string, en: string): string {
    return translateHarmony(zh, en, this.locale);
  }

  private tabLabel(tab: FlxV1SettingsTab): string {
    if (tab === 'general') return this.t('通用', 'General');
    if (tab === 'open_access') return this.t('开放接入', 'Open Access');
    if (tab === 'permissions') return this.t('系统权限', 'Permissions');
    if (tab === 'logs') return this.t('操作日志', 'Audit Log');
    if (tab === 'advanced') return this.t('高级', 'Advanced');
    return this.t('关于', 'About');
  }

  private currentLangLabel(): string {
    const found = HARMONY_LANGUAGE_OPTIONS.find((o: HarmonyLanguageOption) => o.code === this.locale);
    return found ? found.label : this.locale;
  }

  private pickLanguage(code: string): void {
    this.loadingLang = true;
    this.locale = code;
    if (this.onSelectLocale) { this.onSelectLocale(code); }
    setTimeout(() => { this.loadingLang = false; }, 220);
  }

  @Builder
  private settingsDetail() {
    Scroll() {
      Column({ space: 12 }) {
        if (this.settingsTab === 'general') {
          Text(this.t('外观', 'Appearance')).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Row({ space: 6 }) {
            ForEach(FLX_THEME_IDS as FlxThemeId[], (tid: FlxThemeId) => {
              Button(themeLabel(tid, this.locale)).layoutWeight(1).height(34).fontSize(12)
                .fontColor(this.palette.textPrimary).backgroundColor(this.themePreference === tid ? this.palette.bgSegActive : this.palette.bgTrack)
                .accessibilityText(themeTooltip(tid, this.locale)).onClick(() => { this.themePreference = tid; })
            }, (tid: FlxThemeId) => tid)
          }.width('100%')

          Row({ space: 8 }) {
            Text(this.t('语言', 'Language')).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
            if (this.loadingLang) {
              LoadingProgress().width(14).height(14).color(this.palette.textSecondary)
            }
            Blank()
            Button(`${this.currentLangLabel()} \u25BE`).height(32).fontSize(12)
              .backgroundColor(this.palette.bgElevated).fontColor(this.palette.textPrimary).borderRadius(7)
              .bindMenu(HARMONY_LANGUAGE_OPTIONS.map((opt: HarmonyLanguageOption) => ({
                value: opt.label, action: () => { this.pickLanguage(opt.code); }
              })))
          }.width('100%')

          if (this.scope.showTrafficTakeoverToggle) {
            Text(this.t('启动与驻留', 'Startup & Tray')).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
            Row() { Text(this.t('开机自启动', 'Launch at Login')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
              Toggle({ type: ToggleType.Switch, isOn: this.desktopStartupPrefs.launchAtLogin }).onChange((v: boolean) => { this.desktopStartupPrefs.launchAtLogin = v; }) }.width('100%')
            Row() { Text(this.t('静默启动到菜单栏', 'Start Minimized to Tray')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
              Toggle({ type: ToggleType.Switch, isOn: this.desktopStartupPrefs.silentToTray }).onChange((v: boolean) => { this.desktopStartupPrefs.silentToTray = v; }) }.width('100%')
            Row() { Text(this.t('菜单栏显示实时网速', 'Show Speed in Tray')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
              Toggle({ type: ToggleType.Switch, isOn: this.desktopStartupPrefs.trayShowSpeed }).onChange((v: boolean) => { this.desktopStartupPrefs.trayShowSpeed = v; }) }.width('100%')
          } else {
            Text(this.t('后台与连接', 'Background & Connection')).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
            Row() { Text(this.t('后台保活与随系统连接', 'Background Keepalive')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
              Toggle({ type: ToggleType.Switch, isOn: this.mobileBgPrefs.backgroundKeepalive }).onChange((v: boolean) => { this.mobileBgPrefs.backgroundKeepalive = v; }) }.width('100%')
            Row() { Text(this.t('切网无感自愈', 'Seamless Network Recovery')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
              Toggle({ type: ToggleType.Switch, isOn: this.mobileBgPrefs.seamlessRoamSelfHeal }).onChange((v: boolean) => { this.mobileBgPrefs.seamlessRoamSelfHeal = v; }) }.width('100%')
          }

          Text(`${this.t('默认订阅拉取', 'Subscription Fetch')}: ${this.subFetchVia} · ${this.subUserAgent}`).fontSize(12).fontColor(this.palette.textSecondary)
          Row({ space: 6 }) {
            ForEach(['auto', 'direct', 'proxy'] as FlxSubFetchVia[], (v: FlxSubFetchVia) => {
              Button(v).layoutWeight(1).height(32).fontSize(12)
                .backgroundColor(this.subFetchVia === v ? this.palette.bgSegActive : this.palette.bgTrack)
                .fontColor(this.palette.textPrimary).onClick(() => { this.subFetchVia = v; })
            }, (v: FlxSubFetchVia) => v)
          }.width('100%')
          Row({ space: 6 }) {
            ForEach(['flx', 'clash', 'shadowrocket'] as FlxSubUserAgent[], (ua: FlxSubUserAgent) => {
              Button(ua).layoutWeight(1).height(32).fontSize(12)
                .backgroundColor(this.subUserAgent === ua ? this.palette.bgSegActive : this.palette.bgTrack)
                .fontColor(this.palette.textPrimary).onClick(() => { this.subUserAgent = ua; })
            }, (ua: FlxSubUserAgent) => ua)
          }.width('100%')
        } else if (this.settingsTab === 'open_access') {
          Row({ space: 6 }) {
            Button(this.t('接入', 'Access')).layoutWeight(1).height(32).fontSize(12)
              .backgroundColor(this.oaSubTab === 0 ? this.palette.bgSegActive : this.palette.bgTrack).fontColor(this.palette.textPrimary).onClick(() => { this.oaSubTab = 0; })
            Button(this.t('能力', 'Capabilities')).layoutWeight(1).height(32).fontSize(12)
              .backgroundColor(this.oaSubTab === 1 ? this.palette.bgSegActive : this.palette.bgTrack).fontColor(this.palette.textPrimary).onClick(() => { this.oaSubTab = 1; })
            Button(this.t('权限', 'Permissions')).layoutWeight(1).height(32).fontSize(12)
              .backgroundColor(this.oaSubTab === 2 ? this.palette.bgSegActive : this.palette.bgTrack).fontColor(this.palette.textPrimary).onClick(() => { this.oaSubTab = 2; })
          }.width('100%')
          if (!this.scope.openAccessHttpOnly) {
            Row() {
              Text(this.t('本地 stdio MCP', 'Local stdio MCP')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
              Toggle({ type: ToggleType.Switch, isOn: this.openAccess.stdioEnabled }).onChange((on: boolean) => { this.openAccess.stdioEnabled = on; if (this.onSaveOpenAccess) this.onSaveOpenAccess(); })
            }.width('100%')
          }
          Row() {
            Text(`HTTP MCP (:${this.openAccess.httpPort})`).fontSize(13).fontColor(this.palette.textPrimary); Blank()
            Toggle({ type: ToggleType.Switch, isOn: this.openAccess.httpEnabled }).onChange((on: boolean) => { this.openAccess.httpEnabled = on; if (this.onSaveOpenAccess) this.onSaveOpenAccess(); })
          }.width('100%')
          Button(this.t('复制接入地址', 'Copy Endpoint')).height(34).fontSize(12).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
            .onClick(() => { this.onToast(`http://127.0.0.1:${this.openAccess.httpPort}/mcp`); })
        } else if (this.settingsTab === 'permissions') {
          ForEach(Array.from(HARMONY_SYSTEM_PERMISSIONS), (item: FlxHarmonyPermissionItem) => {
            Row() {
              Column({ space: 2 }) {
                Text(item.title).fontSize(13).fontColor(this.palette.textPrimary)
                Text(item.detail).fontSize(11).fontColor(this.palette.textSecondary)
              }.alignItems(HorizontalAlign.Start).layoutWeight(1)
              Text(item.granted ? this.t('已授权', 'Granted') : this.t('去开启', 'Grant'))
                .fontSize(11).fontColor(item.granted ? this.palette.statusSuccess : this.palette.accent)
            }.width('100%').padding(10).backgroundColor(this.palette.bgElevated).borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(8)
          }, (item: FlxHarmonyPermissionItem) => item.id)
        } else if (this.settingsTab === 'logs') {
          Row({ space: 6 }) {
            TextInput({ placeholder: this.t('搜索操作日志...', 'Search audit log...'), text: this.logQuery }).layoutWeight(1).height(34).fontSize(12)
              .backgroundColor(this.palette.bgInput).onChange((v: string) => { this.logQuery = v; })
            Button(this.t('导出', 'Export')).height(34).fontSize(12).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
              .onClick(() => { this.onToast(this.t('已导出脱敏操作日志', 'Exported redacted audit log')); })
          }.width('100%')
          ForEach(this.auditEntries, (entry: FlxAuditEntry) => {
            Column({ space: 2 }) {
              Text(`${entry.action} · ${entry.actor}`).fontSize(12.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
              Text(`${entry.timestamp} · ${entry.detail}`).fontSize(11).fontColor(this.palette.textSecondary)
            }.width('100%').padding(9).backgroundColor(this.palette.bgElevated).borderRadius(8).alignItems(HorizontalAlign.Start)
          }, (entry: FlxAuditEntry) => entry.id)
        } else if (this.settingsTab === 'advanced') {
          if (this.scope.showTrafficTakeoverToggle) {
            Row({ space: 6 }) {
              Button(this.t('系统代理', 'System Proxy')).layoutWeight(1).height(34).fontSize(12)
                .backgroundColor(!this.virtualNicEnabled ? this.palette.bgSegActive : this.palette.bgTrack).fontColor(this.palette.textPrimary).onClick(() => { this.virtualNicEnabled = false; })
              Button(this.t('虚拟网卡', 'Virtual NIC')).layoutWeight(1).height(34).fontSize(12)
                .backgroundColor(this.virtualNicEnabled ? this.palette.bgSegActive : this.palette.bgTrack).fontColor(this.palette.textPrimary).onClick(() => { this.virtualNicEnabled = true; })
            }.width('100%')
          }
          TextInput({ placeholder: 'DNS', text: this.dnsServer }).fontSize(12.5).backgroundColor(this.palette.bgInput).onChange((v: string) => { this.dnsServer = v; })
          TextInput({ placeholder: this.t('本地代理端口', 'Proxy Port'), text: this.proxyPort }).fontSize(12.5).backgroundColor(this.palette.bgInput).onChange((v: string) => { this.proxyPort = v; })
          Row() { Text(this.t('允许局域网共享代理', 'Allow LAN Share')).fontSize(13).fontColor(this.palette.textPrimary); Blank()
            Toggle({ type: ToggleType.Switch, isOn: this.lanShare }).onChange((v: boolean) => { this.lanShare = v; }) }.width('100%')
          TextInput({ placeholder: this.t('自定义中继地址（选填）', 'Custom Relay URL (optional)'), text: this.customRelay }).fontSize(12.5).backgroundColor(this.palette.bgInput).onChange((v: string) => { this.customRelay = v; })
          Row({ space: 8 }) {
            Button(this.t('导出 .flxbackup', 'Export .flxbackup')).layoutWeight(1).height(36).fontSize(12).backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
              .onClick(() => { if (this.onExportBackup) this.onExportBackup(); })
            Button(this.t('导入 .flxbackup', 'Import .flxbackup')).layoutWeight(1).height(36).fontSize(12).backgroundColor(this.palette.bgElevated).fontColor(this.palette.textPrimary)
              .onClick(() => { if (this.onImportBackup) this.onImportBackup(); })
          }.width('100%')
          Button(this.t('恢复默认配置', 'Reset Defaults')).width('100%').height(36).fontSize(12).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.statusDanger)
            .onClick(() => { if (this.onResetConfig) this.onResetConfig(); })
        } else {
          Text('flx · v1.0.0 (HarmonyOS NEXT)').fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text('Apache-2.0 · Sovereign Proxy & Private Mesh').fontSize(12).fontColor(this.palette.textSecondary)
        }
      }.width('100%').padding(16).alignItems(HorizontalAlign.Start)
    }.width('100%').layoutWeight(1)
  }

  build() {
    if (this.scope.usesDesktopSidebar) {
      Row() {
        Column({ space: 4 }) {
          if (this.onBack) {
            Button(`\u2039 ${this.t('返回', 'Back')}`).width('100%').height(34).fontSize(13)
              .fontColor(this.palette.textPrimary).backgroundColor(Color.Transparent)
              .onClick(() => { if (this.onBack) this.onBack(); })
          }
          ForEach(V1_SETTINGS_TABS as FlxV1SettingsTab[], (tab: FlxV1SettingsTab) => {
            Button(this.tabLabel(tab)).width('100%').height(36).fontSize(13)
              .fontColor(this.settingsTab === tab ? this.palette.textPrimary : this.palette.textSecondary)
              .backgroundColor(this.settingsTab === tab ? this.palette.bgSidebarActive : Color.Transparent).borderRadius(7)
              .onClick(() => { this.settingsTab = tab; })
          }, (tab: FlxV1SettingsTab) => tab)
        }.width(164).height('100%').padding(8).backgroundColor(this.palette.bgSidebar)
        .borderWidth({ end: { value: 0.5, unit: LengthUnit.VP } }).borderColor(this.palette.borderHairline)
        Column() { this.settingsDetail(); }.layoutWeight(1).height('100%')
      }.width('100%').height('100%')
    } else if (!this.phoneSubpageOpen) {
      Column({ space: 8 }) {
        ForEach(V1_SETTINGS_TABS as FlxV1SettingsTab[], (tab: FlxV1SettingsTab) => {
          Row() {
            Text(this.tabLabel(tab)).fontSize(14.5).fontColor(this.palette.textPrimary)
            Blank()
            Text('\u203A').fontSize(16).fontColor(this.palette.textSecondary)
          }
          .width('100%').padding(14).backgroundColor(this.palette.bgElevated)
          .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
          .onClick(() => { this.settingsTab = tab; this.phoneSubpageOpen = true; })
        }, (tab: FlxV1SettingsTab) => tab)
      }.width('100%').height('100%').padding(16)
    } else {
      Column() {
        Row() {
          Button(`\u2039 ${this.t('设置', 'Settings')}`).height(34).fontSize(13)
            .fontColor(this.palette.textPrimary).backgroundColor(Color.Transparent)
            .onClick(() => { this.phoneSubpageOpen = false; })
          Blank()
          Text(this.tabLabel(this.settingsTab)).fontSize(14.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Blank()
        }.width('100%').padding({ left: 10, right: 16, top: 6, bottom: 6 })
        this.settingsDetail();
      }.width('100%').height('100%')
      .gesture(PanGesture({ direction: PanDirection.Right }).onActionEnd((ev: GestureEvent) => {
        if (ev.offsetX > 60) { this.phoneSubpageOpen = false; }
      }))
    }
  }
}
