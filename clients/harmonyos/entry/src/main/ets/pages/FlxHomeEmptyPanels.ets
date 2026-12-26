// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import { translateHarmony } from '../i18n/FlxHarmonyI18n';
import { FlxForegroundMode } from '../model/FlxWave18Models';
import { FLX_HARMONY_MOBILE_UI_SPEC } from '../model/FlxNearbyPairModels';

@Component
export struct FlxHarmonyMobileProxyHero {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Prop routingMode: FlxForegroundMode = 'rule';
  @Link connected: boolean;
  onToggle?: (next: boolean) => void;

  private toggleColor(): string {
    if (this.routingMode === 'global') return this.palette.statusAmber;
    if (this.routingMode === 'direct') return this.palette.textSecondary;
    return this.palette.statusSuccess;
  }

  build() {
    Row() {
      Column({ space: 3 }) {
        Text(this.connected ? translateHarmony('代理已开启', 'Proxy Enabled', this.locale) : translateHarmony('代理已关闭', 'Proxy Off', this.locale))
          .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary).maxLines(1)
        Text(this.connected ? '\u2193 1.2 MB/s \u00B7 \u2191 0.3 MB/s' : translateHarmony('当前不经过 flx 代理，全部流量直接连接', 'Direct connection without flx proxy', this.locale))
          .fontSize(11).fontColor(this.palette.textSecondary).maxLines(1)
      }.alignItems(HorizontalAlign.Start).layoutWeight(1)
      Toggle({ type: ToggleType.Switch, isOn: this.connected })
        .selectedColor(this.toggleColor())
        .onChange((isOn: boolean) => {
          this.connected = isOn;
          if (this.onToggle) { this.onToggle(isOn); }
        })
    }
    .width('100%').padding(14).backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
  }
}

@Component
export struct FlxHarmonyProxyEmptyCard {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Prop sceneZero: boolean = false;
  onAddProxy: () => void = () => {};

