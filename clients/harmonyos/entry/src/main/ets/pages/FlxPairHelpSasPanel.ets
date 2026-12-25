// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FlxNearbyDevice,
  FlxPairHelpItem,
  buildFlxPairHelpCategories,
  flxChevronGlyph
} from '../model/FlxNearbyPairModels';

@Component
export struct FlxPairHelpView {
  @Prop palette: FlxHarmonyPalette;
  @Prop isEn: boolean = false;
  @Prop pairUri: string = '';
  @Prop shortCode: string = '';
  @State selectedId: string = '';
  @State serverTab: number = 0;
  onBack: () => void = () => {};
  onCopy: (text: string, label: string) => void = () => {};
  onOpenSelfSubnetEdit: () => void = () => {};

  private items(): FlxPairHelpItem[] {
    return buildFlxPairHelpCategories(this.pairUri, this.shortCode);
  }

  private selectedItem(): FlxPairHelpItem | undefined {
    const list = this.items();
    for (let i = 0; i < list.length; i++) {
      if (list[i].id === this.selectedId) {
        return list[i];
      }
    }
    return undefined;
  }

  build() {
    Column({ space: 10 }) {
      Row() {
        Button(this.isEn ? '< Back' : '< 返回')
          .height(30).fontSize(12).fontColor(this.palette.textPrimary)
          .backgroundColor(this.palette.bgSubtle).borderRadius(6)
          .onClick(() => {
            if (this.selectedId.length > 0) {
              this.selectedId = '';
            } else {
              this.onBack();
            }
          })
        Text(this.isEn ? 'Connection Help' : '连接帮助')
          .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          .margin({ left: 10 })
        Blank()
      }.width('100%')

      if (this.selectedId.length === 0) {
        ForEach(this.items(), (item: FlxPairHelpItem) => {
          Row() {
            Column({ space: 2 }) {
              Text(this.isEn ? item.titleEn : item.titleZh).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
              Text(this.isEn ? item.descEn : item.descZh).fontSize(11.5).fontColor(this.palette.textSecondary)
            }.alignItems(HorizontalAlign.Start).layoutWeight(1)
            Text(flxChevronGlyph(false)).fontSize(14).fontColor(this.palette.textMuted)
          }
          .width('100%').padding(12)
          .backgroundColor(this.palette.bgSubtle).borderRadius(10)
          .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
          .onClick(() => { this.selectedId = item.id; })
        }, (item: FlxPairHelpItem) => item.id)
      } else if (this.selectedItem() !== undefined) {
        Column({ space: 10 }) {
          Text(this.isEn ? (this.selectedItem()?.titleEn ?? '') : (this.selectedItem()?.titleZh ?? ''))
            .fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          ForEach(this.isEn ? (this.selectedItem()?.stepsEn ?? []) : (this.selectedItem()?.stepsZh ?? []), (step: string, idx: number) => {
            Text(`${idx + 1}. ${step}`).fontSize(12.5).fontColor(this.palette.textSecondary)
          }, (step: string) => step)

          if (this.selectedItem()?.id === 'subnet') {
            Button(this.isEn ? 'Enable Local Sharing' : '去开启本机共享')
              .height(34).fontSize(12.5).fontColor(this.palette.accentContrast)
              .backgroundColor(this.palette.accent).borderRadius(8)
              .onClick(() => { this.onOpenSelfSubnetEdit(); })
          }
          if ((this.selectedItem()?.cliCommand ?? '').length > 0) {
            if ((this.selectedItem()?.dockerCommand ?? '').length > 0) {
              Row({ space: 6 }) {
                Button(this.isEn ? 'Linux CLI' : 'Linux 命令行').layoutWeight(1).height(30).fontSize(12)
                  .backgroundColor(this.serverTab === 0 ? this.palette.bgSegActive : this.palette.bgTrack)
                  .fontColor(this.palette.textPrimary).onClick(() => { this.serverTab = 0; })
                Button(this.isEn ? 'Docker' : 'Docker 容器').layoutWeight(1).height(30).fontSize(12)
                  .backgroundColor(this.serverTab === 1 ? this.palette.bgSegActive : this.palette.bgTrack)
                  .fontColor(this.palette.textPrimary).onClick(() => { this.serverTab = 1; })
              }.width('100%')
            }
            Column({ space: 8 }) {
              Text(this.serverTab === 1 && (this.selectedItem()?.dockerCommand ?? '').length > 0
                ? (this.selectedItem()?.dockerCommand ?? '')
                : (this.selectedItem()?.cliCommand ?? ''))
                .fontSize(11).fontColor(this.palette.textPrimary)
              Button(this.isEn ? 'Copy Command' : '一键复制命令').height(32).fontSize(12)
                .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(7)
                .onClick(() => {
                  const cmd = this.serverTab === 1 && (this.selectedItem()?.dockerCommand ?? '').length > 0
                    ? (this.selectedItem()?.dockerCommand ?? '')
                    : (this.selectedItem()?.cliCommand ?? '');
                  this.onCopy(cmd, this.isEn ? 'Command copied' : '已复制命令');
                })
            }.width('100%').padding(10).backgroundColor(this.palette.bgSubtle).borderRadius(8).alignItems(HorizontalAlign.Start)
          }
        }.width('100%').alignItems(HorizontalAlign.Start)
      }
    }.width('100%').alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxPairSasView {
  @Prop palette: FlxHarmonyPalette;
  @Prop isEn: boolean = false;
  @Prop device: FlxNearbyDevice | undefined = undefined;
  @Prop incoming: boolean = false;
  @State allowSubnet: boolean = false;
  @State allowExit: boolean = false;
  onBack: () => void = () => {};
  onDecision: (decision: string) => void = () => {};

  build() {
    Column({ space: 12 }) {
      Row() {
        Button(this.isEn ? '< Back' : '< 返回').height(30).fontSize(12)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(6)
          .onClick(() => { this.onBack(); })
        Text(this.incoming ? (this.isEn ? 'Join Request' : '入网请求确认') : (this.isEn ? 'Security Verification' : '安全核对码确认'))
          .fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary).margin({ left: 10 })
        Blank()
      }.width('100%')

      Column({ space: 6 }) {
        Text(this.device?.displayName ?? 'LAN Peer').fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Text(this.device?.sasCode ?? '482 917').fontSize(28).fontWeight(FontWeight.Bold).fontColor(this.palette.accent)
        Text(this.isEn ? 'Verify that both screens display the exact same 6-digit code' : '请确认两台设备屏幕上显示的 6 位安全核对码完全一致')
          .fontSize(11.5).fontColor(this.palette.textSecondary).textAlign(TextAlign.Center)
      }
      .width('100%').padding(16).backgroundColor(this.palette.bgSubtle).borderRadius(10).alignItems(HorizontalAlign.Center)

      if (this.incoming) {
        Row() {
          Text(this.isEn ? 'Allow subnet access' : '允许访问子网').fontSize(12.5).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.allowSubnet }).onChange((v: boolean) => { this.allowSubnet = v; })
        }.width('100%')
        Row() {
          Text(this.isEn ? 'Allow as exit node' : '允许作为出口节点').fontSize(12.5).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.allowExit }).onChange((v: boolean) => { this.allowExit = v; })
        }.width('100%')
        Row({ space: 8 }) {
          Button(this.isEn ? 'Reject' : '拒绝').layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary)
            .onClick(() => { this.onDecision('reject'); })
          Button(this.isEn ? 'Allow Once' : '允许本次').layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.bgRaised).fontColor(this.palette.textPrimary)
            .onClick(() => { this.onDecision('allow_once'); })
          Button(this.isEn ? 'Always Trust' : '始终信任').layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
            .onClick(() => { this.onDecision('always_trust'); })
        }.width('100%')
      } else {
        Row({ space: 8 }) {
          Button(this.isEn ? 'Cancel' : '取消').layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary)
            .onClick(() => { this.onBack(); })
          Button(this.isEn ? 'Confirm & Connect' : '确认一致并连接').layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
            .onClick(() => { this.onDecision('confirmed'); })
        }.width('100%')
      }
    }.width('100%').alignItems(HorizontalAlign.Start)
  }
}
