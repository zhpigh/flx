// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
#if canImport(AppIntents)
import AppIntents
#endif

#if canImport(AppIntents)
/// Foreground AppIntent routing modes strictly aligned with Wave 18B pure 2-mode switch (`Rule | Global`).
@available(iOS 17.0, macOS 14.0, *)
public enum FlxRoutingModeAppEnum: String, AppEnum {
    case rule
    case global

    public static var typeDisplayRepresentation: TypeDisplayRepresentation = "Routing Mode"
    public static var caseDisplayRepresentations: [FlxRoutingModeAppEnum: DisplayRepresentation] = [
        .rule: "Rule",
        .global: "Global"
    ]
}

@available(iOS 17.0, macOS 14.0, *)
public struct ToggleFlxTunnelIntent: AppIntent {
    public static var title: LocalizedStringResource = "Toggle flx Tunnel"
    public static var description = IntentDescription("Start or stop the flx packet tunnel.")

    @Parameter(title: "Enabled")
    public var enabled: Bool

    public init() {
        self.enabled = true
    }

    public func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let config = FlxSharedTunnelConfig.load()
        config.save()
        return .result(value: enabled ? "tunnel.start.requested" : "tunnel.stop.requested")
    }
}

@available(iOS 17.0, macOS 14.0, *)
public struct SetFlxRoutingModeIntent: AppIntent {
    public static var title: LocalizedStringResource = "Switch flx Routing Mode"
    public static var description = IntentDescription("Switch foreground routing mode between Rule and Global.")

    @Parameter(title: "Mode")
    public var mode: FlxRoutingModeAppEnum

    public init() {
        self.mode = .rule
    }

    public func perform() async throws -> some IntentResult & ReturnsValue<String> {
        var config = FlxSharedTunnelConfig.load()
        config.routingMode = FlxRoutingMode.normalizeForeground(mode.rawValue)
        config.save()
        return .result(value: config.routingMode.rawValue)
    }
}

@available(iOS 17.0, macOS 14.0, *)
public struct HumanPreemptFlxIntent: AppIntent {
    public static var title: LocalizedStringResource = "Human Preempt AI Leases"
    public static var description = IntentDescription("Immediately revoke active AI agent route leases and restore human baseline.")

    public init() {}

    public func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let rpc = FlxIosRpcBuilder.requestJson(
            method: "human.preempt",
            params: ["actor_id": "ios-shortcuts", "reason": "app intent preempt"]
        )
        return .result(value: rpc)
    }
}

@available(iOS 17.0, macOS 14.0, *)
public struct FlxAppShortcuts: AppShortcutsProvider {
    public static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: ToggleFlxTunnelIntent(),
            phrases: ["Toggle \(.applicationName)"],
            shortTitle: "Toggle Tunnel",
            systemImageName: "network"
        )
        AppShortcut(
            intent: HumanPreemptFlxIntent(),
            phrases: ["Preempt AI leases in \(.applicationName)"],
            shortTitle: "Preempt AI Leases",
            systemImageName: "hand.raised"
        )
    }
}
#endif
