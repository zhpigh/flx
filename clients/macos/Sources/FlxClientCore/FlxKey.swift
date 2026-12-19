// SPDX-License-Identifier: Apache-2.0

import Foundation

#if !FLX_LEAN_RELEASE

/// Single shared `CodingKey` for `FlxClientCore` RPC response models, avoiding
/// dozens of per-struct `CodingKeys` enums and duplicate `KeyedDecodingContainer` specializations.
public struct FlxKey: CodingKey, Sendable {
    public let stringValue: String
    public var intValue: Int? { nil }

    public init(_ key: String) {
        self.stringValue = key
    }

    public init?(stringValue: String) {
        self.stringValue = stringValue
    }

    public init?(intValue: Int) {
        nil
    }
}

public extension KeyedDecodingContainer where Key == FlxKey {
    @inline(never)
    func req<T: Decodable>(_ key: String) throws -> T {
        try decode(T.self, forKey: FlxKey(key))
    }

    @inline(never) func req(_ key: String) throws -> String { try decode(String.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> Bool { try decode(Bool.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> UInt64 { try decode(UInt64.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> Int { try decode(Int.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> [String] { try decode([String].self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> UInt16 { try decode(UInt16.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> UInt32 { try decode(UInt32.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> Double { try decode(Double.self, forKey: FlxKey(key)) }
    @inline(never) func req(_ key: String) throws -> JSONValue { try decode(JSONValue.self, forKey: FlxKey(key)) }

    @inline(never)
    func opt<T: Decodable>(_ key: String) throws -> T? {
        try decodeIfPresent(T.self, forKey: FlxKey(key))
    }

    @inline(never) func opt(_ key: String) throws -> String? { try decodeIfPresent(String.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> Bool? { try decodeIfPresent(Bool.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> UInt64? { try decodeIfPresent(UInt64.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> Int? { try decodeIfPresent(Int.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> Double? { try decodeIfPresent(Double.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> [String]? { try decodeIfPresent([String].self, forKey: FlxKey(key)) }

    @inline(never)
    func u32(_ key: String, default fallback: UInt32 = 0) throws -> UInt32 {
        try decodeIfPresent(UInt32.self, forKey: FlxKey(key)) ?? fallback
    }

    @inline(never)
    func str(_ key: String, default fallback: String = "") throws -> String {
        try decodeIfPresent(String.self, forKey: FlxKey(key)) ?? fallback
    }

    @inline(never)
    func flag(_ key: String, default fallback: Bool = false) throws -> Bool {
        try decodeIfPresent(Bool.self, forKey: FlxKey(key)) ?? fallback
    }

    @inline(never)
    func u64(_ key: String, default fallback: UInt64 = 0) throws -> UInt64 {
        try decodeIfPresent(UInt64.self, forKey: FlxKey(key)) ?? fallback
    }

    @inline(never)
    func i64(_ key: String, default fallback: Int64 = 0) throws -> Int64 {
        try decodeIfPresent(Int64.self, forKey: FlxKey(key)) ?? fallback
    }

    @inline(never)
    func int(_ key: String, default fallback: Int = 0) throws -> Int {
        try decodeIfPresent(Int.self, forKey: FlxKey(key)) ?? fallback
    }

    @inline(never)
    func dbl(_ key: String, default fallback: Double = 0) throws -> Double {
        try decodeIfPresent(Double.self, forKey: FlxKey(key)) ?? fallback
    }
}

/// Deferred-error `KeyedDecodingContainer<FlxKey>` wrapper: collapses O(N^2) per-field `try`
/// ARC error-cleanup landing pads in multi-field `init(from:)` into a single `try d.finish()`.
public struct FlxDecodeBox {
    private let c: KeyedDecodingContainer<FlxKey>
    private var firstError: Error?

    @inline(never)
    public init(_ decoder: Decoder) throws {
        self.c = try decoder.container(keyedBy: FlxKey.self)
    }

    @inline(never)
    public mutating func req<T: Decodable>(_ key: String, _ fallback: T) -> T {
        do { return try c.decode(T.self, forKey: FlxKey(key)) }
        catch { if firstError == nil { firstError = error }; return fallback }
    }

    @inline(never) public mutating func reqStr(_ key: String) -> String { req(key, "") }
    @inline(never) public mutating func reqBool(_ key: String) -> Bool { req(key, false) }
    @inline(never) public mutating func reqU64(_ key: String) -> UInt64 { req(key, 0) }
    @inline(never) public mutating func reqU32(_ key: String) -> UInt32 { req(key, 0) }
    @inline(never) public mutating func reqU16(_ key: String) -> UInt16 { req(key, 0) }
    @inline(never) public mutating func reqInt(_ key: String) -> Int { req(key, 0) }
    @inline(never) public mutating func reqDbl(_ key: String) -> Double { req(key, 0) }
    @inline(never) public mutating func reqArr(_ key: String) -> [String] { req(key, []) }
    @inline(never) public mutating func reqJson(_ key: String) -> JSONValue { req(key, .null) }

    @inline(never) public func opt<T: Decodable>(_ key: String) -> T? { try? c.decodeIfPresent(T.self, forKey: FlxKey(key)) }
    @inline(never) public func optStr(_ key: String) -> String? { try? c.decodeIfPresent(String.self, forKey: FlxKey(key)) }
    @inline(never) public func optBool(_ key: String) -> Bool? { try? c.decodeIfPresent(Bool.self, forKey: FlxKey(key)) }
    @inline(never) public func optU64(_ key: String) -> UInt64? { try? c.decodeIfPresent(UInt64.self, forKey: FlxKey(key)) }
    @inline(never) public func optInt(_ key: String) -> Int? { try? c.decodeIfPresent(Int.self, forKey: FlxKey(key)) }
    @inline(never) public func optDbl(_ key: String) -> Double? { try? c.decodeIfPresent(Double.self, forKey: FlxKey(key)) }

    @inline(never) public func str(_ key: String, _ def: String = "") -> String { (try? c.decodeIfPresent(String.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func flag(_ key: String, _ def: Bool = false) -> Bool { (try? c.decodeIfPresent(Bool.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func u64(_ key: String, _ def: UInt64 = 0) -> UInt64 { (try? c.decodeIfPresent(UInt64.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func i64(_ key: String, _ def: Int64 = 0) -> Int64 { (try? c.decodeIfPresent(Int64.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func u32(_ key: String, _ def: UInt32 = 0) -> UInt32 { (try? c.decodeIfPresent(UInt32.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func int(_ key: String, _ def: Int = 0) -> Int { (try? c.decodeIfPresent(Int.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func dbl(_ key: String, _ def: Double = 0) -> Double { (try? c.decodeIfPresent(Double.self, forKey: FlxKey(key))) ?? def }
    @inline(never) public func arr(_ key: String) -> [String] { (try? c.decodeIfPresent([String].self, forKey: FlxKey(key))) ?? [] }

    @inline(never)
    public func finish() throws {
        if let err = firstError { throw err }
    }
}
#endif
