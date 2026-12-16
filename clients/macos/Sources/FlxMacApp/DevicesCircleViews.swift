// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 31B modal to create a new hard-isolated sovereign circle (e.g., Family / Work Team).
struct NewCircleSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var circleName: String = ""

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: AnyView {
        flxErase {
            FlxVStack(alignment: .leading, spacing: 14) {
                FlxHStack {
                    flxText(localeStore.ui("w31.new_circle"), 17, .semibold, palette.textPrimary)
                        .flxTrack(-0.25)
                    Spacer()
                    FlxBtn { viewModel.wave3031.isNewCircleSheetPresented = false } label: {
                        flxIcon("xmark", 11.5, .semibold, palette.textSecondary)
                            .flxFrame(width: 26, height: 26)
                            .craftBg(palette.inputFill, radius: 7)
                    }
                }

                TextField(localeStore.ui("w31.circle_name_placeholder"), text: $circleName)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(13))
                    .flxFg(palette.textPrimary)
                    .flxPad(flxEdge(10, 8))
                    .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 8)

                FlxHStack(alignment: .top, spacing: 7) {
                    flxIcon("lock.shield", 12, .medium, palette.statusGreen)
                        .flxPad(.top, 1)
                    flxText(localeStore.ui("w31.circle_isolation_hint"), 11.5, .regular, palette.textSecondary)
                        .flxFixed(horizontal: false, vertical: true)
                }
                .flxPad(10)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8)

                flxDivider(palette.hairline)

                FlxHStack(spacing: 8) {
                    Spacer()
                    CraftBorderedButton(title: localeStore.ui("add.cancel"), height: 30, horizontalPadding: 12, palette: palette) {
                        viewModel.wave3031.isNewCircleSheetPresented = false
                    }
                    CraftPrimaryButton(
                        title: localeStore.ui("w31.save"),
                        height: 30,
                        horizontalPadding: 14,
                        fontSize: 12,
                        palette: palette,
                        disabled: circleName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || viewModel.wave3031.isMutatingCircle
                    ) {
                        Task { _ = await viewModel.createCircle(displayName: circleName) }
                    }
                }
            }
            .flxPad(20)
            .flxFrame(width: 400)
            .flxFillBg(palette.cardSurface)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
        }
    }
}

