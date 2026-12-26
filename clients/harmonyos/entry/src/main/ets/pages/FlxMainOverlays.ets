// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import { translateHarmony } from '../i18n/FlxHarmonyI18n';
import { FlxForegroundMode, FlxMeshPeer, FlxPermanentPairCode } from '../model/FlxWave18Models';
import { FlxCircle } from '../model/FlxWave3031Models';
import {
  FlxMeshSelfDeviceConfig, FlxRemoteRuleSet, FlxZeroTabFeedbackDraft, buildPcTrayPopoverModel
} from '../model/FlxV1Models';
import { FlxPairTab } from '../model/FlxNearbyPairModels';
import { FlxHarmonyToastOverlay } from './FlxHomeEmptyPanels';
import { FlxPairModal } from './FlxPairModal';
import { FlxAddUniversalModal, FlxDeviceEditModal, FlxQrScannerModal, FlxRuleDbModal } from './FlxModalsPanel';
import { FlxV1ZeroTabFeedbackPanel } from './FlxV1Panels';

/**
 * Modal & overlay host for `FlxMainPage`:
 * keeps `FlxMainPage.ets` cohesive and <= 400 lines while mounting Pair, AddUniversal,
 * QR Scanner, Device Edit, Rule DB, Feedback, 2in1 PC Tray Popover, and Logo-Free Toast.
 */
@Component
export struct FlxMainOverlays {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'zh-CN';
  @Prop isWide: boolean = false;
  @Prop hasNodes: boolean = false;
  @Prop hasPeers: boolean = false;
  @Prop routingMode: FlxForegroundMode = 'rule';
  @Prop virtualNicEnabled: boolean = true;
  @Link pairCode: FlxPermanentPairCode;
  @Link meshSelf: FlxMeshSelfDeviceConfig;
  @Link peers: FlxMeshPeer[];
  @Prop circles: FlxCircle[] = [];
  @Link remoteRuleSets: FlxRemoteRuleSet[];
  @Link feedbackDraft: FlxZeroTabFeedbackDraft;
  @Link showPairModal: boolean;
  @Prop pairInitialTab: FlxPairTab = 'join';
  @Link showAddUniversalModal: boolean;
  @Link showQrModal: boolean;
  @Link showRuleDbModal: boolean;
  @Link showFeedbackModal: boolean;
  @Link showTrayPopover: boolean;
  @Link editingDeviceId: string;
  @Prop toastText: string = '';

  onToast: (msg: string) => void = () => {};
  onRegeneratePair: () => void = () => {};
  onSubmitUniversal: (raw: string, name: string) => void = () => {};
  onSaveSelfDevice: (cfg: FlxMeshSelfDeviceConfig) => void = () => {};
  onDeletePeer: (peerId: string) => void = () => {};
  onUpsertRuleSet: (rs: FlxRemoteRuleSet) => void = () => {};
  onSubmitFeedback: (summary: string) => void = () => {};

  private t(zh: string, en: string): string {
    return translateHarmony(zh, en, this.locale);
  }

