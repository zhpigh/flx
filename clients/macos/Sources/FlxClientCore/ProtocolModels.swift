// SPDX-License-Identifier: Apache-2.0

import Foundation

#if FLX_LEAN_RELEASE
public typealias FlxDecodeOnlyModel = Any
public typealias FlxTestEquatable = Sendable
#else
public typealias FlxDecodeOnlyModel = Codable
public typealias FlxTestEquatable = Equatable & Sendable
#endif

/// Recursive JSON value matching `serde_json::Value` in `flx-daemon`.
public enum JSONValue: FlxDecodeOnlyModel, FlxTestEquatable {
    case null
    case bool(Bool)
    case int(Int64)
    case double(Double)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    #if !FLX_LEAN_RELEASE
    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let boolVal = try? container.decode(Bool.self) {
            self = .bool(boolVal)
        } else if let intVal = try? container.decode(Int64.self) {
            self = .int(intVal)
        } else if let doubleVal = try? container.decode(Double.self) {
            self = .double(doubleVal)
        } else if let strVal = try? container.decode(String.self) {
            self = .string(strVal)
        } else if let arrVal = try? container.decode([JSONValue].self) {
            self = .array(arrVal)
        } else if let objVal = try? container.decode([String: JSONValue].self) {
            self = .object(objVal)
        } else {
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Unsupported JSON value"
            )
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .null: try container.encodeNil()
        case .bool(let v): try container.encode(v)
        case .int(let v): try container.encode(v)
        case .double(let v): try container.encode(v)
        case .string(let v): try container.encode(v)
        case .array(let v): try container.encode(v)
        case .object(let v): try container.encode(v)
        }
    }

    @inline(never)
    private func _decodeAny(_ type: any Decodable.Type) -> Any? {
        guard let data = encodedJsonData() else { return nil }
        func open<U: Decodable>(_ t: U.Type) -> Any? { try? JSONDecoder().decode(t, from: data) }
        return open(type)
    }

    @_disfavoredOverload
    @inline(__always)
    public func decode<T: Decodable>(_ type: T.Type) -> T? {
        _decodeAny(type) as? T
    }
    #endif

    @inline(never)
    internal func encodedJsonData() -> Data? {
        encodeJsonData()
    }

    @inline(__always)
    public func decode<T: FlxJsonDecodable>(_ type: T.Type) -> T? {
        T(json: self)
    }

    public subscript(key: String) -> JSONValue? {
        guard case .object(let dict) = self else { return nil }
        return dict[key]
    }

    public var stringValue: String? {
        if case .string(let s) = self { return s }
        return nil
    }

    public var uint64Value: UInt64? {
        switch self {
        case .int(let i) where i >= 0: return UInt64(i)
        case .double(let d) where d >= 0: return UInt64(d)
        default: return nil
        }
    }

    public var boolValue: Bool? {
        if case .bool(let b) = self { return b }
        return nil
    }
}

/// Machine-stable response status codes matching `flx_i18n::ResponseCode`.
public enum ResponseCode: String, FlxDecodeOnlyModel, Equatable, Sendable {
    case ok = "OK"
    case approvalRequired = "APPROVAL_REQUIRED"
    case pinnedByAntiSelfLockout = "PINNED_BY_ANTI_SELF_LOCKOUT"
    case rollbackTriggered = "ROLLBACK_TRIGGERED"
    case unauthorized = "UNAUTHORIZED"
    case invalidArgument = "INVALID_ARGUMENT"
    case daemonUnreachable = "DAEMON_UNREACHABLE"
    case notFound = "NOT_FOUND"
    case conflict = "CONFLICT"
    case internalError = "INTERNAL_ERROR"
}

/// Writing direction matching `flx_i18n::TextDirection`.
public enum TextDirection: String, FlxDecodeOnlyModel, Equatable, Sendable {
    case ltr
    case rtl
}

/// Routing mode matching `flx_core::RoutingMode`.
public enum RoutingMode: String, FlxDecodeOnlyModel, CaseIterable, Equatable, Sendable, Identifiable {
    case rule
    case global
    case direct

