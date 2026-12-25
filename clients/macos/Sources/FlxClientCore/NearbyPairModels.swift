// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Verified LAN nearby device returned by `mesh.nearby_discover`.
public struct DiscoveredNearbyDevice {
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

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        nodeId = d.reqStr("node_id")
        deviceName = d.reqStr("device_name")
        osType = d.reqStr("os_type")
        pubkeyHex = d.reqStr("pubkey_hex")
        pubkeyFingerprint = d.reqStr("pubkey_fingerprint")
        sourceIp = d.reqStr("source_ip")
        listenPort = UInt16(clamping: d.reqInt("listen_port"))
        trusted = d.reqBool("trusted")
        discoverySource = d.optStr("discovery_source") ?? "lan_multicast"
        sasCode = d.optStr("sas_code") ?? "000 000"
        lastSeenUnixMs = d.optU64("last_seen_unix_ms") ?? 0
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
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
    #endif
}

/// Deterministic 6-digit SAS verification result returned by `mesh.sas_code`.
public struct MeshSasCodeResult {
    public let sasCode: String
    public let localPubkeyFingerprint: String
    public let peerPubkeyFingerprint: String
    public let peerTrusted: Bool
    public let confirmationState: String

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        sasCode = d.reqStr("sas_code")
        localPubkeyFingerprint = d.optStr("local_pubkey_fingerprint") ?? ""
        peerPubkeyFingerprint = d.optStr("peer_pubkey_fingerprint") ?? ""
        peerTrusted = d.optBool("peer_trusted") ?? false
        confirmationState = d.optStr("confirmation_state") ?? "awaiting_confirm"
        guard d.ok else { return nil }
    }
}

/// Input classification matching `detectFlxPairInput()` in `flx-design.html`.
public enum FlxPairInputKind: Int, Equatable, Sendable {
    case pairLink
    case pairCode
    case subnetCidr
    case lanIp
    case generic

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

public enum FlxPairInputClassifier {
    public static func detect(_ raw: String) -> FlxPairInputKind? {
        let v = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !v.isEmpty else { return nil }
        let low = v.lowercased()
        if low.hasPrefix("flx://pair") { return .pairLink }
        if isShortPairCode(v) { return .pairCode }
        if isIpv4Cidr(v) { return .subnetCidr }
        if isLanAddress(low) { return .lanIp }
        return .generic
    }

    private static func isShortPairCode(_ s: String) -> Bool {
        let up = s.uppercased()
        let parts = up.split(separator: "-", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "FLX", parts[1].count == 4, parts[2].count == 4 else {
            return false
        }
        return (parts[1] + parts[2]).allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) }
    }

    private static func isIpv4Cidr(_ s: String) -> Bool {
        let parts = s.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2,
              let prefix = Int(parts[1]), prefix >= 0 && prefix <= 32 else { return false }
        return isIpv4(String(parts[0]))
    }

    private static func isLanAddress(_ low: String) -> Bool {
        let hostPart: String
        if let colonIdx = low.lastIndex(of: ":") {
            let portStr = low[low.index(after: colonIdx)...]
            guard let port = Int(portStr), port > 0 && port <= 65535 else { return false }
            hostPart = String(low[..<colonIdx])
        } else {
            hostPart = low
        }
        if isIpv4(hostPart) { return true }
        if hostPart.hasSuffix(".local"), hostPart.count > 6 {
            let label = hostPart.dropLast(6)
            return label.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
        }
        return false
    }

    private static func isIpv4(_ s: String) -> Bool {
        let octets = s.split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4 else { return false }
        return octets.allSatisfy { seg in
            guard !seg.isEmpty, seg.count <= 3, let n = Int(seg), n >= 0 && n <= 255 else { return false }
            return seg.allSatisfy(\.isNumber)
        }
    }
}

/// 5 device-category setup guides matching `guideTypes` in `flx-design.html`.
public enum FlxPairHelpCategory: Int, Sendable {
    case computer
    case phone
    case server
    case subnet
    case router

    public static let allCases: [FlxPairHelpCategory] = [.computer, .phone, .server, .subnet, .router]

    public var titleZh: String {
        switch self {
        case .computer: return "电脑（macOS / Windows / Linux / 鸿蒙 PC）"
        case .phone: return "手机与平板（iOS / Android / 鸿蒙）"
        case .server: return "Linux 服务器 / Docker（命令行一键入网）"
        case .subnet: return "免装 flx 访问内网设备（NAS / 打印机 / 摄像头）"
        case .router: return "路由器（OpenWrt / 软路由网关）"
        }
    }

    public static func cliInstallCommand(pairLink: String) -> String {
        "curl -fsSL https://flx.dev/install.sh | sh && flx pair \"\(pairLink)\""
    }

    public static func dockerCommand(pairLink: String) -> String {
        "docker run -d --name flx --net=host --cap-add=NET_ADMIN ghcr.io/zhpigh/flx pair \"\(pairLink)\""
    }

    public static func routerCommand(pairLink: String) -> String {
        "\(cliInstallCommand(pairLink: pairLink)) --advertise-lan"
    }
}

/// Active nearby discovery & pairing modal state hosted inside `V1ClientState`.
public final class NearbyPairState: @unchecked Sendable {
    public var nearbyDevices: [DiscoveredNearbyDevice] = []
    public var isScanningNearby: Bool = false
    public var lastScanError: String? = nil
    public var targetLanId: String = "personal"
    public var shareTab: Bool = false
    public var copiedKind: Int = 0
    public var showAdvancedRelay: Bool = false
    public var localNotice: String? = nil
    public var isLocalNoticeError: Bool = false
    public var isScanningQr: Bool = false
    public var qrScanMode: String = "camera"
    public var scannedPayload: String? = nil
    public var helpOpen: Bool = false
    public var activeGuide: FlxPairHelpCategory? = nil
    public var serverGuideMode: String = "linux"
    public var activeSasName: String? = nil
    public var activeSasCode: String = "482 917"
    public var activeSasFlags: Int = 0 // bit0=trusted, bit1=rejected, bit2=timedOut
    public var activeIncoming: PendingPairRequest? = nil
    public var incomingAllowSubnet: Bool = true
    public var incomingAllowExit: Bool = false

    public init() {}
}
