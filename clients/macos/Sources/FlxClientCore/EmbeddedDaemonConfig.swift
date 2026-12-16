// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Errors thrown while locating, starting, or validating the embedded `flxctl` daemon.
public enum EmbeddedDaemonError: Error, LocalizedError, Equatable, Sendable {
    case binaryNotFound(searched: [String])
    case socketPathTooLong(String)
    case launchFailed(String)
    case prematureExit(status: Int32, stderr: String)
    case startupTimeout(socketPath: String, tokenPath: String, stderr: String)

    public var errorDescription: String? {
        switch self {
        case .binaryNotFound(let searched):
            return "Embedded flxctl daemon binary not found (searched: \(searched.joined(separator: ", ")))"
        case .socketPathTooLong(let path):
            return "Unix socket path exceeds 100-byte safety limit: \(path)"
        case .launchFailed(let detail):
            return "Failed to launch embedded flxctl daemon: \(detail)"
        case .prematureExit(let status, let stderr):
            return "Embedded flxctl daemon exited early with status \(status): \(stderr)"
        case .startupTimeout(let socketPath, let tokenPath, let stderr):
            return "Timed out waiting for daemon socket (\(socketPath)) and token (\(tokenPath)): \(stderr)"
        }
    }
}

/// Launch configuration for the embedded `flxctl daemon` helper process.
/// Never passes `--sysproxy` so host OS proxy settings are never mutated implicitly.
public struct EmbeddedDaemonConfig: Equatable, Sendable {
    public let binaryURL: URL
    public let runtimeDirectory: URL
    public let mixedListenAddr: String
    public let confirmMs: UInt64
    public let startupTimeoutSeconds: TimeInterval
    public let shutdownTimeoutSeconds: TimeInterval
    public let removeRuntimeDirectoryOnStop: Bool
    public let extraEnvironment: [String: String]

    public var socketPath: String {
        runtimeDirectory.appendingPathComponent("flx.sock").path
    }

    public var tokenFilePath: String {
        runtimeDirectory.appendingPathComponent("flx.token").path
    }

    public var profilePath: String {
        runtimeDirectory.appendingPathComponent("profile.json").path
    }

    public init(
        binaryURL: URL,
        runtimeDirectory: URL,
        mixedListenAddr: String = "127.0.0.1:0",
        confirmMs: UInt64 = 10_000,
        startupTimeoutSeconds: TimeInterval = 3.0,
        shutdownTimeoutSeconds: TimeInterval = 2.5,
        removeRuntimeDirectoryOnStop: Bool = false,
        extraEnvironment: [String: String] = [:]
    ) {
        self.binaryURL = binaryURL
        self.runtimeDirectory = runtimeDirectory
        self.mixedListenAddr = mixedListenAddr
        self.confirmMs = confirmMs
        self.startupTimeoutSeconds = max(0.5, startupTimeoutSeconds)
        self.shutdownTimeoutSeconds = max(0.5, shutdownTimeoutSeconds)
        self.removeRuntimeDirectoryOnStop = removeRuntimeDirectoryOnStop
        self.extraEnvironment = extraEnvironment
    }

    /// Build exact CLI arguments for `flxctl daemon` (never includes `--sysproxy`).
    public func launchArguments() -> [String] {
        [
            "--socket", socketPath,
            "--token-file", tokenFilePath,
            "daemon",
            "--profile", profilePath,
            "--confirm-ms", String(confirmMs),
            "--mixed-listen", mixedListenAddr
        ]
    }
}
