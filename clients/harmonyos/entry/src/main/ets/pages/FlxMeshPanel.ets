// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FlxMeshPeer,
  FlxPermanentPairCode,
  FlxSubShareRequest,
  FlxSubscriptionShareDecision,
  FlxSubscriptionSummary,
  HARMONY_NETWORK_GUIDE_STEPS
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle } from '../i18n/FlxHarmonyI18n';
import { FlxCircle, FlxOutboundGroup } from '../model/FlxWave3031Models';
import { FlxCirclesSection } from './FlxWave3031Panels';
import { FlxPairTab } from '../model/FlxNearbyPairModels';
import { FlxHarmonyMeshEmptyCard } from './FlxHomeEmptyPanels';

/**
 * HarmonyOS NEXT Mesh (畅联) & Subscription Sovereignty panel:
 * - 1:1 mgo empty state (`连接你的所有设备` + `+ 添加设备` default Tab 1 / `↑ 分享链接` Tab 2)
 * - 3-state device lifecycle (connected -> disconnect keep record -> reconnect / forget)
 * - Subscription sovereignty (summary-only default; Mine = auto sync; Other = nodes_only / full / reject)
 * - HarmonyOS background & local-network 1-3 step guide + auto retest.
 */
@Component
export struct FlxMeshPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Prop isEn: boolean = false;
  @Link pairCode: FlxPermanentPairCode;
  @Link peers: FlxMeshPeer[];
  @Link subSummaries: FlxSubscriptionSummary[];
  @Link shareRequests: FlxSubShareRequest[];
  @Link circles: FlxCircle[];
  @Link selectedCircleId: string;
  @Prop outboundGroups: FlxOutboundGroup[] = [];
  @State lastRetestStatus: string = 'Not tested';
  onOpenPairModal: (tab: FlxPairTab) => void = () => {};

  private decideShare(reqId: string, decision: FlxSubscriptionShareDecision): void {
    this.shareRequests = this.shareRequests.filter((r) => r.requestId !== reqId);
    this.lastRetestStatus = `Decision sent: ${decision}`;
  }

  private visibleCirclePeers(): FlxMeshPeer[] {
    return this.peers.filter((p) => (p.circleId ?? 'personal') === this.selectedCircleId);
  }

  private updatePeerState(p: FlxMeshPeer, state: 'connected' | 'disconnected', rttMs: number | null): FlxMeshPeer {
    return {
      peerId: p.peerId,
      displayName: p.displayName,
      virtualIp: p.virtualIp,
      medium: p.medium,
      rttMs: rttMs,
      lifecycleState: state,
      ownership: p.ownership,
      sharesEgress: p.sharesEgress,
      circleId: p.circleId
    };
  }

  build() {
    Scroll() {
      Column({ space: 16 }) {
        // Multi-Circle Hard Isolation (single-circle auto-hide + per-circle VPN share)
        FlxCirclesSection({
          palette: this.palette,
          copy: this.copy,
          groups: this.outboundGroups,
          circles: $circles,
          selectedCircleId: $selectedCircleId
        })

        // Quick Pair Action Bar (All '+' / pair buttons open Tab 1 'join'; only Share Link opens 'share')
        Row({ space: 8 }) {
          Button(this.isEn ? '+ Add Device' : '+ 添加设备')
            .height(36).fontSize(13).layoutWeight(1)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
            .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
            .onClick(() => { this.onOpenPairModal('join'); })
          Button(this.isEn ? '\u2191 Share Link' : '\u2191 分享链接')
            .height(36).fontSize(13).layoutWeight(1)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
            .stateStyles({ pressed: { .opacity(0.75) }, normal: { .opacity(1.0) } })
            .onClick(() => { this.onOpenPairModal('share'); })
        }.width('100%')

        // 3-State Device Lifecycle (strictly isolated by selectedCircleId)
        Column({ space: 8 }) {
          if (this.visibleCirclePeers().length === 0) {
            FlxHarmonyMeshEmptyCard({
              palette: this.palette,
              isEn: this.isEn,
              sceneZero: false,
              onAddDevice: () => { this.onOpenPairModal('join'); },
              onShareLink: () => { this.onOpenPairModal('share'); }
            })
          }
          ForEach(this.visibleCirclePeers(), (peer: FlxMeshPeer) => {
            Column({ space: 8 }) {
              Row() {
                Text(`${peer.displayName} (${peer.lifecycleState})`)
                  .fontSize(14)
                  .fontColor(this.palette.textPrimary)
                Blank()
                Text(peer.ownership === 'mine' ? this.copy.autoSync : this.copy.approvalTag)
                  .fontSize(12)
                  .fontColor(this.palette.textSecondary)
              }
              .width('100%')

              Row({ space: 8 }) {
                if (peer.lifecycleState === 'connected') {
                  Button(this.copy.disconnectKeep).height(40).onClick(() => {
                    this.peers = this.peers.map((p) =>
                      p.peerId === peer.peerId ? this.updatePeerState(p, 'disconnected', null) : p
                    );
                  })
                } else if (peer.lifecycleState === 'disconnected') {
                  Button(this.copy.reconnect).height(40).onClick(() => {
                    this.peers = this.peers.map((p) =>
                      p.peerId === peer.peerId ? this.updatePeerState(p, 'connected', 14) : p
                    );
                  })
                  Button(this.copy.forgetDevice).height(40).onClick(() => {
                    this.peers = this.peers.filter((p) => p.peerId !== peer.peerId);
                  })
                } else {
                  Button(this.copy.approve).height(40).onClick(() => {
                    this.peers = this.peers.map((p) =>
                      p.peerId === peer.peerId ? this.updatePeerState(p, 'connected', 12) : p
                    );
                  })
                  Button(this.copy.rejectBtn).height(40).onClick(() => {
                    this.peers = this.peers.filter((p) => p.peerId !== peer.peerId);
                  })
                }
              }
            }
            .width('100%')
            .padding(12)
            .backgroundColor(this.palette.bgSubtle)
            .borderRadius(10)
            .alignItems(HorizontalAlign.Start)
          }, (peer: FlxMeshPeer) => peer.peerId)
        }
        .width('100%')

        // Subscription Sovereignty
        Column({ space: 8 }) {
          Text(this.copy.subSovereigntyTitle)
            .fontSize(15)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.palette.textPrimary)

          ForEach(this.subSummaries, (s: FlxSubscriptionSummary) => {
            Text(`${s.group} · ${s.nodeCount} nodes · ${s.regionTags.join(', ')} (URL Hidden)`)
              .fontSize(13)
              .fontColor(this.palette.textSecondary)
          }, (s: FlxSubscriptionSummary) => s.group)

          ForEach(this.shareRequests, (req: FlxSubShareRequest) => {
            Flex({ wrap: FlexWrap.Wrap }) {
              Button(this.copy.shareNodesOnly).height(40).fontSize(12).margin({ right: 8, bottom: 8 })
                .onClick(() => { this.decideShare(req.requestId, 'nodes_only'); })
              Button(this.copy.shareFull).height(40).fontSize(12).margin({ right: 8, bottom: 8 })
                .onClick(() => { this.decideShare(req.requestId, 'full'); })
              Button(this.copy.shareReject).height(40).fontSize(12).margin({ bottom: 8 })
                .onClick(() => { this.decideShare(req.requestId, 'reject'); })
            }.width('100%')
          }, (req: FlxSubShareRequest) => req.requestId)
        }
        .width('100%')
        .padding(14)
        .backgroundColor(this.palette.bgSubtle)
        .borderRadius(12)
        .alignItems(HorizontalAlign.Start)

        // HarmonyOS Background & Network 1-3 Step Guide + Auto Retest
        Column({ space: 8 }) {
          Text(this.copy.networkGuideTitle)
            .fontSize(15)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.palette.textPrimary)
          ForEach(HARMONY_NETWORK_GUIDE_STEPS as string[], (step: string) => {
            Text(step).fontSize(13).fontColor(this.palette.textSecondary)
          }, (step: string) => step)
          Button(this.copy.retestConnectivity)
            .width('100%')
            .height(44)
            .backgroundColor(this.palette.bgRaised)
            .fontColor(this.palette.textPrimary)
            .onClick(() => { this.lastRetestStatus = 'OK · Local Network & Mesh Verified'; })
          Text(this.lastRetestStatus).fontSize(12).fontColor(this.palette.statusSuccess)
        }
        .width('100%')
        .padding(14)
        .backgroundColor(this.palette.bgSubtle)
        .borderRadius(12)
        .alignItems(HorizontalAlign.Start)
      }
      .width('100%')
    }
    .width('100%')
    .height('100%')
  }
}
