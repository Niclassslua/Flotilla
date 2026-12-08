#!/usr/bin/env bash
# Build the release on the oldest supported Ubuntu and package a .deb for that architecture.
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
output=${1:-"$repo/build/linux"}
manifest="$repo/core/flotilla-rune-mvp/Cargo.toml"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$manifest")
arch=$(dpkg --print-architecture)
case "$arch" in arm64|amd64) ;; *) echo "Unsupported package architecture: $arch" >&2; exit 2 ;; esac

stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
"$repo/Scripts/package-rune-stage.sh" "$stage" usr "$arch"

install -d "$stage/DEBIAN"
cat > "$stage/DEBIAN/control" <<CONTROL
Package: flotilla-rune
Version: $version
Architecture: $arch
Maintainer: Flotilla contributors
Section: devel
Priority: optional
Depends: git (>= 2.43), libglib2.0-bin, tmux (>= 3.4), libc6 (>= 2.39), libgcc-s1, libxkbcommon0, libfontconfig1, libfreetype6, libvulkan1, libwayland-client0, libx11-6, libxcursor1, libxi6, libxrandr2, libxkbcommon-x11-0, libgtk-3-0, libnss3, libatk-bridge2.0-0, libxss1, libxtst6, libgbm1, libasound2t64
Recommends: mesa-vulkan-drivers
Description: Desktop workspace for local coding agents
 Run and observe coding-agent sessions and their Git worktrees on Linux.
CONTROL

mkdir -p "$output"
dpkg-deb --root-owner-group --build "$stage" "$output/flotilla-rune_${version}_${arch}.deb"
