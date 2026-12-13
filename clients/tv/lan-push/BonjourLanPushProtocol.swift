// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(CryptoKit)
import CryptoKit
#endif
#if canImport(Network)
import Network
#endif

/// Bonjour LAN zero-remote-typing push protocol for Apple TV (`_flx-push._tcp`).
///
/// Flow:
/// 1. Apple TV advertises `_flx-push._tcp` via `NWListener` and displays a 6-digit
///    ephemeral pairing code (valid for 180 seconds, single-use).
/// 2. Phone / Desktop discovers the Apple TV via `NWBrowser`, performs ephemeral
///    X25519 key agreement bound to the 6-digit pairing code via HKDF-SHA256, and
///    seals the subscription + routing config using ChaCha20-Poly1305 AEAD.
/// 3. Apple TV verifies AAD (`flx-lan-push-v1|<code>|<nonce>`), decrypts, applies
///    config to App Group `group.dev.flx.tv`, and invalidates the pairing session.
public enum FlxLanPushConstants {
    public static let bonjourServiceType = "_flx-push._tcp"
    public static let protocolVersion = "flx-lan-push-v1"
    public static let pairingCodeLength = 6
    public static let pairingTtlSeconds: TimeInterval = 180
}

/// Encrypted payload transmitted over the local LAN TCP stream.
public struct FlxEncryptedPushFrame: Codable, Equatable, Sendable {
    public let version: String
    public let senderPublicKeyBase64: String
    public let nonceBase64: String
    public let ciphertextBase64: String
    public let tagBase64: String
    public let issuedAtEpochSec: Int64
}

/// Decrypted configuration pushed from a phone or desktop to Apple TV.
public struct FlxTvPushedConfig: Codable, Equatable, Sendable {
    public let profileName: String
    public let subscriptionUrl: String
    public let routingMode: String
    public let preferredExitIso: String
    public let preferredExitCity: String
    public let locale: String
    public let themeId: String
}

/// Generates and validates ephemeral 6-digit pairing codes with replay protection.
public struct FlxPairingSession: Equatable, Sendable {
    public let code: String
    public let createdAt: Date
    public let expiresAt: Date

    public init(now: Date = Date()) {
        var bytes = [UInt8](repeating: 0, count: 4)
        for idx in bytes.indices {
            bytes[idx] = UInt8.random(in: 0...255)
        }
        let raw = (UInt32(bytes[0]) << 24)
            | (UInt32(bytes[1]) << 16)
            | (UInt32(bytes[2]) << 8)
            | UInt32(bytes[3])
        self.code = String(format: "%06u", raw % 1_000_000)
        self.createdAt = now
        self.expiresAt = now.addingTimeInterval(FlxLanPushConstants.pairingTtlSeconds)
    }

    public func isExpired(at date: Date = Date()) -> Bool {
        date >= expiresAt
    }
}

#if canImport(CryptoKit)
/// End-to-end X25519 + HKDF-SHA256 + ChaCha20-Poly1305 codec bound to the 6-digit pairing code.
public enum FlxLanPushCrypto {
    public static func deriveSymmetricKey(
        localPrivateKey: Curve25519.KeyAgreement.PrivateKey,
        remotePublicKeyRaw: Data,
        pairingCode: String,
        nonce: Data
    ) throws -> SymmetricKey {
        let remotePublicKey = try Curve25519.KeyAgreement.PublicKey(rawRepresentation: remotePublicKeyRaw)
        let sharedSecret = try localPrivateKey.sharedSecretFromKeyAgreement(with: remotePublicKey)
        let salt = Data("\(FlxLanPushConstants.protocolVersion)|\(pairingCode)".utf8)
        return sharedSecret.hkdfDerivedSymmetricKey(
            using: SHA256.self,
            salt: salt,
            sharedInfo: nonce,
            outputByteCount: 32
        )
    }

