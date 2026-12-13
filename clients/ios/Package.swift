// swift-tools-version: 5.9
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "FlxIos",
    defaultLocalization: "en",
    platforms: [
        .iOS(.v17)
    ],
    products: [
        .library(name: "FlxIosCore", targets: ["FlxIosCore"]),
        .library(name: "FlxIosPacketTunnel", targets: ["FlxIosPacketTunnel"]),
        .library(name: "FlxIosApp", targets: ["FlxIosApp"])
    ],
    targets: [
        .systemLibrary(
            name: "CFlxCore",
            path: "Sources/CFlxCore"
        ),
        .target(
            name: "FlxIosCore",
            dependencies: ["CFlxCore"],
            path: "Sources/FlxIosCore"
        ),
        .target(
            name: "FlxIosPacketTunnel",
            dependencies: ["FlxIosCore", "CFlxCore"],
            path: "Sources/FlxIosPacketTunnel"
        ),
        .target(
            name: "FlxIosApp",
            dependencies: ["FlxIosCore"],
            path: "Sources/FlxIosApp"
        )
    ]
)