  build() {
    Column({ space: 8 }) {
      Text(this.sceneZero ? translateHarmony('代理上网', 'Proxy Internet', this.locale) : translateHarmony('尚未添加订阅或节点', 'No subscriptions or nodes yet', this.locale))
        .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
      Text(translateHarmony('导入订阅链接或单个节点，按规则加密访问互联网', 'Import a subscription or node for encrypted rule-based browsing', this.locale))
        .fontSize(12).fontColor(this.palette.textSecondary)
      Button(`+ ${translateHarmony('添加订阅或节点', 'Add Subscription or Node', this.locale)}`)
        .height(34).fontSize(12.5).fontColor(this.palette.accentContrast)
        .backgroundColor(this.palette.accent).borderRadius(8)
        .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
        .onClick(() => { this.onAddProxy(); })
    }
    .width('100%').padding(14).backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
    .alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxHarmonyMeshEmptyCard {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Prop sceneZero: boolean = false;
  onAddDevice: () => void = () => {};
  onShareLink: () => void = () => {};

  build() {
    Column({ space: 8 }) {
      Text(this.sceneZero ? translateHarmony('设备组网', 'Device Mesh', this.locale) : translateHarmony('连接你的所有设备', 'Connect all your devices', this.locale))
        .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
      Text(translateHarmony('将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连', 'Connect computers, phones, and servers into a private direct network', this.locale))
        .fontSize(12).fontColor(this.palette.textSecondary)
      Row({ space: 8 }) {
        Button(`+ ${translateHarmony('添加设备', 'Add Device', this.locale)}`)
          .height(34).fontSize(12.5).fontColor(this.palette.accentContrast)
          .backgroundColor(this.palette.accent).borderRadius(8)
          .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
          .onClick(() => { this.onAddDevice(); })
        Button(`\u2191 ${translateHarmony('分享链接', 'Share Link', this.locale)}`)
          .height(34).fontSize(12.5).fontColor(this.palette.textPrimary)
          .backgroundColor(this.palette.bgSubtle).borderRadius(8)
          .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
          .onClick(() => { this.onShareLink(); })
      }
    }
    .width('100%').padding(14).backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
    .alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxHarmonySceneZeroPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop isWide: boolean = false;
  @Prop locale: string = 'en';
  onAddProxy: () => void = () => {};
  onAddDevice: () => void = () => {};
  onShareLink: () => void = () => {};

  build() {
    Column({ space: 14 }) {
      Image(this.palette.isDark ? $r('app.media.app_icon_dark') : $r('app.media.app_icon_light')).width(38).height(38)
      Column({ space: 4 }) {
        Text(translateHarmony('开始使用 flx', 'Get started with flx', this.locale))
          .fontSize(18).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Text(translateHarmony('导入订阅开启加密代理，或将你的所有设备连成专属私密网络', 'Import a subscription for encrypted proxy or unify all your devices into a private network', this.locale))
          .fontSize(12).fontColor(this.palette.textSecondary).textAlign(TextAlign.Center)
      }
      if (this.isWide) {
        Row({ space: 12 }) {
          Column() { FlxHarmonyProxyEmptyCard({ palette: this.palette, locale: this.locale, sceneZero: true, onAddProxy: this.onAddProxy }) }.layoutWeight(1)
          Column() { FlxHarmonyMeshEmptyCard({ palette: this.palette, locale: this.locale, sceneZero: true, onAddDevice: this.onAddDevice, onShareLink: this.onShareLink }) }.layoutWeight(1)
        }.width('100%').alignItems(VerticalAlign.Top)
      } else {
        Column({ space: 12 }) {
          FlxHarmonyProxyEmptyCard({ palette: this.palette, locale: this.locale, sceneZero: true, onAddProxy: this.onAddProxy })
          FlxHarmonyMeshEmptyCard({ palette: this.palette, locale: this.locale, sceneZero: true, onAddDevice: this.onAddDevice, onShareLink: this.onShareLink })
        }.width('100%')
      }
      Text(translateHarmony('完成任意一项配置后，首页将自动切换为实时网络总览', 'Once configured, Home automatically switches to live network overview', this.locale))
        .fontSize(11.5).fontColor(this.palette.textMuted).textAlign(TextAlign.Center)
    }
    .width('100%').height('100%').padding({ start: { value: 16, unit: LengthUnit.VP }, end: { value: 16, unit: LengthUnit.VP }, top: 14, bottom: 52 })
    .justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center)
  }
}

/** Interactive Tablet / 2in1 PC Home Topology Canvas (`本机 -> flx -> 出口节点`). */
@Component
export struct FlxHarmonyTopologyCard {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Prop selfIp: string = '100.64.1.3';
  @Prop routingMode: FlxForegroundMode = 'rule';
  @Prop selectedOutbound: string = 'auto:fastest';

  build() {
    Column({ space: 10 }) {
      Text(translateHarmony('实时网络拓扑', 'Live Network Topology', this.locale))
        .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
      Row({ space: 8 }) {
        Column({ space: 2 }) {
          Text(translateHarmony('本机', 'This Device', this.locale)).fontSize(12).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(this.selfIp).fontSize(10.5).fontColor(this.palette.textMuted)
        }.layoutWeight(1).padding(10).backgroundColor(this.palette.bgSubtle).borderRadius(8)
        Text('\u2192').fontSize(14).fontColor(this.palette.textMuted)
        Column({ space: 2 }) {
          Text('flx').fontSize(12).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(this.routingMode).fontSize(10.5).fontColor(this.palette.textMuted)
        }.layoutWeight(1).padding(10).backgroundColor(this.palette.bgSubtle).borderRadius(8)
        Text('\u2192').fontSize(14).fontColor(this.palette.textMuted)
        Column({ space: 2 }) {
          Text(translateHarmony('当前出口', 'Exit', this.locale)).fontSize(12).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(this.selectedOutbound).fontSize(10.5).fontColor(this.palette.textMuted)
        }.layoutWeight(1).padding(10).backgroundColor(this.palette.bgSubtle).borderRadius(8)
      }.width('100%')
    }
    .width('100%').padding(16).backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
    .alignItems(HorizontalAlign.Start)
  }
}

/** Logo-free monochrome capsule (1-line) / 14vp rounded (multi-line) toast overlay. */
@Component
export struct FlxHarmonyToastOverlay {
  @Prop palette: FlxHarmonyPalette;
  @Prop message: string = '';

  private isMultiLine(): boolean {
    return this.message.includes('\n') || this.message.length > 26;
  }

  build() {
    if (this.message.length > 0) {
      Row() {
        Text(this.message).fontSize(12.5).fontWeight(FontWeight.Medium).fontColor('#F5F5F5').textAlign(TextAlign.Center)
      }
      .padding({ left: 14, right: 14, top: this.isMultiLine() ? 9 : 7, bottom: this.isMultiLine() ? 9 : 7 })
      .constraintSize({ maxWidth: '84%', minHeight: 34 })
      .backgroundColor(this.palette.isDark ? '#262626' : '#1A1A1A')
      .borderWidth(this.palette.isDark ? 1 : 0)
      .borderColor(this.palette.isDark ? 'rgba(255,255,255,0.16)' : Color.Transparent)
      .borderRadius(this.isMultiLine() ? FLX_HARMONY_MOBILE_UI_SPEC.toastMultiLineRadiusVp : FLX_HARMONY_MOBILE_UI_SPEC.toastSingleLineRadiusVp)
    }
  }
}
