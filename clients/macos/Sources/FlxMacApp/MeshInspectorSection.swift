// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 5 Universal Mesh view (`mesh.status`, `mesh.peers`, `mesh.expose`) built with
/// flat 1px hairline rows, strict LTR isolation for cryptographic fingerprints / IPs,
/// End-State Truth badges, and default-deny `PortExposureAcl` high-risk port warnings.
struct MeshInspectorSection: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    @State private var exposePortInput: String = ""
    @State private var exposeLabelInput: String = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "point.3.connected.trianglepath.dotted")
                    .font(.system(size: 13, weight: .regular))
                    .foregroundStyle(palette.accent.swiftUIColor)
                Text(localeStore.ui("mesh.title"))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                Spacer()
                if let mesh = viewModel.meshStatus {
                    meshTruthBadge(mesh.overallTruth)
                }
            }

            if let mesh = viewModel.meshStatus {
                sovereignIdentityRows(mesh)
                peersSection
                subnetAndExitSection(mesh)
                portAclSection(mesh)
            } else {
                Text(localeStore.ui("mesh.peers.none"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
            }
        }
    }

    // MARK: - Sovereign Ed25519 Identity & MagicDNS

    private func sovereignIdentityRows(_ mesh: MeshStatusSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            hairlineDivider
            identityRow(
                label: localeStore.ui("mesh.fingerprint"),
                value: mesh.localPubkeyFingerprint
            )
            hairlineDivider
            identityRow(
                label: localeStore.ui("mesh.magic_dns"),
                value: mesh.magicDnsSuffix
            )
            hairlineDivider
            identityRow(
                label: localeStore.ui("mesh.virtual_ip"),
                value: "\(mesh.localVirtualIp) (\(mesh.activeInterface))"
            )
            hairlineDivider
        }
    }

    private func identityRow(label: String, value: String) -> some View {
        HStack(spacing: 8) {
            Text(label)
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .lineLimit(1)
            Spacer(minLength: 8)
            Text(value)
                .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .lineLimit(1)
                .truncationMode(.middle)
                .ltrTechnicalField()
        }
        .padding(.vertical, 5.5)
    }

    // MARK: - Peers (Empty-State Subtraction: 1 quiet hairline row when empty)

    private var peersSection: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(localeStore.ui("mesh.peers"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Spacer()
                Text("\(viewModel.meshPeers.count)")
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .ltrTechnicalField()
            }
            .padding(.bottom, 6)

            hairlineDivider
            if viewModel.meshPeers.isEmpty {
                // Empty-State Subtraction: single quiet hairline row, never a dashed box
                HStack {
                    Text(localeStore.ui("mesh.peers.none"))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                    Spacer()
                }
                .padding(.vertical, 10)
                hairlineDivider
            } else {
                ForEach(viewModel.meshPeers) { peer in
                    peerRow(peer)
                    hairlineDivider
                }
            }
        }
    }

    private func peerRow(_ peer: MeshPeerRecord) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text(peer.identity.hostname)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if let rtt = peer.lastRttMs {
                    Text("\(rtt) ms")
                        .font(.system(size: 11, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .ltrTechnicalField()
                }
                meshTruthBadge(peer.linkTruth)
            }

            HStack(spacing: 8) {
                Text(peer.identity.virtualIp)
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .ltrTechnicalField()
                Text(peer.identity.pubkeyFingerprint)
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .ltrTechnicalField()
            }
        }
        .padding(.vertical, 5.5)
    }

    // MARK: - Subnet Router & Exit Node

    @ViewBuilder
    private func subnetAndExitSection(_ mesh: MeshStatusSnapshot) -> some View {
        if !mesh.subnetRoutes.isEmpty || mesh.exitNode != nil {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(mesh.subnetRoutes) { route in
                    HStack(spacing: 8) {
                        Text(localeStore.ui("mesh.subnets"))
                            .font(.system(size: 11.5))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Spacer()
                        Text(route.cidr)
                            .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .ltrTechnicalField()
                        Circle()
                            .fill(
                                route.verified
                                    ? palette.statusSuccess.swiftUIColor
                                    : palette.textMuted.swiftUIColor
                            )
                            .frame(width: 6, height: 6)
                    }
                    .padding(.vertical, 7)
                    hairlineDivider
                }

                if let exitNode = mesh.exitNode {
                    HStack(spacing: 8) {
                        Text(localeStore.ui("mesh.exit_node"))
                            .font(.system(size: 11.5))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Spacer()
                        Text(exitNode.peerId)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .ltrTechnicalField()
                        meshTruthBadge(exitNode.state)
                    }
                    .padding(.vertical, 7)
                    hairlineDivider
                }
            }
        }
    }

    // MARK: - Default-Deny PortExposureAcl

    private func portAclSection(_ mesh: MeshStatusSnapshot) -> some View {
        let parsedPort = UInt16(exposePortInput.trimmingCharacters(in: .whitespacesAndNewlines))
        let isHighRiskDraft = parsedPort.map { PortExposureRule.highRiskDefaultDeniedPorts.contains($0) } ?? false

        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(localeStore.ui("mesh.acl.title"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Spacer()
                Text(localeStore.ui("mesh.acl.default_deny"))
                    .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(RoundedRectangle(cornerRadius: 4).fill(palette.bgSubtle.swiftUIColor))
            }

            if !mesh.exposedPorts.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    hairlineDivider
                    ForEach(mesh.exposedPorts) { rule in
                        HStack(spacing: 8) {
                            Text(":\(String(rule.port))")
                                .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                                .monospacedDigit()
                                .foregroundStyle(
                                    rule.isHighRiskPort
                                        ? palette.statusAmber.swiftUIColor
                                        : palette.textPrimary.swiftUIColor
                                )
                                .ltrTechnicalField()
                            Text(rule.label)
                                .font(.system(size: 11.5))
                                .foregroundStyle(palette.textSecondary.swiftUIColor)
                                .lineLimit(1)
                            Spacer()
                            if rule.requirePeerSignature {
                                Image(systemName: "key")
                                    .font(.system(size: 10.5))
                                    .foregroundStyle(palette.textMuted.swiftUIColor)
                            }
                        }
                        .padding(.vertical, 6)
                        hairlineDivider
                    }
                }
            }

            HStack(spacing: 6) {
                Group {
                    if isStaticSnapshot {
                        Text(exposePortInput.isEmpty ? localeStore.ui("mesh.acl.port_placeholder") : exposePortInput)
                            .foregroundStyle(exposePortInput.isEmpty ? palette.textMuted.swiftUIColor : palette.textPrimary.swiftUIColor)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        TextField(localeStore.ui("mesh.acl.port_placeholder"), text: $exposePortInput)
                            .textFieldStyle(.plain)
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                    }
                }
                .font(.system(size: 11.5, design: .monospaced))
                .padding(.horizontal, 8)
                .frame(width: 72, height: 30)
                .background(RoundedRectangle(cornerRadius: 6).fill(palette.bgSubtle.swiftUIColor))
                .ltrTechnicalField()

                Group {
                    if isStaticSnapshot {
                        Text(exposeLabelInput.isEmpty ? localeStore.ui("mesh.acl.label_placeholder") : exposeLabelInput)
                            .foregroundStyle(exposeLabelInput.isEmpty ? palette.textMuted.swiftUIColor : palette.textPrimary.swiftUIColor)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        TextField(localeStore.ui("mesh.acl.label_placeholder"), text: $exposeLabelInput)
                            .textFieldStyle(.plain)
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                    }
                }
                .font(.system(size: 11.5))
                .padding(.horizontal, 8)
                .frame(height: 30)
                .background(RoundedRectangle(cornerRadius: 6).fill(palette.bgSubtle.swiftUIColor))

                Button {
                    guard let port = parsedPort, port > 0 else { return }
                    Task {
                        await viewModel.exposeMeshPort(port: port, label: exposeLabelInput)
                        if viewModel.meshExposeWarning == nil {
                            exposePortInput = ""
                            exposeLabelInput = ""
                        }
                    }
                } label: {
                    Text(localeStore.ui("mesh.acl.expose"))
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .padding(.horizontal, 10)
                        .frame(height: 30)
                        .background(RoundedRectangle(cornerRadius: 6).fill(palette.bgRaised.swiftUIColor))
                }
                .buttonStyle(.plain)
                .disabled(parsedPort == nil || parsedPort == 0)
            }

            if isHighRiskDraft || viewModel.meshExposeWarning != nil {
                HStack(alignment: .top, spacing: 6) {
                    Image(systemName: "exclamationmark.shield")
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .padding(.top, 1)
                    Text(viewModel.meshExposeWarning ?? localeStore.ui("mesh.acl.high_risk_hint"))
                        .font(.system(size: 11))
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .lineSpacing(2)
                }
                .padding(.horizontal, 9)
                .padding(.vertical, 7)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .fill(palette.statusAmberSubtle.swiftUIColor)
                )
            }
        }
    }

    // MARK: - Helpers

    private func meshTruthBadge(_ truth: MeshLinkTruth) -> some View {
        let fg: Color
        let bg: Color
        switch truth {
        case .directVerified:
            fg = palette.statusSuccess.swiftUIColor
            bg = palette.statusSuccessSubtle.swiftUIColor
        case .relayedVerified:
            fg = palette.accent.swiftUIColor
            bg = palette.accentSubtle.swiftUIColor
        case .degraded:
            fg = palette.statusAmber.swiftUIColor
            bg = palette.statusAmberSubtle.swiftUIColor
        case .offline:
            fg = palette.statusDanger.swiftUIColor
            bg = palette.statusDangerSubtle.swiftUIColor
        case .pendingVerify, .connecting:
            fg = palette.textSecondary.swiftUIColor
            bg = palette.bgSubtle.swiftUIColor
        }

        return HStack(spacing: 4) {
            Circle()
                .fill(fg)
                .frame(width: 5.5, height: 5.5)
            Text(localeStore.ui("mesh.truth.\(truth.rawValue)"))
                .font(.system(size: 10, weight: .medium, design: .monospaced))
                .foregroundStyle(fg)
                .lineLimit(1)
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 2.5)
        .background(Capsule().fill(bg))
    }

    private var hairlineDivider: some View {
        Rectangle()
            .fill(palette.borderHairline.swiftUIColor)
            .frame(height: 1)
    }
}
