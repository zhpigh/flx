// SPDX-License-Identifier: Apache-2.0

import CoreFoundation
import Foundation

/// Direct zero-reencode `JSONValue` decoding protocol replacing heavyweight `Decodable`
/// conformances, `JSONEncoder`/`JSONDecoder` roundtrips, and DWARF `__eh_frame` landing pads.
public protocol FlxJsonDecodable {
    init?(json: JSONValue)
}

extension JSONValue: FlxJsonDecodable {
    @inline(__always) public init?(json: JSONValue) { self = json }
}

@inline(never)
public func _flxRunTask(_ op: @escaping @MainActor () async -> Void) {
    Task { await op() }
}

public extension JSONValue {
    @inline(never)
    static func fromFoundation(_ raw: Any) -> JSONValue {
        if raw is NSNull { return .null }
        if let s = raw as? String { return .string(s) }
        if let n = raw as? NSNumber {
            if CFGetTypeID(n) == CFBooleanGetTypeID() { return .bool(n.boolValue) }
            let t = n.objCType.pointee
            if t == 100 || t == 102 { return .double(n.doubleValue) } // 'd' / 'f'
            return .int(n.int64Value)
        }
        if let arr = raw as? [Any] { return .array(arr.map(fromFoundation)) }
        if let dict = raw as? [String: Any] {
            var out: [String: JSONValue] = [:]
            out.reserveCapacity(dict.count)
            for (k, v) in dict { out[k] = fromFoundation(v) }
            return .object(out)
        }
        return .null
    }

    @inline(never)
    func toFoundation() -> Any {
        switch self {
        case .null: return NSNull()
        case .bool(let b): return b
        case .int(let i): return i
        case .double(let d): return d
        case .string(let s): return s
        case .array(let a): return a.map { $0.toFoundation() }
        case .object(let d):
            var out: [String: Any] = [:]
            out.reserveCapacity(d.count)
            for (k, v) in d { out[k] = v.toFoundation() }
            return out
        }
    }

    @inline(never)
    static func parseJsonData(_ data: Data) -> JSONValue? {
        guard let obj = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) else {
            return nil
        }
        return fromFoundation(obj)
    }

    @inline(never)
    func encodeJsonData() -> Data? {
        let obj = toFoundation()
        guard JSONSerialization.isValidJSONObject(obj) else { return nil }
        return try? JSONSerialization.data(withJSONObject: obj, options: [])
    }
}

extension Array: FlxJsonDecodable where Element: FlxJsonDecodable {
    @inline(never)
    public init?(json: JSONValue) {
        guard case .array(let a) = json else { return nil }
        var out: [Element] = []
        out.reserveCapacity(a.count)
        for el in a {
            guard let item = Element(json: el) else { return nil }
            out.append(item)
        }
        self = out
    }
}

extension Dictionary: FlxJsonDecodable where Key == String, Value: FlxJsonDecodable {
    @inline(never)
    public init?(json: JSONValue) {
        guard case .object(let d) = json else { return nil }
        var out: [String: Value] = [:]
        out.reserveCapacity(d.count)
        for (k, v) in d {
            guard let item = Value(json: v) else { return nil }
            out[k] = item
        }
        self = out
    }
}

/// Non-throwing keyed reader over a `JSONValue.object` dictionary.
public struct FlxJsonBox {
    public let o: [String: JSONValue]
    public var ok: Bool = true

    @inline(never)
    public init?(_ v: JSONValue) {
        guard case .object(let d) = v else { return nil }
        self.o = d
    }

    @inline(never) public mutating func reqStr(_ k: String) -> String {
        if case .string(let s) = o[k] { return s }
        ok = false; return ""
    }

    @inline(never) public mutating func reqBool(_ k: String) -> Bool {
        if case .bool(let b) = o[k] { return b }
        ok = false; return false
    }

    @inline(never) public mutating func reqU64(_ k: String) -> UInt64 {
        if let v = o[k]?.uint64Value { return v }
        ok = false; return 0
    }

    @inline(never) public mutating func reqU32(_ k: String) -> UInt32 {
        if let v = o[k]?.uint64Value, v <= UInt64(UInt32.max) { return UInt32(v) }
        ok = false; return 0
    }

    @inline(never) public mutating func reqU16(_ k: String) -> UInt16 {
        if let v = o[k]?.uint64Value, v <= UInt64(UInt16.max) { return UInt16(v) }
        ok = false; return 0
    }

    @inline(never) public mutating func reqInt(_ k: String) -> Int {
        if let v = optInt(k) { return v }
        ok = false; return 0
    }

    @inline(never) public mutating func reqI64(_ k: String) -> Int64 {
        if case .int(let i) = o[k] { return i }
        ok = false; return 0
    }

    @inline(never) public mutating func reqDbl(_ k: String) -> Double {
        if let v = optDbl(k) { return v }
        ok = false; return 0
    }

    @inline(never) public mutating func reqArr(_ k: String) -> [String] {
        guard case .array(let a) = o[k] else { ok = false; return [] }
        var out: [String] = []
        out.reserveCapacity(a.count)
        for el in a {
            guard case .string(let s) = el else { ok = false; return [] }
            out.append(s)
        }
        return out
    }

    @inline(never) public mutating func reqJson(_ k: String) -> JSONValue {
        if let v = o[k] { return v }
        ok = false; return .null
    }

    @inline(never) public mutating func reqObj<T: FlxJsonDecodable>(_ k: String, _ t: T.Type) -> T? {
        if let v = o[k], let r = T(json: v) { return r }
        ok = false; return nil
    }

