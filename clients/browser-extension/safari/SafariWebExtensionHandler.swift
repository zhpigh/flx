// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import SafariServices

/// Safari Web Extension native messaging bridge for flx.
/// Forwards `browser.runtime.sendNativeMessage("com.flx.daemon", ...)` JSON-RPC 2.0 envelopes
/// directly to the local 0600 `flx` Unix Domain Socket daemon with capability-token auth,
/// falling back cleanly to a two-layer `DAEMON_UNREACHABLE` envelope when offline.
public final class SafariWebExtensionHandler: NSObject, NSExtensionRequestHandling {
    public func beginRequest(with context: NSExtensionContext) {
        let req = (context.inputItems.first as? NSExtensionItem)?.userInfo?[SFExtensionMessageKey]
        let response = NSExtensionItem()
        response.userInfo = [SFExtensionMessageKey: handleIncomingMessage(req)]
        context.completeRequest(returningItems: [response], completionHandler: nil)
    }

    internal func handleIncomingMessage(_ rawMessage: Any?) -> NSDictionary {
        guard let src = rawMessage as? NSDictionary else {
            return makeErrorEnvelope(
                id: 0,
                code: "INVALID_ARGUMENT",
                message: "Expected JSON-RPC 2.0 dictionary payload."
            )
        }

        let reqObj = NSMutableDictionary(dictionary: src)
        let rpcId: Any = reqObj["id"] ?? NSNumber(value: 1)
        if reqObj["jsonrpc"] == nil {
            reqObj["jsonrpc"] = "2.0"
        }
        let existingToken = reqObj["token"] as? NSString
        if existingToken == nil || existingToken!.length == 0, let token = readCapabilityToken() {
            reqObj["token"] = token
        }

        guard JSONSerialization.isValidJSONObject(reqObj),
              let wireBytes = try? JSONSerialization.data(withJSONObject: reqObj, options: []) else {
            return makeErrorEnvelope(
                id: rpcId,
                code: "INVALID_ARGUMENT",
                message: "Failed to encode JSON-RPC 2.0 request."
            )
        }

        let socketPath = getenv("FLX_SOCKET").map { String(cString: $0) } ?? "/tmp/flx.sock"
        guard let replyData = sendUnixJsonLine(socketPath: socketPath, payload: wireBytes),
              let parsed = try? JSONSerialization.jsonObject(with: replyData, options: []) as? NSDictionary else {
            return makeErrorEnvelope(
                id: rpcId,
                code: "DAEMON_UNREACHABLE",
                message: "Local flx daemon is unreachable; browser extension remains in standalone lite mode."
            )
        }
        return parsed
    }

    private func readCapabilityToken() -> NSString? {
        if let envPath = getenv("FLX_TOKEN_FILE"), let tok = readTrimmedFile(String(cString: envPath)) {
            return tok
        }
        return readTrimmedFile("/tmp/flx.token")
    }

    private func readTrimmedFile(_ path: String) -> NSString? {
        guard let raw = try? NSString(contentsOfFile: path, encoding: String.Encoding.utf8.rawValue) else {
            return nil
        }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : (trimmed as NSString)
    }

    private func sendUnixJsonLine(socketPath: String, payload: Data) -> Data? {
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        defer { Darwin.close(fd) }

        var timeout = timeval(tv_sec: 3, tv_usec: 0)
        let tvLen = socklen_t(MemoryLayout<timeval>.size)
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, tvLen)
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &timeout, tvLen)

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let copiedPath = socketPath.withCString { cstr -> Bool in
            let len = strlen(cstr) + 1
            guard len <= MemoryLayout.size(ofValue: addr.sun_path) else { return false }
            withUnsafeMutablePointer(to: &addr.sun_path.0) { _ = memcpy($0, cstr, len) }
            return true
        }
        guard copiedPath else { return nil }

        let connected = withUnsafePointer(to: &addr) { ptr -> Int32 in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.connect(fd, sa, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard connected == 0 else { return nil }

        let framed = NSMutableData(data: payload)
        var newline: UInt8 = 0x0A
        framed.append(&newline, length: 1)
        var offset = 0
        while offset < framed.length {
            let written = Darwin.write(fd, framed.bytes.advanced(by: offset), framed.length - offset)
            if written <= 0 { return nil }
            offset += written
        }

        let out = NSMutableData()
        let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: 4096)
        defer { buf.deallocate() }
        while out.length < 262_144 {
            let n = Darwin.read(fd, buf, 4096)
            if n <= 0 { break }
            if let hit = memchr(buf, 0x0A, n) {
                let len = hit.assumingMemoryBound(to: UInt8.self) - buf
                out.append(buf, length: len)
                return out as Data
            }
            out.append(buf, length: n)
        }
        return out.length == 0 ? nil : (out as Data)
    }

    private func makeErrorEnvelope(id: Any, code: String, message: String) -> NSDictionary {
        let result = NSMutableDictionary()
        result["ok"] = false
        result["code"] = code
        result["step_id"] = "safari.bridge"
        result["retryable"] = true
        result["facts"] = NSDictionary()
        result["active_locale"] = "en"
        result["direction"] = "ltr"
        result["message_key"] = "err.daemon_unreachable"
        result["params"] = NSDictionary()
        result["message"] = message
        result["next_action"] = "Start flx daemon or use standalone lite mode."
        result["diagnostic"] = NSNull()
        return ["jsonrpc": "2.0", "id": id, "result": result]
    }
}
