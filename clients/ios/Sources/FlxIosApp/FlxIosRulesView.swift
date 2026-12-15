// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// iOS Four-Layer Flexible Rules & Per-Node Policy screen (`rules.list` / `rules.set` / `rules.test`).
/// Supports all 6 condition types (including `api_endpoint` and `process_and_target`),
/// per-node `allow_only` whitelist and `direct_bypass` exceptions, and 4-layer `matched_layer` attribution.
public struct FlxIosRulesView: View {
    @ObservedObject private var viewModel: FlxIosViewModel
    private let palette: FlxIosPalette

    @State private var probeTarget = "https://gemini.google.com/app"
    @State private var probeApp = "Safari"
    @State private var newRuleType: FlxRuleConditionType = .apiEndpoint
    @State private var newRuleValue = "api.example.com"
    @State private var newRuleOutbound = "auto:fastest"

    public init(viewModel: FlxIosViewModel, palette: FlxIosPalette) {
        self.viewModel = viewModel
        self.palette = palette
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                ruleTesterCard
                addRuleCard
                rulesListCard
                nodePoliciesCard
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.vertical, 16)
        }
        .background(palette.bgCanvas.color)
    }

    private var ruleTesterCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Four-Layer Rule Tester (rules.test)")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            TextField("Target URL, host, or IP", text: $probeTarget)
                .font(.system(size: FlxMobileMetrics.minInputFontPt))
                .padding(10)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            TextField("App / Process (optional)", text: $probeApp)
                .font(.system(size: FlxMobileMetrics.minInputFontPt))
                .padding(10)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            Button("Test Route Attribution") {
                _ = viewModel.evaluateRuleLocally(target: probeTarget, app: probeApp)
            }
            .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
            .background(palette.accent.color)
            .foregroundColor(palette.accentContrast.color)
            .clipShape(RoundedRectangle(cornerRadius: 10))

            if let res = viewModel.lastRuleTest {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Layer: \(res.matchedLayer.rawValue)")
                        .font(.system(size: 13, weight: .semibold, design: .monospaced))
                        .foregroundColor(palette.accent.color)
                    Text("Outbound: \(res.resolvedOutbound) (\(res.canonicalHost))")
                        .font(.system(size: 13, design: .monospaced))
                        .foregroundColor(palette.textSecondary.color)
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var addRuleCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Add Flexible Rule (rules.set)")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            Picker("Condition", selection: $newRuleType) {
                ForEach(FlxRuleConditionType.allCases) { kind in
                    Text(kind.rawValue).tag(kind)
                }
            }
            TextField("Target host / endpoint / CIDR / service", text: $newRuleValue)
                .font(.system(size: FlxMobileMetrics.minInputFontPt))
                .padding(10)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            Button("Save Rule") {
                let cond = FlxRuleCondition(
                    type: newRuleType,
                    value: newRuleValue,
                    host: newRuleType == .apiEndpoint ? newRuleValue : nil,
                    process: newRuleType == .processAndTarget ? probeApp : nil,
                    targetHost: newRuleType == .processAndTarget ? newRuleValue : nil
                )
                let rule = FlxUserRule(id: "rule-\(viewModel.rules.count + 1)", condition: cond, outbound: newRuleOutbound)
                viewModel.rules.append(rule)
            }
            .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
            .background(palette.bgRaised.color)
            .foregroundColor(palette.textPrimary.color)
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
    }

    private var rulesListCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Active User Rules (\(viewModel.rules.count))")
                .font(.system(size: 15, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            ForEach(viewModel.rules) { rule in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(rule.condition.type.rawValue): \(rule.condition.value)")
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(palette.textPrimary.color)
                        Text("Action -> \(rule.outbound)")
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundColor(palette.textSecondary.color)
                    }
                    Spacer()
                }
                .padding(10)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var nodePoliciesCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Per-Node Exclusive Policies (allow_only / direct_bypass)")
                .font(.system(size: 15, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            if viewModel.nodePolicies.isEmpty {
                Text("Configure allow_only whitelist or direct_bypass exceptions per node from the Nodes tab.")
                    .font(.system(size: 13))
                    .foregroundColor(palette.textSecondary.color)
            } else {
                ForEach(Array(viewModel.nodePolicies.values)) { pol in
                    VStack(alignment: .leading, spacing: 4) {
                        Text("\(pol.nodeName) · \(pol.modeOverride.rawValue)")
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(palette.textPrimary.color)
                        Text("allow_only: \(pol.allowOnly.count)  |  direct_bypass: \(pol.directBypass.count)")
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundColor(palette.textSecondary.color)
                    }
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(palette.bgSubtle.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }
            }
        }
    }
}
#endif
