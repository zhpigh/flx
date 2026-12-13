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
        socketPath: String = ProcessInfo.processInfo.environment["FLX_SOCKET"] ?? "/tmp/flx.sock",
        tokenFilePath: String? = ProcessInfo.processInfo.environment["FLX_TOKEN_FILE"] ?? "/tmp/flx.token",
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

    // MARK: - POSIX AF_UNIX Transport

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

        var tv = timeval(
            tv_sec: Int(timeoutSeconds),
            tv_usec: Int32((timeoutSeconds - floor(timeoutSeconds)) * 1_000_000)
        )
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))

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

        guard let lineData = readLine(fd: fd) else {
            let errCode = errno
            return makeClientError(
                code: .internalError,
                stepId: "uds.read",
                retryable: true,
                messageKey: "err.internal",
                params: [:],
                diagnostic: "daemon closed connection or timed out (errno=\(errCode))",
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

    private func readLine(fd: Int32, maxBytes: Int = 4 * 1024 * 1024) -> Data? {
        var buffer = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while buffer.count < maxBytes {
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n < 0 {
                if errno == EINTR { continue }
                return nil
            }
            if n == 0 {
                return buffer.isEmpty ? nil : buffer
            }
            if let newlineIndex = chunk[0..<n].firstIndex(of: 0x0A) {
                buffer.append(contentsOf: chunk[0..<newlineIndex])
                return buffer
            }
            buffer.append(contentsOf: chunk[0..<n])
        }
        return buffer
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
        ResponseEnvelope(
            ok: false,
            code: code,
            stepId: stepId,
            retryable: retryable,
            facts: .object(["socket": .string(socketPath)]),
            activeLocale: locale ?? "en",
            direction: .ltr,
            messageKey: messageKey,
            params: params,
            message: messageKey == "err.daemon_unreachable"
                ? "Local flx daemon is not reachable at \(socketPath)."
                : "An unexpected internal error occurred while handling the request.",
            nextAction: "Start the local daemon with flxctl daemon and retry.",
            diagnostic: diagnostic
        )
    }
}