/// Static zero-struct `AnyView` helpers for Wave 31B multi-circle hard isolation & per-circle VPN Share.
enum Wave31CircleViews {
    /// Progressive disclosure: when only 1 default circle exists, shows only a lightweight `+ New Circle`
    /// button row; once `>1` circles exist, shows the clean horizontal circle switcher bar + isolation note.
    @MainActor
    static func circleHeaderBar(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        let circles = viewModel.wave3031.circles
        let selectedId = viewModel.activeSelectedCircle?.circleId ?? "personal"

        if circles.count <= 1 {
            return AnyView(EmptyView())
        }

        return FlxVStack(alignment: .leading, spacing: 8) {
            FlxHStack(spacing: 6) {
                flxHList(spacing: 6, circles.map { circle in
                    let isSelected = circle.circleId == selectedId
                    let title = circle.isPersonal ? localeStore.ui("w31.circle_personal") : circle.displayName
                    return FlxBtn {
                        viewModel.wave3031.selectedCircleId = circle.circleId
                    } label: {
                        FlxHStack(spacing: 5) {
                            if circle.isVpnShareEnabled {
                                CraftStatusDot(color: isSelected ? palette.textOnAccent : palette.statusGreen, size: 5)
                            }
                            flxText(title, 12, isSelected ? .semibold : .medium, isSelected ? palette.textOnAccent : palette.textPrimary)
                                .flxLineLimit(1)
                        }
                        .flxPad(.horizontal, 11)
                        .flxFrame(height: 26)
                        .craftCapsuleSurface(
                            fill: isSelected ? palette.accent : palette.cardSurface,
                            border: isSelected ? palette.accent : palette.cardBorder,
                            lineWidth: 0.5
                        )
                    }
                })

                Spacer(minLength: 6)

                CraftBorderedButton(
                    title: localeStore.ui("w31.new_circle"),
                    systemImage: "plus",
                    height: 26,
                    horizontalPadding: 9,
                    palette: palette
                ) {
                    viewModel.wave3031.isNewCircleSheetPresented = true
                }
            }

            FlxHStack(spacing: 6) {
                flxIcon("lock.shield", 11, .regular, palette.textTertiary)
                flxText(localeStore.ui("w31.circle_isolation_hint"), 11.5, .regular, palette.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            }
        }
    }

    /// Per-circle VPN Share control section (1 Strategy B monochrome toggle; when ON, reveals
    /// `Exit Only (Recommended)` vs `Sync Subscriptions` + custom monochrome group Menu + reassurance copy).
    @MainActor
    static func circleVpnShareCard(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        guard let circle = viewModel.activeSelectedCircle else {
            return AnyView(EmptyView())
        }
        let isOn = circle.isVpnShareEnabled
        let groups = viewModel.wave3031.outboundGroups
        let boundGroup = groups.first { $0.groupId == circle.vpnShareTargetGroupId }
        let boundLabel = boundGroup?.name ?? localeStore.ui("w31.default_shared_group")

        return FlxVStack(alignment: .leading, spacing: 10) {
            FlxHStack(alignment: .center, spacing: 12) {
                FlxVStack(alignment: .leading, spacing: 2) {
                    flxText(localeStore.ui("w31.vpn_share_title"), 13, .medium, palette.textPrimary)
                    flxText(localeStore.ui("w31.vpn_share_safe_hint"), 11, .regular, palette.textSecondary)
                        .flxFixed(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                CraftToggleSwitch(
                    isOn: isOn,
                    activeColor: palette.accent,
                    palette: palette,
                    disabled: viewModel.wave3031.isMutatingCircle
                ) { next in
                    Task {
                        _ = await viewModel.setCircleVpnShare(
                            circleId: circle.circleId,
                            mode: next ? .exitOnly : .disabled,
                            targetGroupId: circle.vpnShareTargetGroupId
                        )
                    }
                }
            }

            if isOn {
                flxDivider(palette.hairline)

                CraftSegmentedControl(
                    options: VpnShareMode.activeModes,
                    selection: circle.vpnShareMode == .fullSubSync ? .fullSubSync : .exitOnly,
                    label: { localeStore.ui("w31.vpn_share_mode.\($0.rawValue)") },
                    palette: palette,
                    compact: true,
                    equalWidth: true
                ) { mode in
                    Task {
                        _ = await viewModel.setCircleVpnShare(
                            circleId: circle.circleId,
                            mode: mode,
                            targetGroupId: circle.vpnShareTargetGroupId
                        )
                    }
                }

                if !groups.isEmpty {
                    FlxHStack(spacing: 8) {
                        flxText(localeStore.ui("w31.vpn_share_group"), 12, .medium, palette.textSecondary)
                        Spacer()
                        FlxHStack(spacing: 6) {
                            flxText(boundLabel, 12, .medium, palette.textPrimary).flxLineLimit(1)
                            flxIcon("chevron.up.chevron.down", 9.5, .medium, palette.textSecondary)
                        }
                        .flxPad(.horizontal, 9)
                        .flxFrame(height: 26)
                        .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 7, lineWidth: 0.5)
                        .overlay {
                            Menu {
                                ForEach(groups) { grp in
                                    Button {
                                        Task {
                                            _ = await viewModel.setCircleVpnShare(
                                                circleId: circle.circleId,
                                                mode: circle.vpnShareMode,
                                                targetGroupId: grp.groupId
                                            )
                                        }
                                    } label: {
                                        if grp.groupId == circle.vpnShareTargetGroupId {
                                            Label(grp.name, systemImage: "checkmark")
                                        } else {
                                            Text(grp.name)
                                        }
                                    }
                                }
                            } label: {
                                Color.clear
                            }
                            .menuStyle(.borderlessButton)
                            .menuIndicator(.hidden)
                            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    }
                }

                if viewModel.wave3031.vpnShareNoticeCircleId == circle.circleId || circle.vpnShareMode == .exitOnly {
                    FlxHStack(spacing: 6) {
                        CraftStatusDot(color: palette.statusGreen, size: 5.5)
                        flxText(localeStore.ui("w31.vpn_share_safe_hint"), 11, .medium, palette.statusGreen)
                            .flxFixed(horizontal: false, vertical: true)
                    }
                }
            }
        }
        .flxPad(14)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }
}
