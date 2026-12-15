// swift-tools-version: 5.9
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "FlxWatch",
    defaultLocalization: "en",
    platforms: [
        .watchOS(.v10),
        .macOS(.v14)
    ],
    products: [
        .library(name: "FlxWatchCore", targets: ["FlxWatchCore"]),
        .library(name: "FlxWatchApp", targets: ["FlxWatchApp"])
    ],
    targets: [
        .target(
            name: "FlxWatchCore",
            path: "Sources/FlxWatchCore"
        ),
        .target(
            name: "FlxWatchApp",
            dependencies: ["FlxWatchCore"],
            path: "Sources/FlxWatchApp"
        ),
        .testTarget(
            name: "FlxWatchTests",
            dependencies: ["FlxWatchCore"],
            path: "Tests/FlxWatchTests"
        )
    ]
)
