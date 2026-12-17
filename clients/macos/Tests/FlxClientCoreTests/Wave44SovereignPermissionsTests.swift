// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import XCTest
@testable import FlxClientCore

private final class MutablePermissionProbe: @unchecked Sendable {
    private let lock = NSLock()
    private var map: [FlxPermissionKind: FlxPermissionStatus]
    private(set) var probeCount: Int = 0

    init(_ initial: [FlxPermissionKind: FlxPermissionStatus] = [:]) {
        self.map = initial
    }

    func set(_ kind: FlxPermissionKind, _ status: FlxPermissionStatus) {
        lock.lock()
        map[kind] = status
        lock.unlock()
    }

    func probe(_ kind: FlxPermissionKind) -> FlxPermissionStatus {
        lock.lock()
        probeCount += 1
        let value = map[kind] ?? .optional
        lock.unlock()
        return value
    }
}

private final class SpyLaunchManager: LaunchAtLoginManaging, @unchecked Sendable {
    private let lock = NSLock()
    private var state: LaunchAtLoginState
    private var nextStateOnEnable: LaunchAtLoginState
    private(set) var setEnabledCalls: [Bool] = []

    init(initial: LaunchAtLoginState = .disabled, nextStateOnEnable: LaunchAtLoginState = .enabled) {
        self.state = initial
        self.nextStateOnEnable = nextStateOnEnable
    }

    func currentState() -> LaunchAtLoginState {
        lock.lock()
        defer { lock.unlock() }
        return state
    }

    func setEnabled(_ enabled: Bool) throws {
        lock.lock()
        setEnabledCalls.append(enabled)
        state = enabled ? nextStateOnEnable : .disabled
        lock.unlock()
    }
}

