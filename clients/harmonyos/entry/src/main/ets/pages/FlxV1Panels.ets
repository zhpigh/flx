// SPDX-License-Identifier: Apache-2.0

import {
  FLX_THEME_IDS,
  FlxHarmonyPalette,
  FlxThemeId,
  themeLabel,
  themeTooltip
} from '../theme/FlxThemeTokens';
import { resolveHarmonyCopy } from '../i18n/FlxHarmonyI18n';
import {
  FlxHarmonyPermissionItem,
  FlxHarmonyReleaseScope,
  FlxMeshSelfDeviceConfig,
  FlxOpenAccessConfig,
  FlxRemoteRuleSet,
  FlxSubFetchVia,
  FlxSubUserAgent,
  FlxV1SettingsTab,
  FlxZeroTabFeedbackDraft,
  HARMONY_SYSTEM_PERMISSIONS,
  V1_SETTINGS_TABS
} from '../model/FlxV1Models';

/**
 * Zero-Tab Feedback Modal for HarmonyOS Phone / Tablet / 2in1 PC.
 * Single textarea + up to 4 screenshots + optional contact + diagnostics preview toggle.
 */
@Component
export struct FlxV1ZeroTabFeedbackPanel {
  @Prop palette: FlxHarmonyPalette;
  @Link draft: FlxZeroTabFeedbackDraft;
  @State submitted: boolean = false;

  build() {
    Scroll() {
      Column({ space: 12 }) {
        Text('Feedback')
          .fontSize(18)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.palette.textPrimary)

        if (this.submitted) {
          Text('Thank you. Feedback recorded locally with sensitive values redacted.')
            .fontSize(13)
            .fontColor(this.palette.statusSuccess)
        } else {
          TextArea({ placeholder: 'Share an issue or suggestion...', text: this.draft.text })
            .height(110)
            .fontSize(14)
            .fontColor(this.palette.textPrimary)
            .backgroundColor(this.palette.bgInput)
            .borderWidth(this.palette.hairlineVp)
            .borderColor(this.palette.borderHairline)
            .borderRadius(8)
            .onChange((val: string) => { this.draft.text = val; })

          Column({ space: 8 }) {
            Button(`Add Screenshot (${this.draft.screenshots.length}/4)`)
              .width('100%')
              .height(38)
              .fontSize(12)
              .fontColor(this.palette.textPrimary)
              .backgroundColor(this.palette.bgElevated)
              .onClick(() => {
                if (this.draft.screenshots.length < 4) {
                  this.draft.screenshots = [...this.draft.screenshots, `shot-${this.draft.screenshots.length + 1}.png`];
                }
              })
            TextInput({ placeholder: 'Contact (optional)', text: this.draft.contact })
              .width('100%')
              .height(38)
              .fontSize(12)
              .backgroundColor(this.palette.bgInput)
              .onChange((v: string) => { this.draft.contact = v; })
          }
          .width('100%')

          Row() {
            Text('Include redacted diagnostics')
              .fontSize(13)
              .fontColor(this.palette.textPrimary)
              .layoutWeight(1)
              .maxLines(2)
            Button(this.draft.previewDiagnostics ? 'Hide Preview' : 'Preview')
              .height(32)
              .fontSize(11)
              .fontColor(this.palette.textSecondary)
              .backgroundColor(Color.Transparent)
              .onClick(() => { this.draft.previewDiagnostics = !this.draft.previewDiagnostics; })
            Toggle({ type: ToggleType.Switch, isOn: this.draft.includeDiagnostics })
              .onChange((on: boolean) => { this.draft.includeDiagnostics = on; })
          }
          .width('100%')

          if (this.draft.previewDiagnostics) {
            Text('Version: v1.0.0 · OS: HarmonyOS NEXT · Privacy: Redacted')
              .fontSize(11)
              .fontColor(this.palette.textSecondary)
              .padding(8)
              .width('100%')
              .backgroundColor(this.palette.bgExpand)
              .borderRadius(6)
          }

          Button('Send Feedback')
            .width('100%')
            .height(44)
            .fontColor(this.palette.accentContrast)
            .backgroundColor(this.palette.accent)
            .borderRadius(9)
            .onClick(() => {
              if (this.draft.text.trim().length > 0 || this.draft.screenshots.length > 0) {
                this.submitted = true;
              }
            })

          Text('GitHub: zhpigh/flx · Email: feedback@flx.dev · Telegram')
            .fontSize(11)
            .fontColor(this.palette.textMuted)
        }
      }
      .width('100%')
      .padding(16)
      .alignItems(HorizontalAlign.Start)
    }
    .width('100%')
    .height('100%')
  }
}

