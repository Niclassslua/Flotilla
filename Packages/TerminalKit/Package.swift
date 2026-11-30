// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "TerminalKit",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "TerminalKit", targets: ["TerminalKit"])
    ],
    dependencies: [
        .package(path: "../ProcessKit"),
        .package(url: "https://github.com/migueldeicaza/SwiftTerm.git", from: "1.2.0")
    ],
    targets: [
        .target(
            name: "TerminalKit",
            dependencies: [
                "ProcessKit",
                .product(name: "SwiftTerm", package: "SwiftTerm")
            ]
        ),
        .testTarget(name: "TerminalKitTests", dependencies: ["TerminalKit", "ProcessKit"])
    ]
)
