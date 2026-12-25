// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Verified nearby LAN device returned by `mesh.nearby_discover`.
public struct FlxNearbyLanDevice: Codable, Equatable, Sendable, Identifiable {
    public let nodeId: String
    public let deviceName: String
    public let osType: String
    public let pubkeyHex: String
    public let pubkeyFingerprint: String
    public let sourceIp: String
    public let listenPort: UInt16
    public let trusted: Bool
    public let discoverySource: String
    public let sasCode: String
    public let lastSeenUnixMs: UInt64

    public var id: String { nodeId }

    public init(
        nodeId: String,
        deviceName: String,
        osType: String,
        pubkeyHex: String,
        pubkeyFingerprint: String,
        sourceIp: String,
        listenPort: UInt16 = 41642,
        trusted: Bool = false,
        discoverySource: String = "lan_multicast",
        sasCode: String = "482 917",
        lastSeenUnixMs: UInt64 = 0
    ) {
        self.nodeId = nodeId
        self.deviceName = deviceName
        self.osType = osType
        self.pubkeyHex = pubkeyHex
        self.pubkeyFingerprint = pubkeyFingerprint
        self.sourceIp = sourceIp
        self.listenPort = listenPort
        self.trusted = trusted
        self.discoverySource = discoverySource
        self.sasCode = sasCode
        self.lastSeenUnixMs = lastSeenUnixMs
    }
}

/// Deterministic 6-digit SAS code result from `mesh.sas_code`.
public struct FlxSasVerificationResult: Codable, Equatable, Sendable {
    public let sasCode: String
    public let localPubkeyFingerprint: String
    public let peerPubkeyFingerprint: String
    public let peerTrusted: Bool
    public let confirmationState: String

    public init(
        sasCode: String,
        localPubkeyFingerprint: String,
        peerPubkeyFingerprint: String,
        peerTrusted: Bool,
        confirmationState: String
    ) {
        self.sasCode = sasCode
        self.localPubkeyFingerprint = localPubkeyFingerprint
        self.peerPubkeyFingerprint = peerPubkeyFingerprint
        self.peerTrusted = peerTrusted
        self.confirmationState = confirmationState
    }
}

/// Input classifier matching `detectFlxPairInput()` in `flx-design.html` with `配对短码` copy.
public enum FlxIosPairInputKind: String, Equatable, Sendable {
    case pairLink = "pair_link"
    case pairCode = "pair_code"
    case subnetCidr = "subnet_cidr"
    case lanIp = "lan_ip"
    case generic = "generic"

    public var labelZh: String {
        switch self {
        case .pairLink: return "flx 配对链接"
        case .pairCode: return "配对短码"
        case .subnetCidr: return "局域网子网段"
        case .lanIp: return "局域网地址"
        case .generic: return "配对凭证"
        }
    }

    public var actionButtonZh: String {
        self == .subnetCidr ? "配置子网" : "连接"
    }
}

public enum FlxIosPairInputClassifier {
    public static func detect(_ raw: String) -> FlxIosPairInputKind? {
        let v = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !v.isEmpty else { return nil }
        let low = v.lowercased()
        if low.hasPrefix("flx://pair") { return .pairLink }
        let parts = v.uppercased().split(separator: "-", omittingEmptySubsequences: false)
        if parts.count == 3, parts[0] == "FLX", parts[1].count == 4, parts[2].count == 4,
           (parts[1] + parts[2]).allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) }) {
            return .pairCode
        }
        let cidr = v.split(separator: "/", omittingEmptySubsequences: false)
        if cidr.count == 2, let pfx = Int(cidr[1]), pfx >= 0, pfx <= 32, isIpv4(String(cidr[0])) {
            return .subnetCidr
        }
        let host = low.split(separator: ":").first.map(String.init) ?? low
        if isIpv4(host) || (host.hasSuffix(".local") && host.count > 6) {
            return .lanIp
        }
        return .generic
    }

    private static func isIpv4(_ s: String) -> Bool {
        let octets = s.split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4 else { return false }
        return octets.allSatisfy { seg in
            guard !seg.isEmpty, seg.count <= 3, let n = Int(seg), n >= 0, n <= 255 else { return false }
            return seg.allSatisfy(\.isNumber)
        }
    }
}

/// 5-category Connection Help catalog matching `flx-design.html`.
public enum FlxIosPairHelpCategory: String, CaseIterable, Identifiable, Sendable {
    case computer
    case phone
    case server
    case subnet
    case router

    public var id: String { rawValue }

    public var titleZh: String {
        switch self {
        case .computer: return "电脑（macOS / Windows / Linux / 鸿蒙 PC）"
        case .phone: return "手机与平板（iOS / Android / 鸿蒙）"
        case .server: return "Linux 服务器 / Docker（命令行一键入网）"
        case .subnet: return "免装 flx 访问内网设备（NAS / 打印机 / 摄像头）"
        case .router: return "路由器（OpenWrt / 软路由网关）"
        }
    }

    public static func cliCommand(pairLink: String) -> String {
        "curl -fsSL https://flx.dev/install.sh | sh && flx pair \"\(pairLink)\""
    }

    public static func dockerCommand(pairLink: String) -> String {
        "docker run -d --name flx --net=host --cap-add=NET_ADMIN ghcr.io/zhpigh/flx pair \"\(pairLink)\""
    }

    public static func routerCommand(pairLink: String) -> String {
        "\(cliCommand(pairLink: pairLink)) --advertise-lan"
    }
}

/// Cross-client mobile UI spec constants (strict 2.5-row nearby cap, dropdown overlay, 2-line hero, chevron, toast).
public enum FlxIosMobileUiSpec {
    public static let nearbyListMaxHeightPt: CGFloat = 116
    public static let dropdownFramePaddingPt: CGFloat = 5
    public static let dropdownSelectedRadiusPt: CGFloat = 6
    public static let dropdownScrimCoversStatusBar: Bool = false
    public static let dropdownScrimCoversNavBar: Bool = false
    public static let collapsedChevronSymbol: String = "chevron.right"
    public static let expandedChevronSymbol: String = "chevron.down"
    public static let toastSingleLineRadiusPt: CGFloat = 999
    public static let toastMultiLineRadiusPt: CGFloat = 14
    public static let proxyOffSecondLineZh: String = "当前不经过 flx 代理，全部流量直接连接"

    public static func proxySecondLine(connected: Bool, downText: String, upText: String) -> String {
        connected ? "↓ \(downText) · ↑ \(upText)" : proxyOffSecondLineZh
    }

    public static func chevronSymbol(isExpanded: Bool) -> String {
        isExpanded ? expandedChevronSymbol : collapsedChevronSymbol
    }
}
