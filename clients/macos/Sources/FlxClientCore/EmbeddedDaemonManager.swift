// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

/// Manages the lifecycle of an embedded real `flxctl daemon` child process:
/// - Locates `flx.app/Contents/Helpers/flxctl` or `FLX_DAEMON_BIN` / `FLX_LIVE_DAEMON_BIN`
/// - Launches in an isolated 0700 runtime directory with `--mixed-listen 127.0.0.1:0` (no `--sysproxy`)
/// - Waits (bounded timeout) for `0600` UDS socket and non-empty `0600` capability token
/// - Gracefully terminates with `SIGTERM` (fallback `SIGKILL`) and cleans up socket/token files.
public final class EmbeddedDaemonManager: @unchecked Sendable {
    public let config: EmbeddedDaemonConfig

    private let lock = NSLock()
    private var process: Process?
    private var stderrPipe: Pipe?
    private var stderrBuffer = Data()
    private var userStopped = false
    private var isStarting = false
    private let maxStderrBytes = 16_384

    public init(config: EmbeddedDaemonConfig) {
        self.config = config
    }

    deinit {
        stop()
    }

    /// Locate `flxctl` from explicit URL, environment overrides, or `flx.app/Contents/Helpers/flxctl`.
    public static func locateDaemonBinary(
        explicitURL: URL? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        bundleURL: URL? = Bundle.main.bundleURL,
        executableURL: URL? = Bundle.main.executableURL
    ) -> URL? {
        let fm = FileManager.default
        for candidate in candidateBinaryURLs(
            explicitURL: explicitURL,
            environment: environment,
            bundleURL: bundleURL,
            executableURL: executableURL
        ) {
            if fm.isExecutableFile(atPath: candidate.path) {
                return candidate
            }
        }
        return nil
    }

    public static func candidateBinaryURLs(
        explicitURL: URL? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        bundleURL: URL? = Bundle.main.bundleURL,
        executableURL: URL? = Bundle.main.executableURL
    ) -> [URL] {
        var candidates: [URL] = []
        if let explicitURL {
            candidates.append(explicitURL)
        }
        for key in ["FLX_DAEMON_BIN", "FLX_LIVE_DAEMON_BIN"] {
            if let raw = environment[key]?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty {
                candidates.append(URL(fileURLWithPath: raw))
            }
        }
        if let bundleURL {
            candidates.append(
                bundleURL
                    .appendingPathComponent("Contents", isDirectory: true)
                    .appendingPathComponent("Helpers", isDirectory: true)
                    .appendingPathComponent("flxctl")
            )
        }
        if let executableURL {
            let macOSDir = executableURL.deletingLastPathComponent()
            let contentsDir = macOSDir.deletingLastPathComponent()
            candidates.append(
                contentsDir
                    .appendingPathComponent("Helpers", isDirectory: true)
                    .appendingPathComponent("flxctl")
            )
        }
        return candidates
    }

