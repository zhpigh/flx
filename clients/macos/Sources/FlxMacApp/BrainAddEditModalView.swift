// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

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
    private static func brainModalShell(
        titleKey: String, width: CGFloat, maxBodyHeight: CGFloat,
        topExtra: AnyView? = nil, body: AnyView,
        loc: GlobalLocaleStore, p: FlxCraftPalette,
        onCancel: @escaping () -> Void, onSave: @escaping () -> Void
    ) -> AnyView {
        var rows: [AnyView] = [
            _bh(8, [
                p.u(loc, titleKey, _fs(30, 2, 21)).flxTrack(-0.2),
                flxSpacer(),
                _flxPlainBtn(p.ic("xmark", _fs(24, 1, 22)).flxFrame(width: 28, height: 28), action: onCancel)
            ])
        ]
        if let topExtra { rows.append(topExtra) }
        rows.append(flxScroll(.vertical, indicators: false, body).flxFlexFrame(maxHeight: maxBodyHeight))
        rows.append(_bh(8, [
            flxSpacer(),
            CraftBorderedButton(title: loc.ui(_Uk.add_cancel), height: 28, horizontalPadding: 14, palette: p, action: onCancel),
            CraftPrimaryButton(title: loc.ui(_Uk.brain_action_save), height: 28, horizontalPadding: 14, fontSize: 12, palette: p, action: onSave)
        ]))
        let card = _bv(12, rows).flxPad(16).flxFrame(width: width).craftElevatedCard(palette: p, cornerRadius: 16)
        return flxModalBackdrop(card, isDark: p.isDark, onDismiss: onCancel)
    }

    @inline(never)
    static func addModelModalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        let catIdx = min(1, max(0, st.addModalCategory))
        let close = {
            viewModel.brainState.addModelExpanded = false
            viewModel.brainState.cloudKeyInput = ""
            viewModel.brainState.notifyChange()
        }
        let seg = flxSegmented(
            labels: [localeStore.ui(_Uk.brain_tabs_cloud), localeStore.ui(_Uk.brain_tabs_external)],
            selected: catIdx, palette: palette, equalWidth: true
        ) {
            viewModel.brainState.addModalCategory = $0
            viewModel.brainState.cloudNotice = nil
            viewModel.brainState.notifyChange()
        }
        let bodyContent = catIdx == 0
            ? addCloudFormBody(vm: viewModel, loc: localeStore, p: palette)
            : addExternalFormBody(vm: viewModel, loc: localeStore, p: palette)
        return brainModalShell(
            titleKey: "brain.add_modal_title", width: 492, maxBodyHeight: 286,
            topExtra: seg, body: bodyContent, loc: localeStore, p: palette, onCancel: close
        ) { saveAddModal(catIdx: catIdx, vm: viewModel, loc: localeStore) }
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
                    p.t(pr.1, _fs(23, 1, 21, 1)),
                    flxSpacer(0)
                ]).flxPad(7, 6).flxFillWLead().craftBoxSurface(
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
            p.ic("globe", _fs(24, 0, 22)),
            p.t("+ \(loc.ui(_Uk.brain_cloud_custom))", _fs(23, 1, 21)), flxSpacer()
        ]).flxPad(10, 6).craftBoxSurface(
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
            flxVC(6, gridRows),
            customRow,
            brainInputField(loc.ui(_Uk.brain_cloud_address_label) + " (https://...)", text: brainBind(vm, \.cloudBaseUrlInput), mono: true, height: 28, palette: p),
            _bh(8, [
                brainInputField(loc.ui(_Uk.brain_cloud_key_placeholder), text: brainBind(vm, \.cloudKeyInput), secure: true, height: 28, palette: p),
                p.bt(loc.ui(st.isFetchingModels ? "brain.action.probing" : "brain.cloud.test_fetch"), nil, _bf(28, 10, 24, false, st.isFetchingModels)) {
                        _ = await vm.fetchCloudModelsPreview(
                            provider: st.activeCloudProvider,
                            baseUrl: st.cloudBaseUrlInput,
                            apiKey: st.cloudKeyInput
                        )
                    }
            ])
        ]
        if let note = st.cloudNotice, !note.isEmpty {
            parts.append(p.t(note, _fs(22, 0, 22, 2)))
        }
        if !st.addFetchedModels.isEmpty {
            let menuItems = st.addFetchedModels.map { m in
                BrainMenuEntry(m.displayName) { vm.brainState.addSelectedModelId = m.id; vm.brainState.notifyChange() }
            }
            let title = st.addSelectedModelId.isEmpty ? loc.ui(_Uk.brain_action_select_model) : st.addSelectedModelId
            parts.append(brainDropdownMenu(title: title, items: menuItems, height: 28, fullWidth: true, palette: p))
        }
        parts.append(brainInputField(loc.ui(_Uk.brain_action_manual_model_placeholder), text: brainBind(vm, \.addManualModelInput), mono: true, height: 28, palette: p))
        parts.append(_bh(8, [
            p.u(loc, _Uk.brain_action_set_primary_toggle, _fs(23, 1, 22)),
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
                p.t(pair.1, _fs(23, 1, 21)).flxPadH(10).flxFrame(height: 26)
                    .craftBoxSurface(fill: sel ? p.tileSelectedFill : p.cardSecondary, border: sel ? p.tileSelectedBorder : p.hairline, radius: 7)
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
            brainInputField(loc.ui(_Uk.brain_external_name_placeholder), text: brainBind(vm, \.newExternalNameInput), height: 28, palette: p),
            flxSegmented(
                labels: [loc.ui(_Uk.brain_guardrail_qa_only), loc.ui(_Uk.brain_guardrail_confirm_local), loc.ui(_Uk.brain_guardrail_auto_allowed)],
                selected: gIdx, palette: p, equalWidth: true
            ) { vm.brainState.newExternalGuardrail = BrainExternalGuardrail.all[$0]; vm.brainState.notifyChange() },
            p.t(loc.ui("brain.guardrail.\(gKey).desc"), _fs(22, 0, 22, 2))
        ])
    }

    @inline(never)
    private static func saveAddModal(catIdx: Int, vm: AppViewModel, loc: GlobalLocaleStore) {
        let st = vm.brainState
        if catIdx == 0 {
            let presetName = cloudPresets(loc: loc).first(where: { $0.0 == st.activeCloudProvider })?.1 ?? loc.ui(_Uk.brain_cloud_custom)
            let chosenModel = _flxTrim(st.addManualModelInput).isEmpty
                ? st.addSelectedModelId : st.addManualModelInput
            _ = vm.saveAddedCloudEndpoint(
                provider: st.activeCloudProvider,
                displayName: st.addDisplayNameInput.isEmpty ? presetName : st.addDisplayNameInput,
                baseUrl: st.cloudBaseUrlInput, apiKey: st.cloudKeyInput,
                selectedModelId: chosenModel, fetchedModels: st.addFetchedModels, setAsPrimary: st.addSetAsPrimary
            )
        } else {
            _ = vm.addExternalBrainAssistant(
                name: st.newExternalNameInput.isEmpty ? st.newExternalProviderInput.capitalized : st.newExternalNameInput,
                provider: st.newExternalProviderInput, guardrail: st.newExternalGuardrail
            )
        }
    }

    // MARK: - Edit Existing Endpoint Modal

    @inline(never)
    static func editEndpointModalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        guard let eid = st.editingEndpointId,
              let ep = st.config.endpoints.first(where: { $0.id == eid }) else { return AnyView(EmptyView()) }
        let p = palette
        var fields: [AnyView] = [
            brainInputField(localeStore.ui(_Uk.brain_action_display_name_placeholder), text: brainBind(viewModel, \.editDisplayNameInput), height: 28, palette: p)
        ]
        if ep.effectiveKind == .cloudApi {
            fields.append(brainInputField(localeStore.ui(_Uk.brain_cloud_address_label), text: brainBind(viewModel, \.editBaseUrlInput), mono: true, height: 28, palette: p))
            fields.append(brainInputField(localeStore.ui(_Uk.brain_cloud_new_key_optional), text: brainBind(viewModel, \.editApiKeyInput), secure: true, height: 28, palette: p))
        }
        if ep.effectiveKind != .externalAgent {
            fields.append(brainInputField(localeStore.ui(_Uk.brain_action_manual_model_placeholder), text: brainBind(viewModel, \.editModelIdInput), mono: true, height: 28, palette: p))
        }
        if ep.effectiveKind == .cloudApi {
            let rIdx = st.editRoute == .direct ? 1 : (st.editRoute == .viaFlx ? 2 : 0)
            fields.append(flxSegmented(
                labels: [localeStore.ui(_Uk.brain_route_auto), localeStore.ui(_Uk.brain_route_direct), localeStore.ui(_Uk.brain_route_via_flx)],
                selected: rIdx, palette: p, equalWidth: true
            ) { viewModel.brainState.editRoute = BrainNetworkRoute.all[$0]; viewModel.brainState.notifyChange() })
        } else if ep.effectiveKind == .externalAgent {
            let gIdx = st.editGuardrail == .localConfirmRequired ? 1 : (st.editGuardrail == .authorizedAuto ? 2 : 0)
            fields.append(flxSegmented(
                labels: [localeStore.ui(_Uk.brain_guardrail_qa_only), localeStore.ui(_Uk.brain_guardrail_confirm_local), localeStore.ui(_Uk.brain_guardrail_auto_allowed)],
                selected: gIdx, palette: p, equalWidth: true
            ) { viewModel.brainState.editGuardrail = BrainExternalGuardrail.all[$0]; viewModel.brainState.notifyChange() })
        }
        fields.append(_bh(8, [
            p.u(localeStore, st.editEnabled ? "brain.action.enable" : "brain.action.disable", _fs(24, 1, 21)),
            flxSpacer(),
            CraftToggleSwitch(isOn: st.editEnabled, activeColor: p.accent, palette: p, compact: true) {
                viewModel.brainState.editEnabled = $0; viewModel.brainState.notifyChange()
            }
        ]))
        if let note = st.cloudNotice, !note.isEmpty {
            fields.append(p.t(note, _fs(22, 0, 29, 2)))
        }

        return brainModalShell(
            titleKey: "brain.cloud.edit_title", width: 460, maxBodyHeight: 280,
            body: _bv(8, fields), loc: localeStore, p: p,
            onCancel: { viewModel.cancelEditingBrainEndpoint() }
        ) {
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
    }
}
#endif
