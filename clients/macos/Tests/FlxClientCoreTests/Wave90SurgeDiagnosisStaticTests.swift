// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class Wave90SurgeDiagnosisStaticTests: XCTestCase {
    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // 5. 12-locale copy parity & static redlines (<= 400 lines, 0 force unwraps, 0 .monospaced, Home 3-card & nav)
    @MainActor
    func testWave90TwelveLocaleCopyParityAndStaticRedlines() throws {
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"]
        let w90Keys = UiCopyCatalogWave90.allEnglishKeys
        XCTAssertEqual(w90Keys.count, 26, "Expected all 26 Wave 90C copy keys packed in FlxCopyBlob.c")

        let forbiddenTokens = ["surge", "clash", "mihomo", "shadowrocket", "sing-box", "v2ray", "tailscale", "daemon", "yaml"]
        let forbiddenWordPattern = try NSRegularExpression(pattern: #"\b(rpc|uds|mcp|json)\b"#, options: [.caseInsensitive])

        for key in w90Keys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc], params: ["pattern": "github.com", "count": "2"])
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
                XCTAssertNotEqual(val, key, "Fallback raw key for \(loc)[\(key)]")
                XCTAssertFalse(val.contains("{pattern}") || val.contains("{count}"), "Uninterpolated placeholder in \(loc)[\(key)]")
                XCTAssertFalse(val.contains("FLX"), "Brand must be lowercase flx in \(loc)[\(key)]")
                let low = val.lowercased()
                for bad in forbiddenTokens {
                    XCTAssertFalse(low.contains(bad), "Forbidden token '\(bad)' in \(loc)[\(key)]: \(val)")
                }
                let nsVal = val as NSString
                XCTAssertNil(forbiddenWordPattern.firstMatch(in: val, range: NSRange(location: 0, length: nsVal.length)), "Forbidden jargon in \(loc)[\(key)]: \(val)")
                for scalar in val.unicodeScalars {
                    let cp = scalar.value
                    XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp), "Forbidden emoji in \(loc)[\(key)]")
                }
            }
            for zh in ["zh-Hans", "zh-Hant"] {
                let raw = UiCopyCatalog.translate(key: key, chain: [zh])
                XCTAssertFalse(raw.contains("(") || raw.contains(")"), "Half-width parens in \(zh)[\(key)]: \(raw)")
                XCTAssertFalse(raw.contains(","), "Half-width comma in \(zh)[\(key)]: \(raw)")
                XCTAssertFalse(raw.contains("?"), "Half-width question mark in \(zh)[\(key)]: \(raw)")
            }
        }

        let root = macosRoot()
        let sourcesDir = root.appendingPathComponent("Sources")
        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
            XCTAssertLessThanOrEqual(lines.count, 400, "\(url.lastPathComponent) exceeds 400 lines (\(lines.count))")
            for (idx, line) in lines.enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                XCTAssertNil(
                    forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length)),
                    "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1): \(line)"
                )
            }
        }

        for rel in ["Sources/FlxMacApp/LiveConnDiagnosisViews.swift", "Sources/FlxMacApp/LiveConnectionsSheetView.swift"] {
            let src = try String(contentsOf: root.appendingPathComponent(rel), encoding: .utf8)
            XCTAssertFalse(src.contains(".monospaced"), "\(rel) must never use .monospaced")
        }

        // Home 3-card & left rail redlines untouched
        XCTAssertEqual(AppPage.sidebarPrimaryPages, [.home, .connect, .rules, .devices])
    }
}