    /// Controlled Application Support runtime directory with guaranteed short Unix socket path (< 100 bytes).
    public static func defaultRuntimeDirectory() -> URL {
        let fm = FileManager.default
        if let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
            let candidate = appSupport.appendingPathComponent("flx", isDirectory: true)
            if candidate.appendingPathComponent("flx.sock").path.utf8.count < 96 {
                return candidate
            }
        }
        return URL(fileURLWithPath: "/tmp/flx-run-\(Darwin.getuid())", isDirectory: true)
    }

    /// Create an isolated `0700` temporary directory under `/tmp` with a short path for UDS tests.
    public static func makeIsolatedTempDirectory(prefix: String = "flx-live") throws -> URL {
        let suffix = UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(8).lowercased()
        let dir = URL(fileURLWithPath: "/tmp/\(prefix)-\(suffix)", isDirectory: true)
        try FileManager.default.createDirectory(
            at: dir,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        return dir
    }

    public var isRunning: Bool {
        lock.lock()
        defer { lock.unlock() }
        return process?.isRunning ?? false
    }

    public var processIdentifier: Int32? {
        lock.lock()
        defer { lock.unlock() }
        guard let proc = process, proc.isRunning else { return nil }
        return proc.processIdentifier
    }

    /// Create a configured `UdsRpcClient` bound to this managed daemon's socket and capability token.
    public func makeRpcClient(
        defaultLocale: String? = nil,
        timeoutSeconds: TimeInterval = 5.0
    ) -> UdsRpcClient {
        UdsRpcClient(
            socketPath: config.socketPath,
            tokenFilePath: config.tokenFilePath,
            defaultLocale: defaultLocale,
            timeoutSeconds: timeoutSeconds
        )
    }

    /// Launch the embedded `flxctl daemon` and wait until its `0600` socket & token are ready.
    /// Serializes concurrent callers via `isStarting` (zero orphan race) and keeps transient start
    /// failures retryable (separate from explicit user `stop()`).
    public func start() throws {
        while true {
            lock.lock()
            if userStopped {
                lock.unlock()
                return
            }
            if let existing = process, existing.isRunning {
                lock.unlock()
                return
            }
            if !isStarting {
                isStarting = true
                lock.unlock()
                break
            }
            lock.unlock()
            usleep(10_000)
        }
        defer { clearStartingFlag() }

        guard config.socketPath.utf8.count < 100 else {
            throw EmbeddedDaemonError.socketPathTooLong(config.socketPath)
        }
        let fm = FileManager.default
        guard fm.isExecutableFile(atPath: config.binaryURL.path) else {
            throw EmbeddedDaemonError.binaryNotFound(searched: [config.binaryURL.path])
        }

        try fm.createDirectory(
            at: config.runtimeDirectory,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        _ = try? fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: config.runtimeDirectory.path)
        _ = try? fm.removeItem(atPath: config.socketPath)
        _ = try? fm.removeItem(atPath: config.tokenFilePath)

        let proc = Process()
        proc.executableURL = config.binaryURL
        proc.arguments = config.launchArguments()
        if !config.extraEnvironment.isEmpty {
            var mergedEnv = ProcessInfo.processInfo.environment
            for (k, v) in config.extraEnvironment { mergedEnv[k] = v }
            proc.environment = mergedEnv
        }
        proc.standardInput = FileHandle.nullDevice
        proc.standardOutput = FileHandle.nullDevice

        let errPipe = Pipe()
        proc.standardError = errPipe
        errPipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let chunk = handle.availableData
            if chunk.isEmpty {
                handle.readabilityHandler = nil
                return
            }
            self?.appendStderr(chunk)
        }

        if checkStopped() {
            errPipe.fileHandleForReading.readabilityHandler = nil
            return
        }

        do {
            try proc.run()
        } catch {
            errPipe.fileHandleForReading.readabilityHandler = nil
            throw EmbeddedDaemonError.launchFailed(error.localizedDescription)
        }

        lock.lock()
        if userStopped {
            lock.unlock()
            errPipe.fileHandleForReading.readabilityHandler = nil
            terminateProcess(proc)
            cleanupRuntimeFiles()
            return
        }
        stderrBuffer.removeAll(keepingCapacity: true)
        process = proc
        stderrPipe = errPipe
        lock.unlock()

        let deadline = Date().addingTimeInterval(config.startupTimeoutSeconds)
        while Date() < deadline {
            if checkStopped() {
                cleanupTransientProcess()
                return
            }
            if !proc.isRunning {
                let errText = capturedStderr()
                let status = proc.terminationStatus
                cleanupTransientProcess()
                throw EmbeddedDaemonError.prematureExit(status: status, stderr: errText)
            }
            if Self.isSocketAndTokenReady(socketPath: config.socketPath, tokenPath: config.tokenFilePath) {
                return
            }
            usleep(20_000)
        }

        let errText = capturedStderr()
        cleanupTransientProcess()
        throw EmbeddedDaemonError.startupTimeout(
            socketPath: config.socketPath,
            tokenPath: config.tokenFilePath,
            stderr: errText
        )
    }

    /// Gracefully stop the embedded daemon (`SIGTERM`, then `SIGKILL` fallback) and clean up files.
    public func stop() {
        lock.lock()
        userStopped = true
        let proc = process
        let pipe = stderrPipe
        process = nil
        stderrPipe = nil
        lock.unlock()

        pipe?.fileHandleForReading.readabilityHandler = nil
        if let proc { terminateProcess(proc) }
        cleanupRuntimeFiles()
    }

    /// Explicitly clear `userStopped` and launch a fresh daemon instance (TerminateAndSpawn self-heal).
    public func restart() throws {
        stop()
        lock.lock()
        userStopped = false
        lock.unlock()
        try start()
    }

    // MARK: - Helpers

    private func clearStartingFlag() {
        lock.lock()
        isStarting = false
        lock.unlock()
    }

    private func cleanupTransientProcess() {
        lock.lock()
        let proc = process
        let pipe = stderrPipe
        process = nil
        stderrPipe = nil
        lock.unlock()

        pipe?.fileHandleForReading.readabilityHandler = nil
        if let proc { terminateProcess(proc) }
        cleanupRuntimeFiles()
    }

    private func checkStopped() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return userStopped
    }

    private func terminateProcess(_ proc: Process) {
        if proc.isRunning {
            let pid = proc.processIdentifier
            if pid > 0 { _ = Darwin.kill(pid, SIGTERM) } else { proc.terminate() }
            let deadline = Date().addingTimeInterval(config.shutdownTimeoutSeconds)
            while proc.isRunning && Date() < deadline { usleep(20_000) }
            if proc.isRunning && pid > 0 {
                _ = Darwin.kill(pid, SIGKILL)
                let killDeadline = Date().addingTimeInterval(0.5)
                while proc.isRunning && Date() < killDeadline { usleep(10_000) }
            }
        }
    }

    private func cleanupRuntimeFiles() {
        let fm = FileManager.default
        _ = try? fm.removeItem(atPath: config.socketPath)
        _ = try? fm.removeItem(atPath: config.tokenFilePath)
        if config.removeRuntimeDirectoryOnStop {
            _ = try? fm.removeItem(at: config.runtimeDirectory)
        }
    }

    private func appendStderr(_ data: Data) {
        lock.lock()
        defer { lock.unlock() }
        if stderrBuffer.count < maxStderrBytes {
            let remaining = maxStderrBytes - stderrBuffer.count
            stderrBuffer.append(data.prefix(remaining))
        }
    }

    private func capturedStderr() -> String {
        lock.lock()
        let data = stderrBuffer
        lock.unlock()
        return String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    }

    internal static func isSocketAndTokenReady(socketPath: String, tokenPath: String) -> Bool {
        var sockStat = stat()
        guard Darwin.lstat(socketPath, &sockStat) == 0 else { return false }
        guard (sockStat.st_mode & S_IFMT) == S_IFSOCK else { return false }
        guard (sockStat.st_mode & 0o777) == 0o600 else { return false }

        var tokStat = stat()
        guard Darwin.lstat(tokenPath, &tokStat) == 0 else { return false }
        guard (tokStat.st_mode & S_IFMT) == S_IFREG else { return false }
        guard (tokStat.st_mode & 0o777) == 0o600 else { return false }

        guard let token = try? String(contentsOfFile: tokenPath, encoding: .utf8) else {
            return false
        }
        return !token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
}
