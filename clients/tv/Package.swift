// swift-tools-version: 5.9
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "FlxTv",
    defaultLocalization: "en",
    platforms: [
        .tvOS(.v17)
    ],
    products: [
        .library(name: "FlxTvLanPush", targets: ["FlxTvLanPush"]),
        .library(name: "FlxTvApp", targets: ["FlxTvApp"])
    ],
    targets: [
        .target(
            name: "FlxTvLanPush",
            path: "lan-push"
        ),
        .target(
            name: "FlxTvApp",
            dependencies: ["FlxTvLanPush"],
            path: "tvos"
        )
    ]
)
