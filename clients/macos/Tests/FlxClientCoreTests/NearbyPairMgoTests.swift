// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import XCTest

final class NearbyPairMgoTests: XCTestCase {
    func testPairInputClassifierRecognizesAllFormatsWithNewCopy() {
        XCTAssertEqual(FlxPairInputClassifier.detect(""), nil)
        XCTAssertEqual(FlxPairInputClassifier.detect("flx://pair?lan=personal&token=abc"), .pairLink)
        XCTAssertEqual(FlxPairInputClassifier.detect("FLX-8K3P-Q7M2"), .pairCode)
        XCTAssertEqual(FlxPairInputClassifier.detect("FLX-8K3P-Q7M2")?.labelZh, "配对短码")
        XCTAssertEqual(FlxPairInputClassifier.detect("192.168.1.0/24"), .subnetCidr)
        XCTAssertEqual(FlxPairInputClassifier.detect("192.168.1.0/24")?.actionButtonZh, "配置子网")
        XCTAssertEqual(FlxPairInputClassifier.detect("192.168.1.42:41642"), .lanIp)
        XCTAssertEqual(FlxPairInputClassifier.detect("mac-mini.local"), .lanIp)
        XCTAssertEqual(FlxPairInputClassifier.detect("custom-token"), .generic)
    }

    func testHelpCategoriesAndBoundCommands() {
        XCTAssertEqual(FlxPairHelpCategory.allCases.count, 5)
        let link = "flx://pair?lan=personal&token=test123"
        XCTAssertTrue(FlxPairHelpCategory.cliInstallCommand(pairLink: link).contains(link))
        XCTAssertTrue(FlxPairHelpCategory.dockerCommand(pairLink: link).contains("docker run"))
        XCTAssertTrue(FlxPairHelpCategory.routerCommand(pairLink: link).contains("--advertise-lan"))
    }

    func testDecodeDiscoveredNearbyDeviceAndSasResult() {
        let devJson: JSONValue = .object([
            "node_id": .string("flx://peer/aaaa"),
            "device_name": .string("Study Mac mini"),
            "os_type": .string("macos"),
            "pubkey_hex": .string(String(repeating: "a", count: 64)),
            "pubkey_fingerprint": .string("sha256:1234"),
            "source_ip": .string("192.168.1.20"),
            "listen_port": .int(41642),
            "trusted": .bool(true),
            "discovery_source": .string("lan_multicast"),
            "sas_code": .string("482 917"),
            "last_seen_unix_ms": .int(1700000000000)
        ])
        let dev = DiscoveredNearbyDevice(json: devJson)
        XCTAssertNotNil(dev)
        XCTAssertEqual(dev?.deviceName, "Study Mac mini")
        XCTAssertEqual(dev?.trusted, true)
        XCTAssertEqual(dev?.sasCode, "482 917")

        let sasJson: JSONValue = .object([
            "sas_code": .string("482 917"),
            "local_pubkey_fingerprint": .string("sha256:local"),
            "peer_pubkey_fingerprint": .string("sha256:peer"),
            "peer_trusted": .bool(false),
            "confirmation_state": .string("awaiting_confirm")
        ])
        let sas = MeshSasCodeResult(json: sasJson)
        XCTAssertEqual(sas?.sasCode, "482 917")
        XCTAssertEqual(sas?.confirmationState, "awaiting_confirm")
    }
}