    public var id: String { rawValue }
}

/// Three-mode native macOS appearance preference (`system | light | dark`).
/// Legacy values (`midnight`, `warm-paper`, `high-contrast`) decode cleanly into `.dark` / `.light`.
/// Persisted strictly as `system | light | dark`, never overwritten by runtime-derived OS appearance.
public enum ThemePreference: String, FlxDecodeOnlyModel, CaseIterable, Equatable, Sendable, Identifiable {
    case system = "system"
    case light = "light"
    case dark = "dark"

    public var id: String { rawValue }

    /// Map current and legacy raw theme strings into the 3 standard appearance options.
    public static func fromLegacyRawValue(_ raw: String) -> ThemePreference? {
        switch _flxTrimLow(raw) {
        case "system":
            return .system
        case "light", "warm-paper":
            return .light
        case "dark", "midnight", "high-contrast":
            return .dark
        default:
            return nil
        }
    }

    #if !FLX_LEAN_RELEASE
    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        self = Self.fromLegacyRawValue(raw) ?? .system
    }
    #endif

    /// Resolve to `.light` or `.dark` without mutating a persisted `.system` preference.
    public func resolve(systemAppearance: EffectiveAppearance) -> SolidTheme {
        switch self {
        case .system:
            return systemAppearance == .dark ? .dark : .light
        case .light:
            return .light
        case .dark:
            return .dark
        }
    }
}

/// Two concrete Apple-native solid themes (`light | dark`).
/// Legacy solid theme wire values decode cleanly into `.light` or `.dark`.
public enum SolidTheme: String, FlxDecodeOnlyModel, CaseIterable, Equatable, Sendable, Identifiable {
    case light = "light"
    case dark = "dark"

    public var id: String { rawValue }

    public static func fromLegacyRawValue(_ raw: String) -> SolidTheme? {
        switch _flxTrimLow(raw) {
        case "light", "warm-paper":
            return .light
        case "dark", "midnight", "high-contrast":
            return .dark
        default:
            return nil
        }
    }

    #if !FLX_LEAN_RELEASE
    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        self = Self.fromLegacyRawValue(raw) ?? .light
    }
    #endif

    /// Underlying light/dark color scheme.
    public var colorScheme: EffectiveAppearance {
        self == .dark ? .dark : .light
    }
}

/// Runtime-derived OS color scheme (`light | dark`) used for resolving `.system` and native window chrome.
public enum EffectiveAppearance: String, FlxDecodeOnlyModel, Equatable, Sendable {
    case light
    case dark
}

/// JSON-RPC 2.0 request envelope sent over local 0600 UDS.
public struct RpcRequest: FlxDecodeOnlyModel, FlxTestEquatable {
    public let jsonrpc: String
    public let id: JSONValue
    public let method: String
    public let params: JSONValue
    public let token: String?
    public let locale: String?

    public init(
        id: Int64 = 1,
        method: String,
        params: JSONValue = .object([:]),
        token: String?,
        locale: String?
    ) {
        self.jsonrpc = "2.0"
        self.id = .int(id)
        self.method = method
        self.params = params
        self.token = token
        self.locale = locale
    }

    @inline(never)
    public func encodeJsonData() -> Data? {
        var obj: [String: JSONValue] = [
            "jsonrpc": .string(jsonrpc),
            "id": id,
            "method": .string(method),
            "params": params
        ]
        if let token { obj["token"] = .string(token) }
        if let locale { obj["locale"] = .string(locale) }
        return JSONValue.object(obj).encodeJsonData()
    }

    #if !FLX_LEAN_RELEASE
    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: FlxKey.self)
        try c.encode(jsonrpc, forKey: FlxKey("jsonrpc"))
        try c.encode(id, forKey: FlxKey("id"))
        try c.encode(method, forKey: FlxKey("method"))
        try c.encode(params, forKey: FlxKey("params"))
        try c.encodeIfPresent(token, forKey: FlxKey("token"))
        try c.encodeIfPresent(locale, forKey: FlxKey("locale"))
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        jsonrpc = try c.req("jsonrpc"); id = try c.req("id"); method = try c.req("method")
        params = try c.req("params"); token = try c.opt("token"); locale = try c.opt("locale")
    }
    #endif
}