/**
 * V1 6-tab Settings panel (`general | open_access | permissions | logs | advanced | about`).
 * Adapts desktop `2in1` PC (stdio+HTTP+CLI, System Proxy | Virtual NIC toggle) vs Phone/Tablet (HTTP-only, VPN-only).
 */
@Component
export struct FlxV1SettingsPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop scope: FlxHarmonyReleaseScope;
  @Prop locale: string = 'en';
  @Link themePreference: FlxThemeId;
  @Link settingsTab: FlxV1SettingsTab;
  @Link virtualNicEnabled: boolean;
  @Link subFetchVia: FlxSubFetchVia;
  @Link subUserAgent: FlxSubUserAgent;
  @Link openAccess: FlxOpenAccessConfig;
  @Link meshSelf: FlxMeshSelfDeviceConfig;
  @Link remoteRuleSets: FlxRemoteRuleSet[];
  onBack?: () => void;

  @State backupNotice: string = '';

  build() {
    Scroll() {
      Column({ space: 12 }) {
      if (this.scope.usesDesktopSidebar && this.onBack) {
        Button('Back')
          .height(32)
          .fontSize(13)
          .fontColor(this.palette.textPrimary)
          .backgroundColor(Color.Transparent)
          .onClick(() => { if (this.onBack) this.onBack(); })
      }

      Scroll() {
        Row({ space: 6 }) {
          ForEach(V1_SETTINGS_TABS as FlxV1SettingsTab[], (tab: FlxV1SettingsTab) => {
            Button(tab)
              .height(34)
              .fontSize(12)
              .fontColor(this.settingsTab === tab ? this.palette.textPrimary : this.palette.textSecondary)
              .backgroundColor(this.settingsTab === tab ? this.palette.bgSegActive : this.palette.bgTrack)
              .borderRadius(6)
              .onClick(() => { this.settingsTab = tab; })
          }, (tab: FlxV1SettingsTab) => tab)
        }
      }
      .scrollable(ScrollDirection.Horizontal)
      .scrollBar(BarState.Off)
      .width('100%')

      if (this.settingsTab === 'general') {
        Text(resolveHarmonyCopy(this.locale).themeHeading).fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Row({ space: 6 }) {
          ForEach(FLX_THEME_IDS as FlxThemeId[], (tid: FlxThemeId) => {
            Button(themeLabel(tid, this.locale))
              .layoutWeight(1)
              .height(36)
              .fontColor(this.palette.textPrimary)
              .backgroundColor(this.themePreference === tid ? this.palette.bgSegActive : this.palette.bgTrack)
              .accessibilityText(themeTooltip(tid, this.locale))
              .onClick(() => { this.themePreference = tid; })
          }, (tid: FlxThemeId) => tid)
        }.width('100%')

        Text(`Subscription Fetch: fetch_via=${this.subFetchVia} · user_agent=${this.subUserAgent}`)
          .fontSize(12)
          .fontColor(this.palette.textSecondary)
        Row({ space: 6 }) {
          ForEach(['auto', 'direct', 'proxy'] as FlxSubFetchVia[], (v: FlxSubFetchVia) => {
            Button(v).layoutWeight(1).height(34)
              .backgroundColor(this.subFetchVia === v ? this.palette.bgSegActive : this.palette.bgTrack)
              .fontColor(this.palette.textPrimary)
              .onClick(() => { this.subFetchVia = v; })
          }, (v: FlxSubFetchVia) => v)
        }.width('100%')
        Row({ space: 6 }) {
          ForEach(['flx', 'clash', 'shadowrocket'] as FlxSubUserAgent[], (ua: FlxSubUserAgent) => {
            Button(ua).layoutWeight(1).height(34)
              .backgroundColor(this.subUserAgent === ua ? this.palette.bgSegActive : this.palette.bgTrack)
              .fontColor(this.palette.textPrimary)
              .onClick(() => { this.subUserAgent = ua; })
          }, (ua: FlxSubUserAgent) => ua)
        }.width('100%')
      } else if (this.settingsTab === 'open_access') {
        Text(this.scope.openAccessHttpOnly ? 'Open Access (HTTP MCP Only · Sandbox)' : 'Open Access (stdio + HTTP + CLI)')
          .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        if (!this.scope.openAccessHttpOnly) {
          Row() {
            Text('Local stdio MCP').fontSize(13).fontColor(this.palette.textPrimary)
            Blank()
            Toggle({ type: ToggleType.Switch, isOn: this.openAccess.stdioEnabled })
              .onChange((on: boolean) => { this.openAccess.stdioEnabled = on; })
          }.width('100%')
        }
        Row() {
          Text(`HTTP MCP (port ${this.openAccess.httpPort})`).fontSize(13).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.openAccess.httpEnabled })
            .onChange((on: boolean) => { this.openAccess.httpEnabled = on; })
        }.width('100%')
      } else if (this.settingsTab === 'permissions') {
        Text('HarmonyOS System Permissions').fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        ForEach(Array.from(HARMONY_SYSTEM_PERMISSIONS), (item: FlxHarmonyPermissionItem) => {
          Column({ space: 2 }) {
            Text(`${item.title} (${item.technicalKey})`).fontSize(13).fontColor(this.palette.textPrimary)
            Text(item.detail).fontSize(11).fontColor(this.palette.textSecondary)
          }
          .width('100%')
          .padding(10)
          .backgroundColor(this.palette.bgElevated)
          .borderWidth(this.palette.hairlineVp)
          .borderColor(this.palette.borderHairline)
          .borderRadius(8)
          .alignItems(HorizontalAlign.Start)
        }, (item: FlxHarmonyPermissionItem) => item.id)
      } else if (this.settingsTab === 'logs') {
        Text('Audit Ledger').fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Text('Immutable human & AI state changes with privacy redaction.').fontSize(12).fontColor(this.palette.textSecondary)
      } else if (this.settingsTab === 'advanced') {
        if (this.scope.showTrafficTakeoverToggle) {
          Text('Traffic Takeover (2in1 PC Desktop)').fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Row({ space: 6 }) {
            Button('System Proxy').layoutWeight(1).height(34)
              .backgroundColor(!this.virtualNicEnabled ? this.palette.bgSegActive : this.palette.bgTrack)
              .fontColor(this.palette.textPrimary)
              .onClick(() => { this.virtualNicEnabled = false; })
            Button('Virtual NIC (TUN)').layoutWeight(1).height(34)
              .backgroundColor(this.virtualNicEnabled ? this.palette.bgSegActive : this.palette.bgTrack)
              .fontColor(this.palette.textPrimary)
              .onClick(() => { this.virtualNicEnabled = true; })
          }.width('100%')
        }
        Row() {
          Text('Mesh Stealth Mode (shields_up)').fontSize(13).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.meshSelf.shieldsUp })
            .onChange((on: boolean) => { this.meshSelf.shieldsUp = on; })
        }.width('100%')
        Row() {
          Text('Allow Exit Node').fontSize(13).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.meshSelf.allowExitNode })
            .onChange((on: boolean) => { this.meshSelf.allowExitNode = on; })
        }.width('100%')
        Row() {
          Text('Share Local Subnets').fontSize(13).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.meshSelf.subnetSharingEnabled })
            .onChange((on: boolean) => { this.meshSelf.subnetSharingEnabled = on; })
        }.width('100%')

        Text('Encrypted Backup (.flxbackup) & Reset').fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Row({ space: 8 }) {
          Button('Export .flxbackup').layoutWeight(1).height(38)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
            .onClick(() => { this.backupNotice = 'Exported flx-backup.flxbackup'; })
          Button('Import .flxbackup').layoutWeight(1).height(38)
            .backgroundColor(this.palette.bgElevated).fontColor(this.palette.textPrimary)
            .onClick(() => { this.backupNotice = 'Ready to restore .flxbackup'; })
        }.width('100%')
        if (this.backupNotice.length > 0) {
          Text(this.backupNotice).fontSize(11).fontColor(this.palette.statusSuccess)
        }
      } else {
        Text('flx · v1.0.0 (HarmonyOS Phone / Tablet / 2in1 PC)')
          .fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Text('Apache-2.0 · Pure-Neutral Mirrored Dual-Theme · Sovereign Mesh & Proxy')
          .fontSize(12).fontColor(this.palette.textSecondary)
      }
      }
      .width('100%')
      .padding(16)
      .alignItems(HorizontalAlign.Start)
    }
    .width('100%')
    .height('100%')
  }
}