  build() {
    Stack({ alignContent: Alignment.Bottom }) {
      if (this.showTrayPopover) {
        Column({ space: 8 }) {
          Text(buildPcTrayPopoverModel(this.hasNodes, this.hasPeers, this.routingMode, this.virtualNicEnabled, this.locale).openMainWindowLabel)
            .fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(buildPcTrayPopoverModel(this.hasNodes, this.hasPeers, this.routingMode, this.virtualNicEnabled, this.locale).meshEmptySubtitle)
            .fontSize(11.5).fontColor(this.palette.textSecondary)
          Row({ space: 6 }) {
            Button(buildPcTrayPopoverModel(this.hasNodes, this.hasPeers, this.routingMode, this.virtualNicEnabled, this.locale).proxyEmptyCta)
              .layoutWeight(1).height(32).fontSize(12).backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
              .onClick(() => { this.showTrayPopover = false; this.showAddUniversalModal = true; })
            Button(this.t('关闭', 'Close')).height(32).fontSize(12).onClick(() => { this.showTrayPopover = false; })
          }.width('100%')
        }
        .width(280).padding(12).margin({ bottom: 24 })
        .backgroundColor(this.palette.bgElevated)
        .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(12)
      }

      if (this.showPairModal) {
        Column() {
          FlxPairModal({
            palette: this.palette, isWide: this.isWide, isEn: this.locale.toLowerCase().startsWith('en'),
            pairCode: $pairCode, initialTab: this.pairInitialTab,
            onClose: () => { this.showPairModal = false; }, onToast: (msg: string) => { this.onToast(msg); },
            onRegenerate: () => { this.onRegeneratePair(); },
            onJoinSubmit: (raw: string) => {
              if (raw.trim().length > 0) {
                this.showPairModal = false;
                this.onToast(this.t('正在连接设备…', 'Connecting device...'));
              }
            },
            onOpenSelfSubnetEdit: () => {
              this.showPairModal = false;
              this.meshSelf = {
                deviceName: this.meshSelf.deviceName, shieldsUp: this.meshSelf.shieldsUp, allowExitNode: this.meshSelf.allowExitNode,
                subnetSharingEnabled: true, subnetRoutes: this.meshSelf.subnetRoutes, customRelayUrl: this.meshSelf.customRelayUrl,
                circleIds: this.meshSelf.circleIds, lanIps: this.meshSelf.lanIps
              };
              this.editingDeviceId = 'self';
            }
          })
        }.width('100%').height('100%').padding(this.isWide ? 36 : 12).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.showAddUniversalModal) {
        Column() {
          Column() {
            FlxAddUniversalModal({
              palette: this.palette, locale: this.locale, onClose: () => { this.showAddUniversalModal = false; },
              onOpenScanner: () => { this.showQrModal = true; },
              onSubmitUniversal: (raw: string, name: string) => { this.onSubmitUniversal(raw, name); },
              onToast: (m: string) => { this.onToast(m); }
            })
          }.width('100%').constraintSize({ maxWidth: this.isWide ? 468 : '100%' })
        }.width('100%').height('100%').padding(20).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.showQrModal) {
        Column() {
          Column() {
            FlxQrScannerModal({
              palette: this.palette, locale: this.locale, onClose: () => { this.showQrModal = false; },
              onDecodedPayload: (payload: string) => { this.showQrModal = false; this.onSubmitUniversal(payload, ''); }
            })
          }.width('100%').constraintSize({ maxWidth: this.isWide ? 468 : '100%' })
        }.width('100%').height('100%').padding(20).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.editingDeviceId.length > 0) {
        Column() {
          Column() {
            FlxDeviceEditModal({
              palette: this.palette, locale: this.locale, deviceId: this.editingDeviceId,
              meshSelf: $meshSelf, peers: $peers, circles: this.circles,
              onClose: () => { this.editingDeviceId = ''; },
              onSaved: (cfg: FlxMeshSelfDeviceConfig) => { this.onSaveSelfDevice(cfg); },
              onDeleted: (pid: string) => { this.onDeletePeer(pid); }
            })
          }.width('100%').constraintSize({ maxWidth: this.isWide ? 468 : '100%' })
        }.width('100%').height('100%').padding(20).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.showRuleDbModal) {
        Column() {
          Column() {
            FlxRuleDbModal({
              palette: this.palette, locale: this.locale, remoteRuleSets: $remoteRuleSets,
              onClose: () => { this.showRuleDbModal = false; },
              onUpsertRuleSet: (rs: FlxRemoteRuleSet) => { this.onUpsertRuleSet(rs); },
              onToast: (m: string) => { this.onToast(m); }
            })
          }.width('100%').constraintSize({ maxWidth: this.isWide ? 468 : '100%' })
        }.width('100%').height('100%').padding(20).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.showFeedbackModal) {
        Column() {
          Column() {
            FlxV1ZeroTabFeedbackPanel({
              palette: this.palette, locale: this.locale, draft: $feedbackDraft,
              onClose: () => { this.showFeedbackModal = false; },
              onSubmitRpc: (s: string) => { this.onSubmitFeedback(s); },
              onToast: (m: string) => { this.onToast(m); }
            })
          }.width('100%').constraintSize({ maxWidth: this.isWide ? 468 : '100%' }).backgroundColor(this.palette.bgElevated).borderRadius(14)
        }.width('100%').height('100%').padding(20).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center).backgroundColor('rgba(0,0,0,0.45)')
      }

      if (this.toastText.length > 0) {
        Column() { FlxHarmonyToastOverlay({ palette: this.palette, message: this.toastText }) }
          .margin({ bottom: 72 }).hitTestBehavior(HitTestMode.None)
      }
    }
    .width('100%').height('100%').hitTestBehavior(HitTestMode.Transparent)
  }
}
