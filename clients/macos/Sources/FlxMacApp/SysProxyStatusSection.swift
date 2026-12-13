// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Read-only host OS system proxy & capture mode inspector section (`sysproxy.status` + `tun_capability`).
/// Never mutates OS network proxy settings.
struct SysProxyStatusSection: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(localeStore.ui("sysproxy.title"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Spacer()
                Text(localeStore.ui("sysproxy.readonly"))
                    .font(.system(size: 10, weight: .medium, design: .monospaced))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(RoundedRectangle(cornerRadius: 4).fill(palette.bgSubtle.swiftUIColor))
            }
            .padding(.bottom, 8)

            hairlineDivider
            metricRow(
                label: localeStore.ui("sysproxy.capture_mode"),
                value: viewModel.effectiveCaptureModeLabel,
                isTechnical: true
            )
            hairlineDivider

            if let mixed = viewModel.status?.mixedListen, !mixed.isEmpty {
                metricRow(
                    label: localeStore.ui("sysproxy.mixed_listen"),
                    value: mixed,
                    isTechnical: true
                )
                hairlineDivider
            }

            if let probe = viewModel.sysProxyStatus?.probe {
                metricRow(
                    label: localeStore.ui("sysproxy.os_service"),
                    value: probe.serviceName,
                    isTechnical: false
                )
                hairlineDivider
                metricRow(
                    label: localeStore.ui("sysproxy.os_proxy"),
                    value: osProxySummary(probe.snapshot),
                    isTechnical: probe.snapshot.hasAnyActiveProxy
                )
                hairlineDivider
            } else {
                metricRow(
                    label: localeStore.ui("sysproxy.os_proxy"),
                    value: localeStore.ui("sysproxy.direct_clean"),
                    isTechnical: false
                )
                hairlineDivider
            }
        }
    }

    private func osProxySummary(_ snapshot: ProxySnapshot) -> String {
        if let http = snapshot.http { return "HTTP \(http.addressText)" }
        if let https = snapshot.https { return "HTTPS \(https.addressText)" }
        if let socks = snapshot.socks { return "SOCKS \(socks.addressText)" }
        return localeStore.ui("sysproxy.direct_clean")
    }

    private func metricRow(label: String, value: String, isTechnical: Bool) -> some View {
        HStack(spacing: 8) {
            Text(label)
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .lineLimit(1)
            Spacer(minLength: 8)
            Text(value)
                .font(.system(size: 11.5, weight: .medium, design: isTechnical ? .monospaced : .default))
                .monospacedDigit()
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .lineLimit(1)
                .truncationMode(.middle)
                .ltrTechnicalField()
        }
        .padding(.vertical, 7)
    }

    private var hairlineDivider: some View {
        Rectangle()
            .fill(palette.borderHairline.swiftUIColor)
            .frame(height: 1)
    }
}
