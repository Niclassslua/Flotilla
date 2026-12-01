// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "PersistenceKit",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "PersistenceKit", targets: ["PersistenceKit"])
    ],
    dependencies: [
        .package(path: "../SessionKit"),
        .package(path: "../FlotillaCore"),
    ],
    targets: [
        .target(
            name: "PersistenceKit",
            dependencies: ["SessionKit", "FlotillaCore"]
        )
    ]
)
