// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FlxMeshPeer, FlxPermanentPairCode, FlxSubShareRequest, FlxSubscriptionShareDecision,
  FlxSubscriptionSummary
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle, translateHarmony } from '../i18n/FlxHarmonyI18n';
import { FlxCircle, FlxOutboundGroup } from '../model/FlxWave3031Models';
import { FlxMeshSelfDeviceConfig } from '../model/FlxV1Models';
import { FlxCirclesSection } from './FlxWave3031Panels';
import { FlxPairTab } from '../model/FlxNearbyPairModels';
import { FlxHarmonyMeshEmptyCard } from './FlxHomeEmptyPanels';

/**
 * HarmonyOS NEXT Single-Column V1 Mesh panel:
 * - Top bar (`[ + 添加设备 ]` Tab 1 default, `[ ↑ 分享链接 ]` Tab 2, `[ 扫一扫 ]`)
 * - Unified 3-segment search bar (`[全部设备 ▾ | 搜索设备名称或 IP... | 全部 ▾]`)
 * - LAN card with 2-line 32x32 icon-tile self & peer rows, click-to-copy IP, `⋯` -> `FlxDeviceEditModal`
 * - Subscription Sovereignty & Multi-Circle hard isolation.
 */
@Component
export struct FlxMeshPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Prop locale: string = 'en';
  @Link pairCode: FlxPermanentPairCode;
  @Link meshSelf: FlxMeshSelfDeviceConfig;
  @Link peers: FlxMeshPeer[];
  @Link subSummaries: FlxSubscriptionSummary[];
  @Link shareRequests: FlxSubShareRequest[];
  @Link circles: FlxCircle[];
  @Link selectedCircleId: string;
  @Prop outboundGroups: FlxOutboundGroup[] = [];
  @State query: string = '';
  @State statusFilter: 'all' | 'online' | 'offline' = 'all';
  onOpenPairModal: (tab: FlxPairTab) => void = () => {};
  onOpenScanner: () => void = () => {};
  onEditDevice: (deviceId: string) => void = () => {};
  onToast: (msg: string) => void = () => {};

  private t(zh: string, en: string): string {
    return translateHarmony(zh, en, this.locale);
  }

  private decideShare(reqId: string, decision: FlxSubscriptionShareDecision): void {
    this.shareRequests = this.shareRequests.filter((r: FlxSubShareRequest) => r.requestId !== reqId);
    this.onToast(`${this.t('已提交共享决定', 'Share decision sent')}: ${decision}`);
  }

  private visibleCirclePeers(): FlxMeshPeer[] {
    const q = this.query.trim().toLowerCase();
    return this.peers.filter((p: FlxMeshPeer) => {
      if ((p.circleId ?? 'personal') !== this.selectedCircleId) return false;
      if (this.statusFilter === 'online' && p.lifecycleState !== 'connected') return false;
      if (this.statusFilter === 'offline' && p.lifecycleState === 'connected') return false;
      if (q.length > 0 && !p.displayName.toLowerCase().includes(q) && !p.virtualIp.includes(q)) return false;
      return true;
    });
  }

  private updatePeerState(p: FlxMeshPeer, state: 'connected' | 'disconnected', rttMs: number | null): FlxMeshPeer {
    return {
      peerId: p.peerId, displayName: p.displayName, virtualIp: p.virtualIp, medium: p.medium,
      rttMs: rttMs, lifecycleState: state, ownership: p.ownership, sharesEgress: p.sharesEgress, circleId: p.circleId
    };
  }

  private statusLabel(): string {
    if (this.statusFilter === 'online') return this.t('在线', 'Online');
    if (this.statusFilter === 'offline') return this.t('离线', 'Offline');
    return this.t('全部', 'All');
  }

  build() {
    Scroll() {
      Column({ space: 12 }) {
        // Top Action Bar
        Row({ space: 8 }) {
          Button(`+ ${this.t('添加设备', 'Add Device')}`)
            .height(36).fontSize(13).layoutWeight(1)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
            .onClick(() => { this.onOpenPairModal('join'); })
          Button(`\u2191 ${this.t('分享链接', 'Share Link')}`)
            .height(36).fontSize(12.5)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
            .onClick(() => { this.onOpenPairModal('share'); })
          Button(this.t('扫码', 'Scan')).height(36).fontSize(12.5)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
            .onClick(() => { this.onOpenScanner(); })
        }.width('100%')

        // Unified 3-segment search bar: [全部设备 ▾ | 搜索设备名称或 IP... | 全部 ▾]
        Row({ space: 4 }) {
          Button(`${this.t('全部设备', 'All Devices')} \u25BE`)
            .height(36).fontSize(11.5).padding({ left: 8, right: 8 })
            .backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
            .bindMenu([
              { value: this.t('默认局域网', 'Default LAN'), action: () => { this.selectedCircleId = 'personal'; } }
            ])
          TextInput({ placeholder: this.t('搜索设备名称或 IP...', 'Search device name or IP...'), text: this.query })
            .layoutWeight(1).height(36).fontSize(13).backgroundColor(Color.Transparent).fontColor(this.palette.textPrimary)
            .onChange((val: string) => { this.query = val; })
          Button(`${this.statusLabel()} \u25BE`)
            .height(36).fontSize(11.5).padding({ left: 8, right: 8 })
            .backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
            .bindMenu([
              { value: this.t('全部', 'All'), action: () => { this.statusFilter = 'all'; } },
              { value: this.t('在线', 'Online'), action: () => { this.statusFilter = 'online'; } },
              { value: this.t('离线', 'Offline'), action: () => { this.statusFilter = 'offline'; } }
            ])
        }
        .width('100%').padding({ left: 4, right: 4 })
        .backgroundColor(this.palette.bgElevated)
        .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(9)

        FlxCirclesSection({
          palette: this.palette, copy: this.copy, groups: this.outboundGroups,
          circles: $circles, selectedCircleId: $selectedCircleId
        })

        // Self Device 2-line 32x32 tile
        Row({ space: 10 }) {
          Column() { Text('HM').fontSize(11).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary) }
            .width(32).height(32).borderRadius(8).backgroundColor(this.palette.bgSubtle).justifyContent(FlexAlign.Center)
          Column({ space: 2 }) {
            Row({ space: 6 }) {
              Text(this.meshSelf.deviceName).fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
              Text(this.t('本机', 'This Device')).fontSize(10).fontColor(this.palette.textSecondary)
                .padding({ left: 5, right: 5, top: 1, bottom: 1 }).backgroundColor(this.palette.bgSubtle).borderRadius(4)
            }
            Text(`${this.meshSelf.lanIps['personal'] ?? '100.64.1.3'}${this.meshSelf.subnetSharingEnabled ? ' · ' + this.t('内网共享', 'Subnet') : ''}${this.meshSelf.shieldsUp ? ' · ' + this.t('隐身', 'Stealth') : ''}`)
              .fontSize(11.5).fontColor(this.palette.textSecondary)
              .onClick(() => { this.onToast(this.t('已复制本机 IP', 'Copied device IP')); })
          }.alignItems(HorizontalAlign.Start).layoutWeight(1)
          Button('\u22EF').width(30).height(30).fontSize(14).backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
            .onClick(() => { this.onEditDevice('self'); })
        }
        .width('100%').padding(12).backgroundColor(this.palette.bgElevated)
        .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)

        if (this.visibleCirclePeers().length === 0) {
          FlxHarmonyMeshEmptyCard({
            palette: this.palette, locale: this.locale, sceneZero: false,
            onAddDevice: () => { this.onOpenPairModal('join'); },
            onShareLink: () => { this.onOpenPairModal('share'); }
          })
        } else {
          ForEach(this.visibleCirclePeers(), (peer: FlxMeshPeer) => {
            Row({ space: 10 }) {
              Column() { Text('PC').fontSize(11).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary) }
                .width(32).height(32).borderRadius(8).backgroundColor(this.palette.bgSubtle).justifyContent(FlexAlign.Center)
              Column({ space: 2 }) {
                Text(peer.displayName).fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
                Text(`${peer.virtualIp} · ${peer.lifecycleState === 'connected' ? `${peer.rttMs ?? 4}ms` : this.t('离线', 'Offline')}`)
                  .fontSize(11.5).fontColor(this.palette.textSecondary)
                  .onClick(() => { this.onToast(`${this.t('已复制 IP', 'Copied IP')}: ${peer.virtualIp}`); })
              }.alignItems(HorizontalAlign.Start).layoutWeight(1)
              Toggle({ type: ToggleType.Switch, isOn: peer.lifecycleState === 'connected' })
                .onChange((on: boolean) => {
                  this.peers = this.peers.map((p: FlxMeshPeer) =>
                    p.peerId === peer.peerId ? this.updatePeerState(p, on ? 'connected' : 'disconnected', on ? 12 : null) : p
                  );
                })
              Button('\u22EF').width(28).height(28).fontSize(14).backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
                .onClick(() => { this.onEditDevice(peer.peerId); })
            }
            .width('100%').padding(12).backgroundColor(this.palette.bgElevated)
            .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
          }, (peer: FlxMeshPeer) => peer.peerId)
        }

        if (this.shareRequests.length > 0) {
          Column({ space: 8 }) {
            Text(this.copy.subSovereigntyTitle).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
            ForEach(this.shareRequests, (req: FlxSubShareRequest) => {
              Row({ space: 6 }) {
                Button(this.copy.shareNodesOnly).height(34).fontSize(11.5).onClick(() => { this.decideShare(req.requestId, 'nodes_only'); })
                Button(this.copy.shareFull).height(34).fontSize(11.5).onClick(() => { this.decideShare(req.requestId, 'full'); })
                Button(this.copy.shareReject).height(34).fontSize(11.5).onClick(() => { this.decideShare(req.requestId, 'reject'); })
              }
            }, (req: FlxSubShareRequest) => req.requestId)
          }.width('100%').padding(12).backgroundColor(this.palette.bgElevated).borderRadius(10).alignItems(HorizontalAlign.Start)
        }
      }.width('100%').padding(16)
    }.width('100%').height('100%')
  }
}
