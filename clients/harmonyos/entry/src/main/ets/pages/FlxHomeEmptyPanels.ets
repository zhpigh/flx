// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FLX_HARMONY_MOBILE_UI_SPEC,
  formatProxyHeroLine2
} from '../model/FlxNearbyPairModels';

@Component
export struct FlxHarmonyMobileProxyHero {
  @Prop palette: FlxHarmonyPalette;
  @Link connected: boolean;
  @Prop isEn: boolean = false;

  build() {
    Row() {
      Column({ space: 3 }) {
        Text(this.connected ? (this.isEn ? 'Proxy On' : '代理已开启') : (this.isEn ? 'Proxy Off' : '代理已关闭'))
          .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary).maxLines(1)
        Text(formatProxyHeroLine2(this.connected, '1.2 MB/s', '0.3 MB/s', this.isEn))
          .fontSize(11).fontColor(this.palette.textSecondary).maxLines(1)
      }.alignItems(HorizontalAlign.Start).layoutWeight(1)
      Toggle({ type: ToggleType.Switch, isOn: this.connected })
        .selectedColor(this.palette.accent)
        .onChange((isOn: boolean) => { this.connected = isOn; })
    }
    .width('100%').padding(14)
    .backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline)
    .borderRadius(10)
  }
}

@Component
export struct FlxHarmonyProxyEmptyCard {
  @Prop palette: FlxHarmonyPalette;
  @Prop isEn: boolean = false;
  @Prop sceneZero: boolean = false;
  onAddProxy: () => void = () => {};

  build() {
    Column({ space: 8 }) {
      Text(this.sceneZero ? (this.isEn ? 'Proxy Access' : '代理上网') : (this.isEn ? 'No subscriptions or nodes yet' : '尚未添加订阅或节点'))
        .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
      Text(this.isEn ? 'Import a subscription link or node to browse with rule-based encryption' : '导入订阅链接或单个节点，按规则加密访问互联网')
        .fontSize(12).fontColor(this.palette.textSecondary)
      Button(this.isEn ? '+ Add Subscription or Node' : '+ 添加订阅或节点')
        .height(34).fontSize(12.5).fontColor(this.palette.accentContrast)
        .backgroundColor(this.palette.accent).borderRadius(8)
        .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
        .onClick(() => { this.onAddProxy(); })
    }
    .width('100%').padding(14)
    .backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline)
    .borderRadius(10).alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxHarmonyMeshEmptyCard {
  @Prop palette: FlxHarmonyPalette;
  @Prop isEn: boolean = false;
  @Prop sceneZero: boolean = false;
  onAddDevice: () => void = () => {};
  onShareLink: () => void = () => {};

  build() {
    Column({ space: 8 }) {
      Text(this.sceneZero ? (this.isEn ? 'Device Mesh' : '设备组网') : (this.isEn ? 'Connect all your devices' : '连接你的所有设备'))
        .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
      Text(this.isEn ? 'Unify your computers, phones, servers, and LAN devices into one private direct network' : '将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连')
        .fontSize(12).fontColor(this.palette.textSecondary)
      Row({ space: 8 }) {
        Button(this.isEn ? '+ Add Device' : '+ 添加设备')
          .height(34).fontSize(12.5).fontColor(this.palette.accentContrast)
          .backgroundColor(this.palette.accent).borderRadius(8)
          .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
          .onClick(() => { this.onAddDevice(); })
        Button(this.isEn ? '\u2191 Share Link' : '\u2191 分享链接')
          .height(34).fontSize(12.5).fontColor(this.palette.textPrimary)
          .backgroundColor(this.palette.bgSubtle).borderRadius(8)
          .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
          .onClick(() => { this.onShareLink(); })
      }
    }
    .width('100%').padding(14)
    .backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline)
    .borderRadius(10).alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxHarmonySceneZeroPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop isWide: boolean = false;
  @Prop isEn: boolean = false;
  onAddProxy: () => void = () => {};
  onAddDevice: () => void = () => {};
  onShareLink: () => void = () => {};

  build() {
    Scroll() {
      Column({ space: 14 }) {
        Image(this.palette.isDark ? $r('app.media.app_icon_dark') : $r('app.media.app_icon_light'))
          .width(38).height(38)
        Column({ space: 4 }) {
          Text(this.isEn ? 'Get started with flx' : '开始使用 flx')
            .fontSize(18).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(this.isEn ? 'Import a subscription for encrypted proxy or unify all your devices into a private network' : '导入订阅开启加密代理，或将你的所有设备连成专属私密网络')
            .fontSize(12).fontColor(this.palette.textSecondary).textAlign(TextAlign.Center)
        }
        if (this.isWide) {
          Row({ space: 12 }) {
            Column() {
              FlxHarmonyProxyEmptyCard({ palette: this.palette, isEn: this.isEn, sceneZero: true, onAddProxy: this.onAddProxy })
            }.layoutWeight(1)
            Column() {
              FlxHarmonyMeshEmptyCard({ palette: this.palette, isEn: this.isEn, sceneZero: true, onAddDevice: this.onAddDevice, onShareLink: this.onShareLink })
            }.layoutWeight(1)
          }.width('100%').alignItems(VerticalAlign.Top)
        } else {
          Column({ space: 12 }) {
            FlxHarmonyProxyEmptyCard({ palette: this.palette, isEn: this.isEn, sceneZero: true, onAddProxy: this.onAddProxy })
            FlxHarmonyMeshEmptyCard({ palette: this.palette, isEn: this.isEn, sceneZero: true, onAddDevice: this.onAddDevice, onShareLink: this.onShareLink })
          }.width('100%')
        }
      }
      .width('100%').padding({ left: 16, right: 16, top: 14, bottom: 14 })
      .constraintSize({ minHeight: '100%' })
      .justifyContent(FlexAlign.Center)
      .alignItems(HorizontalAlign.Center)
    }
    .width('100%').height('100%')
  }
}

/**
 * Logo-free sleek monochrome capsule (1-line) / 14vp rounded (multi-line) toast overlay.
 */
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
        Text(this.message)
          .fontSize(12.5).fontWeight(FontWeight.Medium).fontColor('#F5F5F5')
          .textAlign(TextAlign.Center)
      }
      .padding({ left: 14, right: 14, top: this.isMultiLine() ? 9 : 7, bottom: this.isMultiLine() ? 9 : 7 })
      .constraintSize({ maxWidth: '84%', minHeight: 34 })
      .backgroundColor(this.palette.isDark ? '#262626' : '#1A1A1A')
      .borderWidth(this.palette.isDark ? 1 : 0)
      .borderColor(this.palette.isDark ? 'rgba(255,255,255,0.16)' : Color.Transparent)
      .borderRadius(this.isMultiLine()
        ? FLX_HARMONY_MOBILE_UI_SPEC.toastMultiLineRadiusVp
        : FLX_HARMONY_MOBILE_UI_SPEC.toastSingleLineRadiusVp)
    }
  }
}
