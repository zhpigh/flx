// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

/// Transport abstraction allowing both real UDS connections and controlled testing.
public protocol FlxRpcTransport: Sendable {
    func call(
        method: String,
        params: JSONValue,
        locale: String?
    ) async -> ResponseEnvelope
}

/// Native POSIX `AF_UNIX` JSON-RPC 2.0 client for `flx-daemon`.
/// Reads the `0600` capability token file, speaks newline-delimited JSON-RPC 2.0,
/// and returns the daemon's two-layer `ResponseEnvelope`.
public final class UdsRpcClient: FlxRpcTransport, @unchecked Sendable {
    public let socketPath: String
    public let tokenFilePath: String?
    public let explicitToken: String?
    public let defaultLocale: String?
    public let timeoutSeconds: TimeInterval

    private let ioQueue = DispatchQueue(label: "dev.flx.macos.uds-rpc", qos: .userInitiated)
    private let idLock = NSLock()
    private var nextId: Int64 = 1

    public init(
        socketPath: String = ProcessInfo.processInfo.environment["FLX_SOCKET"]
            ?? EmbeddedDaemonManager.defaultRuntimeDirectory().appendingPathComponent("flx.sock").path,
        tokenFilePath: String? = ProcessInfo.processInfo.environment["FLX_TOKEN_FILE"]
            ?? EmbeddedDaemonManager.defaultRuntimeDirectory().appendingPathComponent("flx.token").path,
        explicitToken: String? = nil,
        defaultLocale: String? = nil,
        timeoutSeconds: TimeInterval = 5.0
    ) {
        self.socketPath = socketPath
        self.tokenFilePath = tokenFilePath
        self.explicitToken = explicitToken
        self.defaultLocale = defaultLocale
        self.timeoutSeconds = max(0.5, timeoutSeconds)
    }

    private func allocateRequestId() -> Int64 {
        idLock.lock()
        defer { idLock.unlock() }
        let current = nextId
        nextId += 1
        return current
    }

    /// Read capability token from explicit override or the 0600 token file.
    public func resolveCapabilityToken() -> String? {
        if let explicitToken {
            let trimmed = explicitToken.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? nil : trimmed
        }
        guard let tokenFilePath else { return nil }
        guard let content = try? String(contentsOfFile: tokenFilePath, encoding: .utf8) else {
            return nil
        }
        let trimmed = content.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// Execute a raw JSON-RPC 2.0 call over the local POSIX `AF_UNIX` socket.
    public func call(
        method: String,
        params: JSONValue = .object([:]),
        locale: String? = nil
    ) async -> ResponseEnvelope {
        let requestId = allocateRequestId()
        let effectiveLocale = locale ?? defaultLocale
        let token = resolveCapabilityToken()

        return await withCheckedContinuation { continuation in
            ioQueue.async { [self] in
                let envelope = self.performBlockingCall(
                    id: requestId,
                    method: method,
                    params: params,
                    token: token,
                    locale: effectiveLocale
                )
                continuation.resume(returning: envelope)
            }
        }
    }

    /// Long-running RPC methods that perform remote DNS/HTTP/TCP probing require a 30s read window.
    public static let longRunningMethods: Set<String> = [
        "sub.fetch",
        "sub.refresh",
        "heal.run",
        "nodes.test_latency",
        "nodes.import"
    ]

    /// Effective socket read timeout for `method` (at least 30s for long-running RPCs).
    public static func effectiveReadTimeout(
        for method: String,
        baseTimeout: TimeInterval
    ) -> TimeInterval {
        if longRunningMethods.contains(method) {
            return max(baseTimeout, 30.0)
        }
        return baseTimeout
    }

    private func performBlockingCall(
        id: Int64,
        method: String,
        params: JSONValue,
        token: String?,
        locale: String?
    ) -> ResponseEnvelope {
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else {
            return makeClientError(
                code: .daemonUnreachable,
                stepId: "uds.socket",
                retryable: true,
                messageKey: "err.daemon_unreachable",
                params: ["socket": socketPath],
                diagnostic: "socket() failed: errno=\(errno)",
                locale: locale
            )
        }
        defer { Darwin.close(fd) }

        var noSigPipe: Int32 = 1
        _ = Darwin.setsockopt(
            fd,
            SOL_SOCKET,
            SO_NOSIGPIPE,
            &noSigPipe,
            socklen_t(MemoryLayout<Int32>.size)
        )

        let readTimeout = Self.effectiveReadTimeout(for: method, baseTimeout: timeoutSeconds)
        var rcvTv = timeval(
            tv_sec: Int(readTimeout),
            tv_usec: Int32((readTimeout - floor(readTimeout)) * 1_000_000)
        )
        var sndTv = timeval(
            tv_sec: Int(timeoutSeconds),
            tv_usec: Int32((timeoutSeconds - floor(timeoutSeconds)) * 1_000_000)
        )
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &rcvTv, socklen_t(MemoryLayout<timeval>.size))
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &sndTv, socklen_t(MemoryLayout<timeval>.size))

        guard connectUnixSocket(fd: fd, path: socketPath) else {
            let errCode = errno
            return makeClientError(
                code: .daemonUnreachable,
                stepId: "uds.connect",
                retryable: true,
                messageKey: "err.daemon_unreachable",
                params: ["socket": socketPath],
                diagnostic: "connect(\(socketPath)) failed: \(String(cString: strerror(errCode)))",
                locale: locale
            )
        }

