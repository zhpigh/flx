// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxClientCore

final class Wave84CaptureCrossEndContractTests: XCTestCase {
    // Exact cross-end contract alignment with Wave 84A Rust daemon JSON schemas
    func testWave84DaemonSchemaCrossEndAlignment() throws {
        let daemonWaterfallFacts: JSONValue = .object([
            "state_version": .int(42),
            "capture_enabled": .bool(true),
            "https_decrypt_enabled": .bool(false),
            "privacy_bypass_enabled": .bool(true),
            "rewrite_rule_count": .int(1),
            "total_count": .int(2),
            "returned_count": .int(2),
            "offset": .int(0),
            "limit": .int(120),
            "has_more": .bool(false),
            "entries": .array([
                .object([
                    "id": .string("cap-000001"),
                    "started_at_ms": .int(1_734_567_890_000),
                    "method": .string("GET"),
                    "url": .string("https://api.example.com/v2/items?token=[REDACTED]"),
                    "host": .string("api.example.com"),
                    "scheme": .string("https"),
                    "status": .int(200),
                    "dns_ms": .int(3),
                    "connect_ms": .int(7),
                    "tls_ms": .int(11),
                    "ttfb_ms": .int(19),
                    "total_ms": .int(40),
                    "request_bytes": .int(64),
                    "response_bytes": .int(512),
                    "bytes": .int(576),
                    "decrypted": .bool(true),
                    "bypassed_reason": .null,
                    "rewritten": .bool(true),
                    "mocked": .bool(false),
                    "matched_rule_id": .string("rule-hdr-1")
                ]),
                .object([
                    "id": .string("cap-000002"),
                    "started_at_ms": .int(1_734_567_891_000),
                    "method": .string("CONNECT"),
                    "url": .string("https://custom.internal.corp/vault"),
                    "host": .string("custom.internal.corp"),
                    "scheme": .string("https"),
                    "status": .null,
                    "bypassed_reason": .string("custom_bypass_list"),
                    "rewritten": .bool(false),
                    "mocked": .bool(false),
                    "matched_rule_id": .null
                ])
            ])
        ])
        let snap = try XCTUnwrap(CaptureWaterfallSnapshot.decode(from: daemonWaterfallFacts))
        XCTAssertEqual(snap.entries.count, 2)
        XCTAssertEqual(snap.entries[0].path, "/v2/items")
        XCTAssertEqual(snap.entries[0].rewriteRuleName, "rule-hdr-1")
        XCTAssertEqual(snap.entries[0].statusCode, 200)
        XCTAssertFalse(snap.entries[0].privacyBypassed)
        XCTAssertTrue(snap.entries[0].canReplay)

        XCTAssertEqual(snap.entries[1].path, "/vault")
        XCTAssertTrue(snap.entries[1].privacyBypassed)
        XCTAssertEqual(snap.entries[1].privacyReason, "custom_bypass_list")
        XCTAssertFalse(snap.entries[1].canReplay)

        let daemonReplayFacts: JSONValue = .object([
            "state_version": .int(43),
            "source_entry_id": .string("cap-000001"),
            "replay_entry_id": .string("cap-000003"),
            "status": .int(204),
            "total_ms": .int(27)
        ])
        let replay = CaptureReplayResult.decode(from: daemonReplayFacts, fallbackSourceId: "fallback")
        XCTAssertEqual(replay.sourceId, "cap-000001")
        XCTAssertEqual(replay.replayedId, "cap-000003")
        XCTAssertEqual(replay.statusCode, 204)
        XCTAssertEqual(replay.durationMs, 27)

        let harParams = Wave84CaptureRpcParams.exportHar(query: "api.example.com", limit: 50)
        XCTAssertEqual(harParams["host"], .string("api.example.com"))
        XCTAssertEqual(harParams["limit"]?.uint64Value, 50)
        XCTAssertNil(harParams["redact"])
        XCTAssertNil(harParams["query"])
    }
}
