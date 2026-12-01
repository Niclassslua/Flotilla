// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "HooksKit",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "HooksKit", targets: ["HooksKit"])
    ],
    dependencies: [
        .package(path: "../SessionKit"),
        .package(path: "../ProcessKit"),
        .package(path: "../FlotillaCore"),
    ],
    targets: [
        .target(
            name: "HooksKit",
            dependencies: ["SessionKit", "ProcessKit", "FlotillaCore"]
        )
    ]
)
