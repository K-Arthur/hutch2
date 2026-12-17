// swift-tools-version:5.5
// The iOS side is code-complete in S3.3 and waits for a Mac to build and
// verify on a real device. Tauri adds the Tauri package beside this manifest.

import PackageDescription

let package = Package(
    name: "tauri-plugin-hutch-secure-storage",
    platforms: [
        .macOS(.v10_13),
        .iOS(.v15),
    ],
    products: [
        .library(
            name: "tauri-plugin-hutch-secure-storage",
            type: .static,
            targets: ["tauri-plugin-hutch-secure-storage"]),
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api")
    ],
    targets: [
        .target(
            name: "tauri-plugin-hutch-secure-storage",
            dependencies: [
                .byName(name: "Tauri")
            ],
            path: "Sources")
    ]
)
