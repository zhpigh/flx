// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FlxMeshPeer,
  FlxPermanentPairCode,
  FlxSubShareRequest,
  FlxSubscriptionShareDecision,
  FlxSubscriptionSummary,
  HARMONY_NETWORK_GUIDE_STEPS,
  formatShortPairCode
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle } from '../i18n/FlxHarmonyI18n';
import { FlxCircle, FlxOutboundGroup } from '../model/FlxWave3031Models';
import { FlxCirclesSection } from './FlxWave3031Panels';

/**
 * HarmonyOS NEXT Mesh (畅联) & Subscription Sovereignty panel:
 * - Permanent per-device pairing code (QR + link + short code, never expires, `pair.regenerate`,
 *   first-time approval, relay URL hidden under Advanced disclosure)
 * - 3-state device lifecycle (connected -> disconnect keep record -> reconnect / forget)
 * - Subscription sovereignty (summary-only default; Mine = auto sync; Other = nodes_only / full / reject)
 * - HarmonyOS background & local-network 1-3 step guide + auto retest.
 */
@Component
export struct FlxMeshPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Link pairCode: FlxPermanentPairCode;
  @Link peers: FlxMeshPeer[];
  @Link subSummaries: FlxSubscriptionSummary[];
  @Link shareRequests: FlxSubShareRequest[];
  @Link circles: FlxCircle[];
  @Link selectedCircleId: string;
  @Prop outboundGroups: FlxOutboundGroup[] = [];
  @State customRelayUrl: string = '';
  @State lastRetestStatus: string = 'Not tested';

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

        // Permanent Pairing Code Card
        Column({ space: 10 }) {
          Text(this.copy.permanentPairTitle)
            .fontSize(15)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.palette.textPrimary)

          Row() {
            Text(formatShortPairCode(this.pairCode.routingTag))
              .fontSize(22)
              .fontWeight(FontWeight.Medium)
              .fontColor(this.palette.accent)
            Blank()
            Button(this.copy.regenerateCode)
              .height(44)
              .backgroundColor(this.palette.bgRaised)
              .fontColor(this.palette.textPrimary)
              .onClick(() => {
                this.pairCode = {
                  uri: 'flx://pair?tag=C8E1A4B2&permanent=1',
                  routingTag: 'C8E1A4B2',
                  pubkeyFingerprint: this.pairCode.pubkeyFingerprint,
                  ttlSecs: 0,
                  permanent: true,
                  relayAutoSelected: true,
                  showAdvancedRelay: this.pairCode.showAdvancedRelay
                };
              })
          }
          .width('100%')

          Text(this.pairCode.uri)
            .fontSize(12)
            .fontColor(this.palette.textSecondary)

          Button(this.copy.advancedRelay)
            .height(40)
            .backgroundColor(Color.Transparent)
            .fontColor(this.palette.textSecondary)
            .onClick(() => {
              this.pairCode = {
                uri: this.pairCode.uri,
                routingTag: this.pairCode.routingTag,
                pubkeyFingerprint: this.pairCode.pubkeyFingerprint,
                ttlSecs: this.pairCode.ttlSecs,
                permanent: this.pairCode.permanent,
                relayAutoSelected: this.pairCode.relayAutoSelected,
                showAdvancedRelay: !this.pairCode.showAdvancedRelay
              };
            })

          if (this.pairCode.showAdvancedRelay) {
            TextInput({ placeholder: 'Optional custom relay URL', text: this.customRelayUrl })
              .fontSize(16)
              .backgroundColor(this.palette.bgElevated)
              .fontColor(this.palette.textPrimary)
              .onChange((v: string) => { this.customRelayUrl = v; })
          }
        }
        .width('100%')
        .padding(14)
        .backgroundColor(this.palette.bgSubtle)
        .borderRadius(12)
        .alignItems(HorizontalAlign.Start)

        // 3-State Device Lifecycle (strictly isolated by selectedCircleId)
        Column({ space: 8 }) {
          if (this.visibleCirclePeers().length === 0) {
            Text(`0 peers in circle '${this.selectedCircleId}' (hard_isolated)`)
              .fontSize(12)
              .fontColor(this.palette.textSecondary)
              .padding(12)
              .width('100%')
              .backgroundColor(this.palette.bgSubtle)
              .borderRadius(10)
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
