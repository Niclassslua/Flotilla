// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "GitKit",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "GitKit", targets: ["GitKit"])
    ],
    dependencies: [
        .package(path: "../ProcessKit"),
        .package(path: "../FlotillaCore"),
    ],
    targets: [
        .target(name: "GitKit", dependencies: ["ProcessKit", "FlotillaCore"]),
        .testTarget(name: "GitKitShareTests", dependencies: ["GitKit", "ProcessKit"])
    ]
)
