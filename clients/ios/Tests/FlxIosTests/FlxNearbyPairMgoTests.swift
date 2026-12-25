// SPDX-License-Identifier: Apache-2.0

import FlxIosModels
import XCTest

final class FlxNearbyPairMgoTests: XCTestCase {
    func testPairInputClassifierAndCopyAlignment() {
        XCTAssertEqual(FlxIosPairInputClassifier.detect("flx://pair?lan=personal&token=x"), .pairLink)
        XCTAssertEqual(FlxIosPairInputClassifier.detect("FLX-7R2N-K4X8"), .pairCode)
        XCTAssertEqual(FlxIosPairInputClassifier.detect("FLX-7R2N-K4X8")?.labelZh, "配对短码")
        XCTAssertEqual(FlxIosPairInputClassifier.detect("192.168.1.0/24"), .subnetCidr)
        XCTAssertEqual(FlxIosPairInputClassifier.detect("192.168.1.10:41642"), .lanIp)
    }

    func testMobileUiSpecAndRpcBuilders() {
        XCTAssertEqual(FlxIosMobileUiSpec.nearbyListMaxHeightPt, 116)
        XCTAssertEqual(FlxIosMobileUiSpec.dropdownFramePaddingPt, 5)
        XCTAssertEqual(FlxIosMobileUiSpec.dropdownSelectedRadiusPt, 6)
        XCTAssertFalse(FlxIosMobileUiSpec.dropdownScrimCoversStatusBar)
        XCTAssertFalse(FlxIosMobileUiSpec.dropdownScrimCoversNavBar)
        XCTAssertEqual(FlxIosMobileUiSpec.chevronSymbol(isExpanded: false), "chevron.right")
        XCTAssertEqual(FlxIosMobileUiSpec.chevronSymbol(isExpanded: true), "chevron.down")
        XCTAssertEqual(
            FlxIosMobileUiSpec.proxySecondLine(connected: false, downText: "1M", upText: "0.2M"),
            "当前不经过 flx 代理，全部流量直接连接"
        )
        XCTAssertTrue(FlxIosRpcBuilder.meshNearbyDiscover().contains("mesh.nearby_discover"))
        XCTAssertTrue(FlxIosRpcBuilder.meshSasCode(peerPubkeyHex: "abcd").contains("mesh.sas_code"))
        XCTAssertEqual(FlxIosPairHelpCategory.allCases.count, 5)
    }
}
