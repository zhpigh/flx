// SPDX-License-Identifier: Apache-2.0

import Foundation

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

    @inline(never)
    func opt<T: Decodable>(_ key: String) throws -> T? {
        try decodeIfPresent(T.self, forKey: FlxKey(key))
    }

    @inline(never) func opt(_ key: String) throws -> String? { try decodeIfPresent(String.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> Bool? { try decodeIfPresent(Bool.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> UInt64? { try decodeIfPresent(UInt64.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> Int? { try decodeIfPresent(Int.self, forKey: FlxKey(key)) }
    @inline(never) func opt(_ key: String) throws -> [String]? { try decodeIfPresent([String].self, forKey: FlxKey(key)) }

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
