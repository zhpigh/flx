// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import SafariServices

/// Safari Web Extension native messaging bridge for flx.
/// Forwards `browser.runtime.sendNativeMessage("com.flx.daemon", ...)` JSON-RPC 2.0 envelopes
/// directly to the local 0600 `flx` Unix Domain Socket daemon with capability-token auth,
/// falling back cleanly to a two-layer `DAEMON_UNREACHABLE` envelope when offline.
public final class SafariWebExtensionHandler: NSObject, NSExtensionRequestHandling {
    private let defaultSocketPath = "/tmp/flx.sock"
    private let defaultTokenPath = "/tmp/flx.token"
    private let maxResponseBytes = 256 * 1024

    public func beginRequest(with context: NSExtensionContext) {
        let request = context.inputItems.first as? NSExtensionItem
        let message = request?.userInfo?[SFExtensionMessageKey]
        let responsePayload = handleIncomingMessage(message)

        let response = NSExtensionItem()
        response.userInfo = [SFExtensionMessageKey: responsePayload]
        context.completeRequest(returningItems: [response], completionHandler: nil)
    }

    internal func handleIncomingMessage(_ rawMessage: Any?) -> [String: Any] {
        guard var reqObj = rawMessage as? [String: Any] else {
            return makeErrorEnvelope(
                id: 0,
                code: "INVALID_ARGUMENT",
                stepId: "safari.bridge",
                message: "Expected JSON-RPC 2.0 dictionary payload."
            )
        }

        let rpcId = reqObj["id"] ?? 1
        if reqObj["jsonrpc"] == nil {
            reqObj["jsonrpc"] = "2.0"
        }
        if (reqObj["token"] as? String)?.isEmpty ?? true {
            if let token = readCapabilityToken() {
                reqObj["token"] = token
            }
        }

        guard JSONSerialization.isValidJSONObject(reqObj),
              let wireBytes = try? JSONSerialization.data(withJSONObject: reqObj, options: []) else {
            return makeErrorEnvelope(
                id: rpcId,
                code: "INVALID_ARGUMENT",
                stepId: "safari.bridge",
                message: "Failed to encode JSON-RPC 2.0 request."
            )
        }

        let socketPath = ProcessInfo.processInfo.environment["FLX_SOCKET"] ?? defaultSocketPath
        guard let replyData = sendUnixJsonLine(socketPath: socketPath, payload: wireBytes),
              let parsed = try? JSONSerialization.jsonObject(with: replyData, options: []) as? [String: Any] else {
            return makeErrorEnvelope(
                id: rpcId,
                code: "DAEMON_UNREACHABLE",
                stepId: "safari.bridge",
                message: "Local flx daemon is unreachable; browser extension remains in standalone lite mode."
            )
        }
        return parsed
    }

    private func readCapabilityToken() -> String? {
        let envPath = ProcessInfo.processInfo.environment["FLX_TOKEN_FILE"]
        let candidates = [envPath, defaultTokenPath].compactMap { $0 }
        for path in candidates {
            if let raw = try? String(contentsOfFile: path, encoding: .utf8) {
                let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty {
                    return trimmed
                }
            }
        }
        return nil
    }

    private func sendUnixJsonLine(socketPath: String, payload: Data) -> Data? {
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        defer { Darwin.close(fd) }

        var timeout = timeval(tv_sec: 3, tv_usec: 0)
        _ = withUnsafePointer(to: &timeout) { ptr in
            Darwin.setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, ptr, socklen_t(MemoryLayout<timeval>.size))
            return Darwin.setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, ptr, socklen_t(MemoryLayout<timeval>.size))
        }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = socketPath.utf8CString
        let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard pathBytes.count <= maxLen else { return nil }
        withUnsafeMutablePointer(to: &addr.sun_path.0) { dst in
            pathBytes.withUnsafeBufferPointer { src in
                guard let base = src.baseAddress else { return }
                memcpy(dst, base, src.count)
            }
        }

        let addrLen = socklen_t(MemoryLayout<sockaddr_un>.size)
        let connected = withUnsafePointer(to: &addr) { ptr -> Int32 in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.connect(fd, sa, addrLen)
            }
        }
        guard connected == 0 else { return nil }

        var framed = payload
        framed.append(0x0A)
        let sentOk = framed.withUnsafeBytes { rawBuf -> Bool in
            guard let base = rawBuf.baseAddress else { return false }
            var total = 0
            while total < framed.count {
                let n = Darwin.write(fd, base.advanced(by: total), framed.count - total)
                if n <= 0 { return false }
                total += n
            }
            return true
        }
        guard sentOk else { return nil }

        var out = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while out.count < maxResponseBytes {
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n <= 0 { break }
            out.append(chunk, count: n)
            if chunk[0..<n].contains(0x0A) { break }
        }
        guard !out.isEmpty else { return nil }
        if let newlineIdx = out.firstIndex(of: 0x0A) {
            return out.subdata(in: 0..<newlineIdx)
        }
        return out
    }

    private func makeErrorEnvelope(id: Any, code: String, stepId: String, message: String) -> [String: Any] {
        return [
            "jsonrpc": "2.0",
            "id": id,
            "result": [
                "ok": false,
                "code": code,
                "step_id": stepId,
                "retryable": true,
                "facts": [:] as [String: Any],
                "active_locale": "en",
                "direction": "ltr",
                "message_key": "err.daemon_unreachable",
                "params": [:] as [String: String],
                "message": message,
                "next_action": "Start flx daemon or use standalone lite mode.",
                "diagnostic": NSNull()
            ]
        ]
    }
}
