// swift-tools-version: 5.9
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "FlxTv",
    defaultLocalization: "en",
    platforms: [
        .tvOS(.v17),
        .macOS(.v14)
    ],
    products: [
        .library(name: "FlxTvLanPush", targets: ["FlxTvLanPush"]),
        .library(name: "FlxTvModels", targets: ["FlxTvModels"]),
        .library(name: "FlxTvApp", targets: ["FlxTvApp"])
    ],
    targets: [
        .systemLibrary(
            name: "CFlxCore",
            path: "CFlxCore"
        ),
        .target(
            name: "FlxTvLanPush",
            path: "lan-push"
        ),
        .target(
            name: "FlxTvModels",
            path: "models"
        ),
        .target(
            name: "FlxTvApp",
            dependencies: ["FlxTvLanPush", "FlxTvModels", "CFlxCore"],
            path: "tvos"
        ),
        .testTarget(
            name: "FlxTvTests",
            dependencies: ["FlxTvModels", "FlxTvLanPush"],
            path: "Tests/FlxTvTests"
        )
    ]
)
