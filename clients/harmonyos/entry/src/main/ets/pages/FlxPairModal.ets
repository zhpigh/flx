// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import { FlxPermanentPairCode, formatShortPairCode } from '../model/FlxWave18Models';
import {
  FLX_HARMONY_MOBILE_UI_SPEC,
  FlxNearbyDevice,
  FlxPairTab,
  detectFlxPairInput,
  flxChevronGlyph
} from '../model/FlxNearbyPairModels';
import { FlxPairHelpView, FlxPairSasView } from './FlxPairHelpSasPanel';

/**
 * 1:1 mgo-aligned Add Device / Share Link modal for HarmonyOS NEXT:
 * - Pure-text 2-tab top segment (`添加设备` | `分享链接`, zero icons inside segment)
 * - Fixed header + scrollable middle + fixed footer
 * - Tab 1: monospace input with inline `x` clear, Paste / Image / Scan, green auto-detect badge
 * - Tab 2: compact 2-line Target LAN bar, white QR box, `配对链接` 1st + `配对短码` 2nd with embedded copy,
 *   collapsible Custom Relay
 * - Shared bottom Nearby Devices section capped at `116vp` on phone (`152vp` on wide screens).
 */
@Component
export struct FlxPairModal {
  @Prop palette: FlxHarmonyPalette;
  @Prop isWide: boolean = false;
  @Prop isEn: boolean = false;
  @Link pairCode: FlxPermanentPairCode;
  @Prop initialTab: FlxPairTab = 'join';
  @State activeTab: FlxPairTab = 'join';
  @State subView: string = 'main';
  @State inputText: string = '';
  @State customRelayUrl: string = '';
  @State showAdvancedRelay: boolean = false;
  @State scanning: boolean = false;
  @State nearbyDevices: FlxNearbyDevice[] = [];
  @State selectedNearby: FlxNearbyDevice | undefined = undefined;
  onClose: () => void = () => {};
  onToast: (msg: string) => void = () => {};
  onRegenerate: () => void = () => {};
  onJoinSubmit: (raw: string) => void = () => {};
  onOpenSelfSubnetEdit: () => void = () => {};

  aboutToAppear(): void {
    this.activeTab = this.initialTab;
    this.refreshNearby();
  }

  private refreshNearby(): void {
    this.scanning = true;
    setTimeout(() => { this.scanning = false; }, 350);
  }

  private shortCodeText(): string {
    return formatShortPairCode(this.pairCode.routingTag);
  }

