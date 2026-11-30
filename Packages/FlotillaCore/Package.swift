// swift-tools-version: 6.2
import PackageDescription

// The Rust core (`core/`) for the Mac app. `make core` builds
// FlotillaCoreFFI.xcframework and the UniFFI bindings in
// Sources/FlotillaCore/Generated; both are build outputs, not checked in.
// macOS only: the iOS companion must never link the core.
let package = Package(
    name: "FlotillaCore",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "FlotillaCore", targets: ["FlotillaCore"])
    ],
    dependencies: [
        .package(path: "../SessionKit"),
        .package(path: "../TranscriptKit"),
        // Test-only: parity tests compare the Rust ports against the Swift originals.
        .package(path: "../AgentKit"),
        .package(path: "../HooksKit"),
        .package(path: "../GitKit"),
    ],
    targets: [
        .binaryTarget(name: "FlotillaCoreFFI", path: "FlotillaCoreFFI.xcframework"),
        .target(name: "FlotillaCore", dependencies: ["FlotillaCoreFFI", "SessionKit", "TranscriptKit"]),
        .testTarget(name: "FlotillaCoreTests", dependencies: ["FlotillaCore", "SessionKit", "AgentKit", "HooksKit", "GitKit", "TranscriptKit"]),
    ]
)
