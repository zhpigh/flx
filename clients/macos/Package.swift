// swift-tools-version: 5.9
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "FlxMacClient",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(
            name: "FlxClientCore",
            targets: ["FlxClientCore"]
        ),
        .executable(
            name: "FlxMacApp",
            targets: ["FlxMacApp"]
        )
    ],
    targets: [
        .target(
            name: "FlxCopyBlob",
            path: "Sources/FlxCopyBlob",
            publicHeadersPath: "include"
        ),
        .target(
            name: "FlxClientCore",
            dependencies: ["FlxCopyBlob"],
            path: "Sources/FlxClientCore"
        ),
        .executableTarget(
            name: "FlxMacApp",
            dependencies: ["FlxClientCore"],
            path: "Sources/FlxMacApp"
        ),
        .testTarget(
            name: "FlxClientCoreTests",
            dependencies: ["FlxClientCore"],
            path: "Tests/FlxClientCoreTests"
        )
    ]
)