    @inline(never) public mutating func reqList<T: FlxJsonDecodable>(_ k: String, _ t: T.Type) -> [T] {
        guard case .array(let a) = o[k] else { ok = false; return [] }
        var out: [T] = []
        out.reserveCapacity(a.count)
        for item in a {
            guard let el = T(json: item) else { ok = false; return [] }
            out.append(el)
        }
        return out
    }

    @inline(never) public mutating func reqEnum<E: RawRepresentable>(_ k: String, _ t: E.Type, _ fallback: E) -> E where E.RawValue == String {
        if let s = o[k]?.stringValue, let e = E(rawValue: s) { return e }
        ok = false; return fallback
    }

    @inline(never) public func optStr(_ k: String) -> String? { o[k]?.stringValue }
    @inline(never) public func optBool(_ k: String) -> Bool? { o[k]?.boolValue }
    @inline(never) public func optU64(_ k: String) -> UInt64? { o[k]?.uint64Value }

    @inline(never) public func optU32(_ k: String) -> UInt32? {
        guard let v = o[k]?.uint64Value, v <= UInt64(UInt32.max) else { return nil }
        return UInt32(v)
    }

    @inline(never) public func optU16(_ k: String) -> UInt16? {
        guard let v = o[k]?.uint64Value, v <= UInt64(UInt16.max) else { return nil }
        return UInt16(v)
    }

    @inline(never) public func optInt(_ k: String) -> Int? {
        if case .int(let i) = o[k] { return Int(i) }
        if case .double(let d) = o[k], d.isFinite { return Int(d) }
        return nil
    }

    @inline(never) public func optDbl(_ k: String) -> Double? {
        if case .double(let d) = o[k] { return d }
        if case .int(let i) = o[k] { return Double(i) }
        return nil
    }

    @inline(never) public func str(_ k: String, _ def: String = "") -> String { o[k]?.stringValue ?? def }
    @inline(never) public func flag(_ k: String, _ def: Bool = false) -> Bool { o[k]?.boolValue ?? def }
    @inline(never) public func u64(_ k: String, _ def: UInt64 = 0) -> UInt64 { o[k]?.uint64Value ?? def }
    @inline(never) public func u32(_ k: String, _ def: UInt32 = 0) -> UInt32 { optU32(k) ?? def }
    @inline(never) public func i64(_ k: String, _ def: Int64 = 0) -> Int64 { if case .int(let i) = o[k] { return i }; return def }
    @inline(never) public func int(_ k: String, _ def: Int = 0) -> Int { optInt(k) ?? def }
    @inline(never) public func dbl(_ k: String, _ def: Double = 0) -> Double { optDbl(k) ?? def }

    @inline(never) public func arr(_ k: String) -> [String] {
        guard case .array(let a) = o[k] else { return [] }
        return a.compactMap(\.stringValue)
    }

    @inline(never) public func optArr(_ k: String) -> [String]? {
        guard case .array(let a) = o[k] else { return nil }
        return a.compactMap(\.stringValue)
    }

    @inline(never) public func strMap(_ k: String) -> [String: String]? {
        guard case .object(let d) = o[k] else { return nil }
        var out: [String: String] = [:]
        out.reserveCapacity(d.count)
        for (dk, dv) in d { if let s = dv.stringValue { out[dk] = s } }
        return out
    }

    @inline(never) public func optObj<T: FlxJsonDecodable>(_ k: String, _ t: T.Type) -> T? {
        o[k].flatMap { T(json: $0) }
    }

    @inline(never) public func list<T: FlxJsonDecodable>(_ k: String, _ t: T.Type) -> [T] {
        guard case .array(let a) = o[k] else { return [] }
        return a.compactMap { T(json: $0) }
    }

    @inline(never) public func objMap<T: FlxJsonDecodable>(_ k: String, _ t: T.Type) -> [String: T] {
        guard case .object(let d) = o[k] else { return [:] }
        var out: [String: T] = [:]
        out.reserveCapacity(d.count)
        for (dk, dv) in d { if let el = T(json: dv) { out[dk] = el } }
        return out
    }

    @inline(never) public func optEnum<E: RawRepresentable>(_ k: String, _ t: E.Type) -> E? where E.RawValue == String {
        o[k]?.stringValue.flatMap(E.init(rawValue:))
    }

    @inline(never) public func enumVal<E: RawRepresentable>(_ k: String, _ def: E) -> E where E.RawValue == String {
        o[k]?.stringValue.flatMap(E.init(rawValue:)) ?? def
    }
}

/// Shared non-generic string/collection helpers eliminating hundreds of `StringProtocol` witness calls
/// and heavyweight `one-time initialization function` Set/Array literal builders across `FlxClientCore` & `FlxMacApp`.
@inline(never)
public func _flxTrim(_ raw: String?) -> String {
    (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
}

@inline(never)
public func _flxLow(_ raw: String) -> String {
    raw.lowercased()
}

@inline(never)
public func _flxTrimLow(_ raw: String?) -> String {
    (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
}

@inline(never)
public func _flxEqI(_ a: String?, _ b: String?) -> Bool {
    guard let a, let b else { return a == nil && b == nil }
    return a.caseInsensitiveCompare(b) == .orderedSame
}

@inline(never)
public func _flxArr(_ csv: String) -> [String] {
    csv.split(separator: ",").map(String.init)
}

@inline(never)
public func _flxSet(_ csv: String) -> Set<String> {
    Set(csv.split(separator: ",").map(String.init))
}