/// Dual-layer response envelope returned by `flx-daemon`.
/// Machine-stable layer: `ok`, `code`, `stepId`, `retryable`, `facts`, `activeLocale`, `direction`, `messageKey`, `params`.
/// Human presentation layer: `message`, `nextAction`, `diagnostic`.
public struct ResponseEnvelope: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable {
    public let ok: Bool
    public let code: ResponseCode
    public let stepId: String?
    public let retryable: Bool
    public let facts: JSONValue
    public let activeLocale: String
    public let direction: TextDirection
    public let messageKey: String
    public let params: [String: String]
    public let message: String
    public let nextAction: String?
    public let diagnostic: String?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let p = d.strMap("params") else { return nil }
        ok = d.reqBool("ok"); code = d.reqEnum("code", ResponseCode.self, .ok)
        stepId = d.optStr("step_id"); retryable = d.reqBool("retryable")
        facts = d.reqJson("facts"); activeLocale = d.reqStr("active_locale")
        direction = d.reqEnum("direction", TextDirection.self, .ltr)
        messageKey = d.reqStr("message_key"); params = p; message = d.reqStr("message")
        nextAction = d.optStr("next_action"); diagnostic = d.optStr("diagnostic")
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case ok, code, stepId = "step_id", retryable, facts, activeLocale = "active_locale"
        case direction, messageKey = "message_key", params, message, nextAction = "next_action", diagnostic
    }

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        ok = d.reqBool("ok"); code = d.req("code", .ok); stepId = d.optStr("step_id")
        retryable = d.reqBool("retryable"); facts = d.reqJson("facts")
        activeLocale = d.reqStr("active_locale"); direction = d.req("direction", .ltr)
        messageKey = d.reqStr("message_key"); params = d.req("params", [:])
        message = d.reqStr("message"); nextAction = d.optStr("next_action"); diagnostic = d.optStr("diagnostic")
        try d.finish()
    }
    #endif

    public init(
        ok: Bool, code: ResponseCode, stepId: String?, retryable: Bool, facts: JSONValue,
        activeLocale: String, direction: TextDirection, messageKey: String, params: [String: String],
        message: String, nextAction: String?, diagnostic: String?
    ) {
        self.ok = ok; self.code = code; self.stepId = stepId; self.retryable = retryable
        self.facts = facts; self.activeLocale = activeLocale; self.direction = direction
        self.messageKey = messageKey; self.params = params; self.message = message
        self.nextAction = nextAction; self.diagnostic = diagnostic
    }
}

/// JSON-RPC 2.0 response wrapper matching `flx_daemon::protocol::RpcResponse`.
public struct RpcResponse: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable {
    public let jsonrpc: String
    public let id: JSONValue
    public let result: ResponseEnvelope

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let res = d.reqObj("result", ResponseEnvelope.self) else { return nil }
        jsonrpc = d.reqStr("jsonrpc"); id = d.reqJson("id"); result = res
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        jsonrpc = try c.req("jsonrpc"); id = try c.req("id"); result = try c.req("result")
    }

    public init(jsonrpc: String, id: JSONValue, result: ResponseEnvelope) {
        self.jsonrpc = jsonrpc; self.id = id; self.result = result
    }
    #endif
}

/// Localized triplet returned inside diagnostic steps & advice.
public struct LocalizedTriplet: FlxJsonDecodable, FlxTestEquatable {
    public let key: String
    public let params: [String: String]
    public let localized: String

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let p = d.strMap("params") else { return nil }
        key = d.reqStr("key"); params = p; localized = d.reqStr("localized")
        guard d.ok else { return nil }
    }

    public init(key: String, params: [String: String] = [:], localized: String) {
        self.key = key
        self.params = params
        self.localized = localized
    }
}
#if !FLX_LEAN_RELEASE
extension LocalizedTriplet: Encodable {}
#endif
