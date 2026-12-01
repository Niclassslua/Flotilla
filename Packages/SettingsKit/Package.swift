// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "SettingsKit",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "SettingsKit", targets: ["SettingsKit"])
    ],
    dependencies: [
        .package(path: "../FlotillaCore"),
    ],
    targets: [
        .target(
            name: "SettingsKit",
            dependencies: ["FlotillaCore"]
        )
    ]
)
