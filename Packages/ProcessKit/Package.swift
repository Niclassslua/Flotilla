// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "ProcessKit",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "ProcessKit", targets: ["ProcessKit"])
    ],
    dependencies: [
        .package(path: "../FlotillaCore")
    ],
    targets: [
        .target(name: "ProcessKit", dependencies: ["FlotillaCore"])
    ]
)
