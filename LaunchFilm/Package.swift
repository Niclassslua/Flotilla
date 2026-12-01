// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "LaunchFilm",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "FilmKit", targets: ["FilmKit"]),
        .executable(name: "film", targets: ["film"]),
    ],
    dependencies: [
        .package(path: "../Packages/DesignSystem"),
        .package(path: "../Packages/SessionKit"),
    ],
    targets: [
        .target(
            name: "FilmKit",
            dependencies: ["DesignSystem", "SessionKit"],
            // Captured from the iPhone companion's demo mode in the iOS Simulator (see README).
            resources: [.copy("Resources")]
        ),
        .executableTarget(
            name: "film",
            dependencies: ["FilmKit"]
        ),
    ]
)