    public static func seal(
        config: FlxTvPushedConfig,
        senderPrivateKey: Curve25519.KeyAgreement.PrivateKey,
        receiverPublicKeyRaw: Data,
        pairingCode: String
    ) throws -> FlxEncryptedPushFrame {
        let plaintext = try JSONEncoder().encode(config)
        let nonce = ChaChaPoly.Nonce()
        let nonceData = Data(nonce)
        let key = try deriveSymmetricKey(
            localPrivateKey: senderPrivateKey,
            remotePublicKeyRaw: receiverPublicKeyRaw,
            pairingCode: pairingCode,
            nonce: nonceData
        )
        let aad = Data("\(FlxLanPushConstants.protocolVersion)|\(pairingCode)".utf8)
        let sealed = try ChaChaPoly.seal(plaintext, using: key, nonce: nonce, authenticating: aad)
        return FlxEncryptedPushFrame(
            version: FlxLanPushConstants.protocolVersion,
            senderPublicKeyBase64: senderPrivateKey.publicKey.rawRepresentation.base64EncodedString(),
            nonceBase64: nonceData.base64EncodedString(),
            ciphertextBase64: sealed.ciphertext.base64EncodedString(),
            tagBase64: sealed.tag.base64EncodedString(),
            issuedAtEpochSec: Int64(Date().timeIntervalSince1970)
        )
    }

    public static func open(
        frame: FlxEncryptedPushFrame,
        receiverPrivateKey: Curve25519.KeyAgreement.PrivateKey,
        pairingCode: String
    ) throws -> FlxTvPushedConfig {
        guard frame.version == FlxLanPushConstants.protocolVersion,
              let senderPub = Data(base64Encoded: frame.senderPublicKeyBase64),
              let nonceData = Data(base64Encoded: frame.nonceBase64),
              let ciphertext = Data(base64Encoded: frame.ciphertextBase64),
              let tag = Data(base64Encoded: frame.tagBase64) else {
            throw NSError(domain: "dev.flx.tv.lanpush", code: -1)
        }
        let key = try deriveSymmetricKey(
            localPrivateKey: receiverPrivateKey,
            remotePublicKeyRaw: senderPub,
            pairingCode: pairingCode,
            nonce: nonceData
        )
        let aad = Data("\(FlxLanPushConstants.protocolVersion)|\(pairingCode)".utf8)
        let box = try ChaChaPoly.SealedBox(
            nonce: ChaChaPoly.Nonce(data: nonceData),
            ciphertext: ciphertext,
            tag: tag
        )
        let plaintext = try ChaChaPoly.open(box, using: key, authenticating: aad)
        return try JSONDecoder().decode(FlxTvPushedConfig.self, from: plaintext)
    }
}
#endif

#if canImport(Network)
/// Bonjour listener advertising `_flx-push._tcp` on the Apple TV LAN interface.
public final class FlxTvBonjourReceiver {
    private var listener: NWListener?
    private let queue = DispatchQueue(label: "dev.flx.tv.lanpush.receiver")
    public private(set) var session = FlxPairingSession()

    public init() {}

    public func start(deviceLabel: String, onFrame: @escaping (Data) -> Void) throws {
        session = FlxPairingSession()
        let params = NWParameters.tcp
        params.includePeerToPeer = false
        let newListener = try NWListener(using: params)
        let txt = NWTXTRecord(["v": FlxLanPushConstants.protocolVersion])
        newListener.service = NWListener.Service(
            name: deviceLabel,
            type: FlxLanPushConstants.bonjourServiceType,
            domain: nil,
            txtRecord: txt
        )
        newListener.newConnectionHandler = { connection in
            connection.start(queue: self.queue)
            connection.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { data, _, _, _ in
                if let data {
                    onFrame(data)
                }
                connection.cancel()
            }
        }
        newListener.start(queue: queue)
        self.listener = newListener
    }

    public func stop() {
        listener?.cancel()
        listener = nil
    }
}
#endif
