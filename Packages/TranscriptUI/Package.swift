// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "TranscriptUI",
    platforms: [.macOS(.v15), .iOS(.v18)],
    products: [
        .library(name: "TranscriptUI", targets: ["TranscriptUI"])
    ],
    dependencies: [
        .package(path: "../SessionKit"),
        .package(path: "../CompanionKit"),
        .package(path: "../DesignSystem"),
        // Same requirement as project.yml, so SPM resolves a single copy.
        .package(url: "https://github.com/gonzalezreal/textual", from: "0.5.0")
    ],
    targets: [
        .target(
            name: "TranscriptUI",
            dependencies: [
                "SessionKit",
                "CompanionKit",
                "DesignSystem",
                .product(name: "Textual", package: "textual")
            ]
        )
    ]
)