        let rpcReq = RpcRequest(
            id: id,
            method: method,
            params: params,
            token: token,
            locale: locale
        )
        guard var payload = try? JSONEncoder().encode(rpcReq) else {
            return makeClientError(
                code: .internalError,
                stepId: "uds.encode",
                retryable: false,
                messageKey: "err.internal",
                params: [:],
                diagnostic: "failed to encode JSON-RPC request",
                locale: locale
            )
        }
        payload.append(0x0A) // '\n'

        guard writeAll(fd: fd, data: payload) else {
            let errCode = errno
            return makeClientError(
                code: .daemonUnreachable,
                stepId: "uds.write",
                retryable: true,
                messageKey: "err.daemon_unreachable",
                params: ["socket": socketPath],
                diagnostic: "write() failed: \(String(cString: strerror(errCode)))",
                locale: locale
            )
        }

        let lineData: Data
        switch readLine(fd: fd) {
        case .data(let data):
            lineData = data
        case .eof:
            return makeClientError(
                code: .daemonUnreachable,
                stepId: "uds.read",
                retryable: true,
                messageKey: "err.daemon_unreachable",
                params: ["socket": socketPath],
                diagnostic: "daemon closed connection (EOF)",
                locale: locale
            )
        case .error(let errCode):
            let isTimeout = (errCode == EAGAIN || errCode == EWOULDBLOCK || errCode == ETIMEDOUT)
            return makeClientError(
                code: .internalError,
                stepId: "uds.read",
                retryable: true,
                messageKey: isTimeout ? "err.rpc_timeout" : "err.internal",
                params: ["method": method],
                diagnostic: isTimeout
                    ? "RPC \(method) timed out after \(Int(readTimeout))s (errno=\(errCode))"
                    : "read() failed (errno=\(errCode))",
                locale: locale
            )
        }

        do {
            let rpcResp = try JSONDecoder().decode(RpcResponse.self, from: lineData)
            return rpcResp.result
        } catch {
            return makeClientError(
                code: .internalError,
                stepId: "uds.decode",
                retryable: false,
                messageKey: "err.internal",
                params: [:],
                diagnostic: "failed to decode RpcResponse: \(error.localizedDescription)",
                locale: locale
            )
        }
    }

    private func connectUnixSocket(fd: Int32, path: String) -> Bool {
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(path.utf8CString)
        let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard pathBytes.count <= maxLen else {
            errno = ENAMETOOLONG
            return false
        }
        withUnsafeMutableBytes(of: &addr.sun_path) { rawBuf in
            rawBuf.copyBytes(from: pathBytes.map { UInt8(bitPattern: $0) })
        }
        let addrLen = socklen_t(MemoryLayout<sockaddr_un>.size)
        return withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.connect(fd, sockPtr, addrLen) == 0
            }
        }
    }

    private func writeAll(fd: Int32, data: Data) -> Bool {
        var written = 0
        return data.withUnsafeBytes { rawBuf in
            guard let base = rawBuf.baseAddress else { return false }
            while written < data.count {
                let n = Darwin.write(fd, base.advanced(by: written), data.count - written)
                if n <= 0 {
                    if n < 0 && errno == EINTR { continue }
                    return false
                }
                written += n
            }
            return true
        }
    }

    private enum ReadLineResult {
        case data(Data)
        case eof
        case error(Int32)
    }

    private func readLine(fd: Int32, maxBytes: Int = 4 * 1024 * 1024) -> ReadLineResult {
        var buffer = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while buffer.count < maxBytes {
            errno = 0
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n < 0 {
                let err = errno
                if err == EINTR { continue }
                return .error(err)
            }
            if n == 0 {
                return buffer.isEmpty ? .eof : .data(buffer)
            }
            if let newlineIndex = chunk[0..<n].firstIndex(of: 0x0A) {
                buffer.append(contentsOf: chunk[0..<newlineIndex])
                return .data(buffer)
            }
            buffer.append(contentsOf: chunk[0..<n])
        }
        return .data(buffer)
    }

    private func makeClientError(
        code: ResponseCode,
        stepId: String,
        retryable: Bool,
        messageKey: String,
        params: [String: String],
        diagnostic: String,
        locale: String?
    ) -> ResponseEnvelope {
        let resolvedLocale = BCP47Resolver.canonicalize(locale ?? "en") ?? "en"
        let chain = BCP47Resolver.fallbackChain(for: resolvedLocale, manifestEntry: nil)
        let localizedMessage = UiCopyCatalog.translate(key: messageKey, chain: chain, params: params)
        let nextKey = messageKey == "err.daemon_unreachable" ? "err.next_start_daemon" : "err.next_retry"
        let localizedNext = UiCopyCatalog.translate(key: nextKey, chain: chain)
        let direction = BCP47Resolver.direction(for: resolvedLocale, manifestEntry: nil)

        return ResponseEnvelope(
            ok: false,
            code: code,
            stepId: stepId,
            retryable: retryable,
            facts: .object(["socket": .string(socketPath)]),
            activeLocale: resolvedLocale,
            direction: direction,
            messageKey: messageKey,
            params: params,
            message: localizedMessage,
            nextAction: localizedNext,
            diagnostic: diagnostic
        )
    }
}