private actor CountingNoopTransport: FlxRpcTransport {
    private(set) var sysProxyCalls: Int = 0

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        if method == "sysproxy.apply" {
            sysProxyCalls += 1
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: "sysproxy", retryable: false,
                facts: .object(["sysproxy_enabled": .bool(true)]),
                activeLocale: locale ?? "en", direction: .ltr, messageKey: "ok", params: [:],
                message: "ok", nextAction: nil, diagnostic: nil
            )
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false,
            facts: .object([:]), activeLocale: locale ?? "en", direction: .ltr,
            messageKey: "ok", params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave44SovereignPermissionsTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave44.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    @MainActor
    func testColdLaunchZeroPromptsAndReadOnlyPreflight() throws {
        let defaults = makeIsolatedDefaults()
        let loginSpy = SpyLaunchManager(initial: .disabled)
        let openedLock = NSLock()
        var openedURLs: [URL] = []
        let initProbe = MutablePermissionProbe([.networkTakeover: .notEnabled])
        let center = FlxPermissionCenter(
            probe: { initProbe.probe($0) },
            defaults: defaults,
            openURL: { url in
                openedLock.lock()
                openedURLs.append(url)
                openedLock.unlock()
                return true
            }
        )
        let vm = AppViewModel(
            transport: CountingNoopTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults,
            launchAtLoginManager: loginSpy,
            permissionCenter: center
        )

        let nc = NotificationCenter()
        vm.startPermissionCenter(notificationCenter: nc)
        defer { vm.stopPermissionCenter() }

        XCTAssertNil(center.activePrePrompt, "Cold start must never display any Pre-Prompt")
        XCTAssertTrue(openedURLs.isEmpty, "Cold start must never open System Settings")
        XCTAssertTrue(loginSpy.setEnabledCalls.isEmpty, "Cold start must never call SMAppService register/unregister")
        XCTAssertEqual(center.hotMountCount, 0, "Baseline preflight must not emit spurious hot-mount events")
        for kind in FlxPermissionKind.allCases {
            XCTAssertNotNil(center.status(for: kind))
        }
        XCTAssertTrue(center.isObservingActivation)

        // Verify FlxMacApp.swift cold-launch path has zero implicit TCC prompt APIs
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let appSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxMacApp.swift"), encoding: .utf8)
        for forbidden in ["AXIsProcessTrustedWithOptions", "addGlobalMonitorForEvents", "CGEventTapCreate", "SCShareableContent", "AVAudioEngine", "SMLoginItemSetEnabled", "requestAuthorization"] {
            XCTAssertFalse(appSrc.contains(forbidden), "Forbidden implicit TCC API '\(forbidden)' in FlxMacApp.swift")
        }
    }

    func testWave44SixLocaleParityZeroJargonAndZeroCompetitorNames() {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let w44Keys = UiCopyCatalogWave44.allEnglishKeys
        XCTAssertGreaterThanOrEqual(w44Keys.count, 25)

        var requiredKeys: Set<String> = [
            "perm.section_title", "perm.section_hint", "perm.recheck", "perm.open_settings",
            "perm.preprompt.confirm", "perm.preprompt.later", "perm.preprompt.optional_note"
        ]
        for kind in FlxPermissionKind.allCases {
            requiredKeys.insert(kind.titleKey)
            requiredKeys.insert(kind.descriptionKey)
            requiredKeys.insert(kind.privacyKey)
        }
        for status in [FlxPermissionStatus.enabled, .notEnabled, .optional] {
            requiredKeys.insert(status.labelKey)
        }
        XCTAssertTrue(requiredKeys.isSubset(of: w44Keys))

        let forbiddenTerms = [
            "tcc", "utun", "smappservice", "nepackettunnelprovider", "cgeventtap",
            "axisprocesstrusted", "avcapturedevice", "unusernotificationcenter",
            "nwbrowser", "句柄", "syscall", "clash", "mihomo", "shadowrocket", "surge", "sing-box", "v2ray"
        ]

        for locale in locales {
            for key in w44Keys {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: locale),
                    "Missing Wave 44 key '\(key)' in locale '\(locale)'"
                )
                let text = UiCopyCatalog.translate(key: key, chain: [locale])
                XCTAssertFalse(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                let lowered = text.lowercased()
                for bad in forbiddenTerms {
                    XCTAssertFalse(
                        lowered.contains(bad),
                        "Forbidden jargon/competitor '\(bad)' in \(locale)[\(key)] = '\(text)'"
                    )
                }
            }
        }
    }

    @MainActor
    func testPrePromptDismissExecutesZeroSystemCallsAndConfirmProceeds() async {
        let defaults = makeIsolatedDefaults()
        let loginSpy = SpyLaunchManager(initial: .disabled, nextStateOnEnable: .requiresApproval)
        let transport = CountingNoopTransport()
        let openedLock = NSLock()
        var openedURLs: [URL] = []
        let ppProbe = MutablePermissionProbe([.networkTakeover: .notEnabled, .launchAtLogin: .optional])
        let center = FlxPermissionCenter(
            probe: { ppProbe.probe($0) },
            defaults: defaults,
            openURL: { url in
                openedLock.lock()
                openedURLs.append(url)
                openedLock.unlock()
                return true
            }
        )
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults,
            launchAtLoginManager: loginSpy,
            permissionCenter: center
        )

        // 1. Trigger master switch ON -> shows Pre-Prompt first, zero RPC calls
        vm.requestMasterSwitchFromUI(true)
        XCTAssertEqual(center.activePrePrompt, .networkTakeover)
        let rpcBeforeDismiss = await transport.sysProxyCalls
        XCTAssertEqual(rpcBeforeDismiss, 0)

        // Dismiss "Not Now" -> zero RPC calls, zero Settings opens
        center.dismissPrePrompt()
        XCTAssertNil(center.activePrePrompt)
        XCTAssertTrue(center.wasDismissedThisSession(.networkTakeover))
        let rpcAfterDismiss = await transport.sysProxyCalls
        XCTAssertEqual(rpcAfterDismiss, 0)
        XCTAssertTrue(openedURLs.isEmpty)

        // 2. Trigger launch at login ON -> shows Pre-Prompt first, zero SMAppService register
        vm.requestLaunchAtLoginFromUI(true)
        XCTAssertEqual(center.activePrePrompt, .launchAtLogin)
        XCTAssertTrue(loginSpy.setEnabledCalls.isEmpty)

        // Dismiss -> still zero SMAppService register
        center.dismissPrePrompt()
        XCTAssertTrue(loginSpy.setEnabledCalls.isEmpty)
        XCTAssertTrue(openedURLs.isEmpty)

        // Trigger again & confirm -> executes register and opens Login Items when requiresApproval
        vm.requestLaunchAtLoginFromUI(true)
        XCTAssertEqual(center.activePrePrompt, .launchAtLogin)
        center.confirmPrePrompt()
        XCTAssertNil(center.activePrePrompt)
        XCTAssertTrue(center.isAcknowledged(.launchAtLogin))
        XCTAssertEqual(loginSpy.setEnabledCalls, [true])
        XCTAssertEqual(openedURLs.map(\.absoluteString), [FlxPermissionKind.launchAtLogin.primarySettingsDeepLink])
    }

    @MainActor
    func testDidBecomeActiveNotificationAutoRefreshesAndHotMounts() async {
        let defaults = makeIsolatedDefaults()
        let probe = MutablePermissionProbe([
            .networkTakeover: .notEnabled,
            .localNetworkMesh: .notEnabled,
            .launchAtLogin: .notEnabled,
            .notifications: .optional,
            .camera: .optional
        ])
        let center = FlxPermissionCenter(probe: { probe.probe($0) }, defaults: defaults, openURL: { _ in true })
        let nc = NotificationCenter()

        var hotMountedKinds: [FlxPermissionKind] = []
        var queuedRan = false
        center.onHotMount = { kind in hotMountedKinds.append(kind) }
        center.preflight()
        center.registerPendingHotMount(for: .localNetworkMesh) { queuedRan = true }
        center.startObservingActivation(center: nc)
        defer { center.stopObservingActivation() }

        XCTAssertEqual(center.status(for: .localNetworkMesh), .notEnabled)
        XCTAssertEqual(center.hotMountCount, 0)

        // Simulate user granting permissions in System Settings then switching back to flx
        probe.set(.localNetworkMesh, .enabled)
        probe.set(.launchAtLogin, .enabled)
        nc.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        try? await Task.sleep(nanoseconds: 50_000_000)

        XCTAssertEqual(center.status(for: .localNetworkMesh), .enabled)
        XCTAssertEqual(center.status(for: .launchAtLogin), .enabled)
        XCTAssertEqual(center.hotMountCount, 2)
        XCTAssertTrue(hotMountedKinds.contains(.localNetworkMesh))
        XCTAssertTrue(hotMountedKinds.contains(.launchAtLogin))
        XCTAssertTrue(queuedRan, "Pending hot-mount action must run automatically upon returning active")

        // Stopping observer prevents further callbacks
        center.stopObservingActivation()
        probe.set(.camera, .enabled)
        nc.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        try? await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertEqual(center.hotMountCount, 2)
    }

    @MainActor
    func testDeepLinkAllowlistValidationAndSafeFallback() {
        for kind in FlxPermissionKind.allCases {
            XCTAssertTrue(
                FlxPermissionDeepLink.isAllowed(kind.primarySettingsDeepLink),
                "Primary deep link for \(kind) must be allowlisted"
            )
            XCTAssertTrue(
                FlxPermissionDeepLink.isAllowed(kind.fallbackSettingsDeepLink),
                "Fallback deep link for \(kind) must be allowlisted"
            )
        }

        let rejected = [
            "",
            "file:///etc/passwd",
            "https://example.com",
            "javascript:alert(1)",
            "x-apple.systempreferences:com.evil.extension",
            "x-apple.systempreferences:../com.apple.preference.security?Privacy",
            "x-apple.systempreferences:com.apple.preference.security?Privacy#fragment",
            "x-apple.systempreferences:com.apple.preference.security?Privacy\nline2"
        ]
        for bad in rejected {
            XCTAssertFalse(FlxPermissionDeepLink.isAllowed(bad), "Must reject deep link: \(bad)")
            XCTAssertNil(FlxPermissionDeepLink.validatedURL(bad))
        }

        // Verify automatic safe fallback when primary modern extension URL fails to open
        let defaults = makeIsolatedDefaults()
        let lock = NSLock()
        var attempted: [String] = []
        let fallbackProbe = MutablePermissionProbe()
        let center = FlxPermissionCenter(
            probe: { fallbackProbe.probe($0) },
            defaults: defaults,
            openURL: { url in
                lock.lock()
                attempted.append(url.absoluteString)
                lock.unlock()
                return url.absoluteString == FlxPermissionKind.networkTakeover.fallbackSettingsDeepLink
            }
        )

        XCTAssertTrue(center.openSystemSettings(for: .networkTakeover))
        XCTAssertEqual(attempted, [
            FlxPermissionKind.networkTakeover.primarySettingsDeepLink,
            FlxPermissionKind.networkTakeover.fallbackSettingsDeepLink
        ])
        XCTAssertFalse(center.openValidatedDeepLink("file:///System/Applications/Calculator.app"))
    }
}
