// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Centered modals (`+ Add Model` & `Edit Model Settings`) for `FlxBrainSettingsUI`.
/// Strictly bounded height with internal ScrollView so header & Save/Cancel footer never clip in 760×520 Settings window.
extension FlxBrainSettingsUI {
    @inline(never)
    static func modalOverlays(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        if viewModel.brainState.editingEndpointId != nil {
            return editEndpointModalOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette)
        }
        if viewModel.brainState.addModelExpanded {
            return addModelModalOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette)
        }
        return AnyView(EmptyView())
    }

    @inline(never)
    static func addModelModalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        let p = palette
        let catIdx = min(1, max(0, st.addModalCategory))
        let bodyContent = catIdx == 0
            ? addCloudFormBody(vm: viewModel, loc: localeStore, p: p)
            : addExternalFormBody(vm: viewModel, loc: localeStore, p: p)

        let card = _bv(12, [
            _bh(8, [
                flxText(localeStore.ui("brain.add_modal_title"), 15, .semibold, p.textPrimary).flxTrack(-0.2),
                flxSpacer(),
                _flxPlainBtn(flxIcon("xmark", 12, .medium, p.textSecondary).flxFrame(width: 28, height: 28)) {
                    viewModel.brainState.addModelExpanded = false
                    viewModel.brainState.cloudKeyInput = ""
                    viewModel.brainState.notifyChange()
                }
            ]),
            flxSegmented(
                labels: [localeStore.ui("brain.tabs.cloud"), localeStore.ui("brain.tabs.external")],
                selected: catIdx, palette: p, equalWidth: true
            ) {
                viewModel.brainState.addModalCategory = $0
                viewModel.brainState.cloudNotice = nil
                viewModel.brainState.notifyChange()
            },
            flxScroll(.vertical, indicators: false, bodyContent).flxFlexFrame(maxHeight: 286),
            addModalFooter(catIdx: catIdx, vm: viewModel, loc: localeStore, p: p)
        ])
        .flxPad(16).flxFrame(width: 492)
        .craftElevatedCard(palette: p, cornerRadius: 16)

        return flxZList(alignment: .center, [
            Color.black.opacity(p.isDark ? 0.38 : 0.12)
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                .onTapGesture {
                    viewModel.brainState.addModelExpanded = false
                    viewModel.brainState.cloudKeyInput = ""
                    viewModel.brainState.notifyChange()
                }.flxAny(),
            card
        ])
    }

    @inline(never)
    private static func addCloudFormBody(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let presets = cloudPresets(loc: loc)
        var gridRows: [AnyView] = []
        for start in [0, 3] {
            var cells: [AnyView] = []
            for idx in start..<(start + 3) {
                let pr = presets[idx]
                let selected = st.activeCloudProvider == pr.0
                cells.append(_flxPlainBtn(_bh(6, [
                    brainBrandBadge(pr.2, fallbackSymbol: "globe", boxSize: 22, iconSize: 14, palette: p),
                    flxText(pr.1, 11.5, .medium, p.textPrimary).flxLineLimit(1),
                    flxSpacer(0)
                ]).flxPad(flxEdge(7, 6)).flxFlexFrame(maxWidth: .infinity, alignment: .leading).craftBoxSurface(
                    fill: selected ? p.tileSelectedFill : p.cardSecondary,
                    border: selected ? p.tileSelectedBorder : p.hairline,
                    radius: 7, lineWidth: 0.5
                )) {
                    vm.brainState.activeCloudProvider = pr.0
                    vm.brainState.cloudBaseUrlInput = SovereignBrainConfig.defaultCloudEndpointUrl(for: pr.0) ?? ""
                    vm.brainState.addFetchedModels = []
                    vm.brainState.addSelectedModelId = ""
                    vm.brainState.cloudNotice = nil
                    vm.brainState.notifyChange()
                })
            }
            gridRows.append(_bh(6, cells))
        }
        let customSelected = st.activeCloudProvider == "custom_openai"
        let customRow = _flxPlainBtn(_bh(6, [
            flxIcon("globe", 12, .regular, p.textSecondary),
            flxText("+ \(loc.ui("brain.cloud.custom"))", 11.5, .medium, p.textPrimary), flxSpacer()
        ]).flxPad(flxEdge(10, 6)).craftBoxSurface(
            fill: customSelected ? p.tileSelectedFill : p.cardSecondary,
            border: customSelected ? p.tileSelectedBorder : p.hairline,
            radius: 7, lineWidth: 0.5
        )) {
            vm.brainState.activeCloudProvider = "custom_openai"
            vm.brainState.cloudBaseUrlInput = ""
            vm.brainState.addFetchedModels = []
            vm.brainState.addSelectedModelId = ""
            vm.brainState.cloudNotice = nil
            vm.brainState.notifyChange()
        }

        var parts: [AnyView] = [
            flxVList(spacing: 6, gridRows),
            customRow,
            brainInputField(loc.ui("brain.cloud.address_label") + " (https://...)", text: brainBind(vm, \.cloudBaseUrlInput), mono: true, height: 28, palette: p),
            _bh(8, [
                brainInputField(loc.ui("brain.cloud.key_placeholder"), text: brainBind(vm, \.cloudKeyInput), secure: true, height: 28, palette: p),
                CraftBorderedButton(
                    title: loc.ui(st.isFetchingModels ? "brain.action.probing" : "brain.cloud.test_fetch"),
                    height: 28, horizontalPadding: 10, palette: p, disabled: st.isFetchingModels
                ) {
                    flxTask {
                        _ = await vm.fetchCloudModelsPreview(
                            provider: st.activeCloudProvider,
                            baseUrl: st.cloudBaseUrlInput,
                            apiKey: st.cloudKeyInput
                        )
                    }
                }
            ])
        ]
        if let note = st.cloudNotice, !note.isEmpty {
            parts.append(flxText(note, 11, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true))
        }
        if !st.addFetchedModels.isEmpty {
            let modelMenu = AnyView(
                Menu {
                    ForEach(st.addFetchedModels, id: \.id) { m in
                        Button(m.displayName) { vm.brainState.addSelectedModelId = m.id; vm.brainState.notifyChange() }
                    }
                } label: {
                    _bh(6, [
                        flxText(st.addSelectedModelId.isEmpty ? loc.ui("brain.action.select_model") : st.addSelectedModelId, 11.5, .medium, p.textPrimary).flxLineLimit(1),
                        flxSpacer(4),
                        flxIcon("chevron.up.chevron.down", 9, .medium, p.textSecondary)
                    ]).flxPad(.horizontal, 9).flxFrame(height: 28)
                        .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden)
            )
            parts.append(modelMenu)
        }
        parts.append(brainInputField(loc.ui("brain.action.manual_model_placeholder"), text: brainBind(vm, \.addManualModelInput), mono: true, height: 28, palette: p))
        parts.append(_bh(8, [
            flxText(loc.ui("brain.action.set_primary_toggle"), 11.5, .medium, p.textSecondary),
            flxSpacer(),
            CraftToggleSwitch(isOn: st.addSetAsPrimary, activeColor: p.accent, palette: p, compact: true) {
                vm.brainState.addSetAsPrimary = $0; vm.brainState.notifyChange()
            }
        ]))
        return _bv(8, parts)
    }

    @inline(never)
    private static func addExternalFormBody(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let quickBots = [("orca", "Orca"), ("openclaw", "OpenClaw"), ("mcp", "MCP"), ("a2a", "A2A")]
        let chips = quickBots.map { pair in
            let sel = st.newExternalProviderInput == pair.0
            return _flxPlainBtn(
                flxText(pair.1, 11.5, .medium, p.textPrimary).flxPad(.horizontal, 10).flxFrame(height: 26)
                    .craftBoxSurface(fill: sel ? p.tileSelectedFill : p.cardSecondary, border: sel ? p.tileSelectedBorder : p.hairline, radius: 7, lineWidth: 0.5)
            ) {
                vm.brainState.newExternalProviderInput = pair.0
                if vm.brainState.newExternalNameInput.isEmpty || quickBots.contains(where: { $0.1 == vm.brainState.newExternalNameInput }) {
                    vm.brainState.newExternalNameInput = pair.1
                }
                vm.brainState.notifyChange()
            }
        }
        let gIdx = st.newExternalGuardrail == .localConfirmRequired ? 1 : (st.newExternalGuardrail == .authorizedAuto ? 2 : 0)
        let gKey = gIdx == 1 ? "confirm_local" : (gIdx == 2 ? "auto_allowed" : "qa_only")
        return _bv(10, [
            _bh(6, chips),
            brainInputField(loc.ui("brain.external.name_placeholder"), text: brainBind(vm, \.newExternalNameInput), height: 28, palette: p),
            flxSegmented(
                labels: [loc.ui("brain.guardrail.qa_only"), loc.ui("brain.guardrail.confirm_local"), loc.ui("brain.guardrail.auto_allowed")],
                selected: gIdx, palette: p, equalWidth: true
            ) { vm.brainState.newExternalGuardrail = BrainExternalGuardrail.all[$0]; vm.brainState.notifyChange() },
            flxText(loc.ui("brain.guardrail.\(gKey).desc"), 11, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
        ])
    }

    @inline(never)
    private static func addModalFooter(catIdx: Int, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        return _bh(8, [
            flxSpacer(),
            CraftBorderedButton(title: loc.ui("add.cancel"), height: 28, horizontalPadding: 14, palette: p) {
                vm.brainState.addModelExpanded = false; vm.brainState.cloudKeyInput = ""; vm.brainState.notifyChange()
            },
            CraftPrimaryButton(title: loc.ui("brain.action.save"), height: 28, horizontalPadding: 14, fontSize: 12, palette: p) {
                if catIdx == 0 {
                    let presetName = cloudPresets(loc: loc).first(where: { $0.0 == st.activeCloudProvider })?.1 ?? loc.ui("brain.cloud.custom")
                    let chosenModel = st.addManualModelInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        ? st.addSelectedModelId : st.addManualModelInput
                    _ = vm.saveAddedCloudEndpoint(
                        provider: st.activeCloudProvider,
                        displayName: st.addDisplayNameInput.isEmpty ? presetName : st.addDisplayNameInput,
                        baseUrl: st.cloudBaseUrlInput,
                        apiKey: st.cloudKeyInput,
                        selectedModelId: chosenModel,
                        fetchedModels: st.addFetchedModels,
                        setAsPrimary: st.addSetAsPrimary
                    )
                } else {
                    _ = vm.addExternalBrainAssistant(
                        name: st.newExternalNameInput.isEmpty ? st.newExternalProviderInput.capitalized : st.newExternalNameInput,
                        provider: st.newExternalProviderInput,
                        guardrail: st.newExternalGuardrail
                    )
                }
            }
        ])
    }

    // MARK: - Edit Existing Endpoint Modal

    @inline(never)
    static func editEndpointModalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        guard let eid = st.editingEndpointId,
              let ep = st.config.endpoints.first(where: { $0.id == eid }) else { return AnyView(EmptyView()) }
        let p = palette
        var fields: [AnyView] = [
            brainInputField(localeStore.ui("brain.action.display_name_placeholder"), text: brainBind(viewModel, \.editDisplayNameInput), height: 28, palette: p)
        ]
        if ep.effectiveKind == .cloudApi {
            fields.append(brainInputField(localeStore.ui("brain.cloud.address_label"), text: brainBind(viewModel, \.editBaseUrlInput), mono: true, height: 28, palette: p))
            fields.append(brainInputField(localeStore.ui("brain.cloud.new_key_optional"), text: brainBind(viewModel, \.editApiKeyInput), secure: true, height: 28, palette: p))
        }
        if ep.effectiveKind != .externalAgent {
            fields.append(brainInputField(localeStore.ui("brain.action.manual_model_placeholder"), text: brainBind(viewModel, \.editModelIdInput), mono: true, height: 28, palette: p))
        }
        if ep.effectiveKind == .cloudApi {
            let rIdx = st.editRoute == .direct ? 1 : (st.editRoute == .viaFlx ? 2 : 0)
            fields.append(flxSegmented(
                labels: [localeStore.ui("brain.route.auto"), localeStore.ui("brain.route.direct"), localeStore.ui("brain.route.via_flx")],
                selected: rIdx, palette: p, equalWidth: true
            ) { viewModel.brainState.editRoute = BrainNetworkRoute.all[$0]; viewModel.brainState.notifyChange() })
        } else if ep.effectiveKind == .externalAgent {
            let gIdx = st.editGuardrail == .localConfirmRequired ? 1 : (st.editGuardrail == .authorizedAuto ? 2 : 0)
            fields.append(flxSegmented(
                labels: [localeStore.ui("brain.guardrail.qa_only"), localeStore.ui("brain.guardrail.confirm_local"), localeStore.ui("brain.guardrail.auto_allowed")],
                selected: gIdx, palette: p, equalWidth: true
            ) { viewModel.brainState.editGuardrail = BrainExternalGuardrail.all[$0]; viewModel.brainState.notifyChange() })
        }
        fields.append(_bh(8, [
            flxText(localeStore.ui(st.editEnabled ? "brain.action.enable" : "brain.action.disable"), 12, .medium, p.textPrimary),
            flxSpacer(),
            CraftToggleSwitch(isOn: st.editEnabled, activeColor: p.accent, palette: p, compact: true) {
                viewModel.brainState.editEnabled = $0; viewModel.brainState.notifyChange()
            }
        ]))
        if let note = st.cloudNotice, !note.isEmpty {
            fields.append(flxText(note, 11, .regular, p.statusAmber).flxFixed(horizontal: false, vertical: true))
        }

        let card = _bv(12, [
            _bh(8, [
                flxText(localeStore.ui("brain.cloud.edit_title"), 15, .semibold, p.textPrimary),
                flxSpacer(),
                _flxPlainBtn(flxIcon("xmark", 12, .medium, p.textSecondary).flxFrame(width: 28, height: 28)) {
                    viewModel.cancelEditingBrainEndpoint()
                }
            ]),
            flxScroll(.vertical, indicators: false, _bv(8, fields)).flxFlexFrame(maxHeight: 280),
            _bh(8, [
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("add.cancel"), height: 28, horizontalPadding: 14, palette: p) {
                    viewModel.cancelEditingBrainEndpoint()
                },
                CraftPrimaryButton(title: localeStore.ui("brain.action.save"), height: 28, horizontalPadding: 14, fontSize: 12, palette: p) {
                    _ = viewModel.saveEditedBrainEndpoint(
                        endpointId: ep.id,
                        displayName: st.editDisplayNameInput,
                        baseUrl: ep.effectiveKind == .cloudApi ? st.editBaseUrlInput : nil,
                        selectedModelId: ep.effectiveKind != .externalAgent ? st.editModelIdInput : nil,
                        newApiKey: ep.effectiveKind == .cloudApi ? st.editApiKeyInput : nil,
                        networkRoute: ep.effectiveKind == .cloudApi ? st.editRoute : nil,
                        externalGuardrail: ep.effectiveKind == .externalAgent ? st.editGuardrail : nil,
                        enabled: st.editEnabled
                    )
                }
            ])
        ]).flxPad(16).flxFrame(width: 460).craftElevatedCard(palette: p, cornerRadius: 16)

        return flxZList(alignment: .center, [
            Color.black.opacity(p.isDark ? 0.38 : 0.12)
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                .onTapGesture { viewModel.cancelEditingBrainEndpoint() }.flxAny(),
            card
        ])
    }
}
