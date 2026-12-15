// swift-tools-version: 5.9
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "FlxIos",
    defaultLocalization: "en",
    platforms: [
        .iOS(.v17),
        .macOS(.v14)
    ],
    products: [
        .library(name: "FlxIosModels", targets: ["FlxIosModels"]),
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
            name: "FlxIosModels",
            path: "Sources/FlxIosModels"
        ),
        .target(
            name: "FlxIosCore",
            dependencies: ["CFlxCore", "FlxIosModels"],
            path: "Sources/FlxIosCore"
        ),
        .target(
            name: "FlxIosPacketTunnel",
            dependencies: ["FlxIosCore", "CFlxCore"],
            path: "Sources/FlxIosPacketTunnel"
        ),
        .target(
            name: "FlxIosApp",
            dependencies: ["FlxIosCore", "FlxIosModels"],
            path: "Sources/FlxIosApp"
        ),
        .testTarget(
            name: "FlxIosTests",
            dependencies: ["FlxIosModels"],
            path: "Tests/FlxIosTests"
        )
    ]
)