  @Builder
  nearbySection() {
    Column({ space: 8 }) {
      Row() {
        Text(this.scanning
          ? (this.isEn ? 'Scanning nearby devices...' : '正在扫描附近的设备…')
          : (this.isEn ? 'Nearby Devices' : '附近的设备'))
          .fontSize(12.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button(this.isEn ? 'Connection Help' : '连接帮助').height(26).fontSize(11.5)
          .backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
          .onClick(() => { this.subView = 'help'; })
        Button(this.isEn ? 'Refresh' : '刷新').height(26).fontSize(11.5)
          .backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
          .onClick(() => { this.refreshNearby(); })
      }.width('100%')

      Scroll() {
        Column({ space: 6 }) {
          if (this.nearbyDevices.length === 0) {
            Text(this.isEn ? 'No nearby flx devices found yet' : '暂未发现同局域网 flx 设备')
              .fontSize(12).fontColor(this.palette.textMuted).padding({ top: 10, bottom: 10 })
          } else {
            ForEach(this.nearbyDevices, (dev: FlxNearbyDevice) => {
              Row({ space: 8 }) {
                Column({ space: 2 }) {
                  Text(dev.displayName).fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
                  Text(`${dev.osKind} \u00B7 ${dev.lanIp}${dev.trusted ? (this.isEn ? ' \u00B7 Trusted' : ' \u00B7 已信任') : ''}`)
                    .fontSize(11).fontColor(this.palette.textSecondary)
                }.alignItems(HorizontalAlign.Start).layoutWeight(1)
                Button(dev.trusted ? (this.isEn ? 'Direct' : '直连') : (this.isEn ? 'Connect' : '连接'))
                  .height(28).fontSize(11.5).borderRadius(6)
                  .backgroundColor(dev.trusted ? this.palette.bgSubtle : this.palette.accent)
                  .fontColor(dev.trusted ? this.palette.textPrimary : this.palette.accentContrast)
                  .onClick(() => {
                    if (dev.trusted) {
                      this.onToast(this.isEn ? `Connected to ${dev.displayName}` : `已直连 ${dev.displayName}`);
                    } else {
                      this.selectedNearby = dev;
                      this.subView = 'sas';
                    }
                  })
              }.width('100%').padding(8).backgroundColor(this.palette.bgSubtle).borderRadius(8)
            }, (dev: FlxNearbyDevice) => dev.nodeId)
          }
        }.width('100%')
      }
      .constraintSize({
        maxHeight: this.isWide
          ? FLX_HARMONY_MOBILE_UI_SPEC.nearbyListMaxHeightDesktopVp
          : FLX_HARMONY_MOBILE_UI_SPEC.nearbyListMaxHeightPhoneVp
      })

      Text(this.isEn ? 'flx devices on the same Wi-Fi or LAN appear here automatically' : '同一 Wi-Fi 或局域网中的 flx 设备会自动显示在此')
        .fontSize(11).fontColor(this.palette.textMuted)
    }
    .width('100%').padding({ top: 10 })
    .borderWidth({ top: this.palette.hairlinePx }).borderColor(this.palette.borderHairline)
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  joinTabBody() {
    Column({ space: 10 }) {
      Stack({ alignContent: Alignment.TopEnd }) {
        TextArea({
          placeholder: this.isEn ? 'Enter pair link, pair short code, or LAN IP...' : '输入配对链接、配对短码，或局域网 IP…',
          text: this.inputText
        })
          .height(84).fontSize(13).fontColor(this.palette.textPrimary)
          .backgroundColor(this.palette.bgSubtle).borderRadius(8)
          .onChange((val: string) => { this.inputText = val; })
        if (this.inputText.length > 0) {
          Button('\u00D7').width(26).height(26).fontSize(13).margin({ top: 4, right: 4 })
            .backgroundColor(this.palette.bgTrack).fontColor(this.palette.textSecondary).borderRadius(13)
            .onClick(() => { this.inputText = ''; })
        }
      }.width('100%')

      Row({ space: 6 }) {
        Button(this.isEn ? 'Paste' : '粘贴').height(28).fontSize(11.5)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(6)
          .onClick(() => { this.onToast(this.isEn ? 'Paste from clipboard' : '已读取剪贴板'); })
        Button(this.isEn ? 'Image' : '图片').height(28).fontSize(11.5)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(6)
          .onClick(() => { this.onToast(this.isEn ? 'Select QR image' : '请选择二维码图片'); })
        Button(this.isEn ? 'Scan' : '扫码').height(28).fontSize(11.5)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(6)
          .onClick(() => { this.subView = 'scan'; })
        Blank()
        if (detectFlxPairInput(this.inputText).kind !== 'none') {
          Text(this.isEn ? detectFlxPairInput(this.inputText).badgeEn : detectFlxPairInput(this.inputText).badgeZh)
            .fontSize(11).fontColor('#16A34A').padding({ left: 8, right: 8, top: 3, bottom: 3 })
            .backgroundColor('rgba(22,163,74,0.12)').borderRadius(999)
        }
      }.width('100%')
    }.width('100%')
  }

  @Builder
  shareTabBody() {
    Column({ space: 10 }) {
      Row() {
        Column({ space: 2 }) {
          Text(this.isEn ? 'Target LAN' : '目标局域网').fontSize(12.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text('100.64.1.0/24').fontSize(11).fontColor(this.palette.textSecondary)
        }.alignItems(HorizontalAlign.Start)
        Blank()
        Text(this.isEn ? `Default LAN ${flxChevronGlyph(false)}` : `默认局域网 ${flxChevronGlyph(false)}`)
          .fontSize(12).fontColor(this.palette.textPrimary)
          .padding({ left: 10, right: 10, top: 5, bottom: 5 }).backgroundColor(this.palette.bgSubtle).borderRadius(6)
      }.width('100%')

      Column() {
        QRCode(this.pairCode.uri).width(148).height(148).color('#111111').backgroundColor('#FFFFFF')
      }.width('100%').padding(12).backgroundColor('#FFFFFF').borderRadius(10).alignItems(HorizontalAlign.Center)

      // Pair Link FIRST
      Column({ space: 4 }) {
        Text(this.isEn ? 'Pair Link' : '配对链接').fontSize(11.5).fontColor(this.palette.textSecondary)
        Row() {
          Text(this.pairCode.uri).fontSize(12).fontColor(this.palette.textPrimary).maxLines(1).layoutWeight(1)
          Button(this.isEn ? 'Copy' : '复制').height(26).fontSize(11)
            .backgroundColor(this.palette.bgRaised).fontColor(this.palette.textPrimary).borderRadius(6)
            .onClick(() => { this.onToast(this.isEn ? 'Pair link copied' : '已复制配对链接'); })
        }.width('100%').padding({ left: 10, right: 6, top: 6, bottom: 6 }).backgroundColor(this.palette.bgSubtle).borderRadius(8)
      }.width('100%').alignItems(HorizontalAlign.Start)

      // Pair Short Code SECOND
      Column({ space: 4 }) {
        Text(this.isEn ? 'Pair Short Code' : '配对短码').fontSize(11.5).fontColor(this.palette.textSecondary)
        Row() {
          Text(this.shortCodeText()).fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary).layoutWeight(1)
          Button(this.isEn ? 'Copy' : '复制').height(26).fontSize(11)
            .backgroundColor(this.palette.bgRaised).fontColor(this.palette.textPrimary).borderRadius(6)
            .onClick(() => { this.onToast(this.isEn ? 'Pair short code copied' : '已复制配对短码'); })
        }.width('100%').padding({ left: 10, right: 6, top: 6, bottom: 6 }).backgroundColor(this.palette.bgSubtle).borderRadius(8)
      }.width('100%').alignItems(HorizontalAlign.Start)

      // Collapsible Advanced: Custom Relay
      Row() {
        Text(`${flxChevronGlyph(this.showAdvancedRelay)} ${this.isEn ? 'Advanced: Custom Relay' : '高级：自定义中继'}`)
          .fontSize(12).fontColor(this.palette.textSecondary)
        Blank()
      }.width('100%').padding({ top: 4, bottom: 4 }).onClick(() => { this.showAdvancedRelay = !this.showAdvancedRelay; })

      if (this.showAdvancedRelay) {
        TextInput({ placeholder: this.isEn ? 'Optional custom relay (auto zero-VPS by default)' : '可选自定义中继（默认零 VPS 自动中继，无需填写）', text: this.customRelayUrl })
          .fontSize(12.5).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary)
          .onChange((v: string) => { this.customRelayUrl = v; })
      }
    }.width('100%')
  }

  build() {
    Column() {
      // Fixed Top Header + Pure-Text 2-Tab Segment (zero icons inside segment)
      Column({ space: 10 }) {
        Row() {
          Text(this.isEn ? 'Add Device' : '添加设备').fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Blank()
          Button('\u00D7').width(28).height(28).fontSize(14)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(14)
            .onClick(() => { this.onClose(); })
        }.width('100%')

        if (this.subView === 'main') {
          Row({ space: 4 }) {
            Button(this.isEn ? 'Add Device' : '添加设备').layoutWeight(1).height(32).fontSize(12.5)
              .backgroundColor(this.activeTab === 'join' ? this.palette.bgSegActive : Color.Transparent)
              .fontColor(this.activeTab === 'join' ? this.palette.textPrimary : this.palette.textSecondary)
              .borderRadius(7).onClick(() => { this.activeTab = 'join'; })
            Button(this.isEn ? 'Share Link' : '分享链接').layoutWeight(1).height(32).fontSize(12.5)
              .backgroundColor(this.activeTab === 'share' ? this.palette.bgSegActive : Color.Transparent)
              .fontColor(this.activeTab === 'share' ? this.palette.textPrimary : this.palette.textSecondary)
              .borderRadius(7).onClick(() => { this.activeTab = 'share'; })
          }.width('100%').padding(3).backgroundColor(this.palette.bgTrack).borderRadius(9)
        }
      }.width('100%').padding(14).borderWidth({ bottom: this.palette.hairlinePx }).borderColor(this.palette.borderHairline)

      // Scrollable Middle Content
      Scroll() {
        Column({ space: 12 }) {
          if (this.subView === 'help') {
            FlxPairHelpView({
              palette: this.palette, isEn: this.isEn, pairUri: this.pairCode.uri, shortCode: this.shortCodeText(),
              onBack: () => { this.subView = 'main'; },
              onCopy: (_cmd: string, label: string) => { this.onToast(label); },
              onOpenSelfSubnetEdit: () => { this.onClose(); this.onOpenSelfSubnetEdit(); }
            })
          } else if (this.subView === 'sas') {
            FlxPairSasView({
              palette: this.palette, isEn: this.isEn, device: this.selectedNearby,
              onBack: () => { this.subView = 'main'; },
              onDecision: (d: string) => { this.subView = 'main'; this.onToast(d); }
            })
          } else if (this.subView === 'scan') {
            Column({ space: 10 }) {
              Button(this.isEn ? '< Back' : '< 返回').height(30).fontSize(12)
                .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary)
                .onClick(() => { this.subView = 'main'; })
              Text(this.isEn ? 'Align QR code inside frame' : '将对方配对二维码放入框内自动扫描')
                .fontSize(13).fontColor(this.palette.textSecondary).padding(24)
            }.width('100%').alignItems(HorizontalAlign.Center)
          } else {
            if (this.activeTab === 'join') {
              this.joinTabBody();
            } else {
              this.shareTabBody();
            }
            this.nearbySection();
          }
        }.width('100%').padding(14)
      }.layoutWeight(1).width('100%')

      // Fixed Footer
      if (this.subView === 'main') {
        Row({ space: 8 }) {
          if (this.activeTab === 'join') {
            Button(this.isEn ? 'Cancel' : '取消').layoutWeight(1).height(36).fontSize(13)
              .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
              .onClick(() => { this.onClose(); })
            Button(this.isEn ? 'Connect' : '连接设备').layoutWeight(1).height(36).fontSize(13)
              .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
              .onClick(() => { this.onJoinSubmit(this.inputText); })
          } else {
            Button(this.isEn ? 'Regenerate' : '重新生成').layoutWeight(1).height(36).fontSize(13)
              .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
              .onClick(() => { this.onRegenerate(); })
            Button(this.isEn ? 'Copy Link' : '复制链接').layoutWeight(1).height(36).fontSize(13)
              .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
              .onClick(() => { this.onToast(this.isEn ? 'Pair link copied' : '已复制配对链接'); })
          }
        }.width('100%').padding(14).borderWidth({ top: this.palette.hairlinePx }).borderColor(this.palette.borderHairline)
      }
    }
    .width('100%').height('100%').backgroundColor(this.palette.bgElevated).borderRadius(14)
  }
}
