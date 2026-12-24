// swift-tools-version: 6.0

import PackageDescription

let package = Package(
  name: "swift_meaning",
  platforms: [.macOS(.v13)],
  dependencies: [
    .package(url: "https://github.com/swiftlang/swift-syntax.git", exact: "603.0.0")
  ],
  targets: [
    .executableTarget(
      name: "swift_meaning",
      dependencies: [
        .product(name: "SwiftParser", package: "swift-syntax"),
        .product(name: "SwiftSyntax", package: "swift-syntax"),
      ]
    )
  ]
)
