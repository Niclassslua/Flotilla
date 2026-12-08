#!/usr/bin/env bash
# Build the release binary and package a relocatable .tar.gz archive for any Linux distro.
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
output=${1:-"$repo/build/linux"}
manifest="$repo/core/flotilla-rune-mvp/Cargo.toml"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$manifest")
raw_arch=${2:-$(uname -m)}
case "$raw_arch" in
  arm64|aarch64) tar_arch=aarch64; stage_arch=arm64 ;;
  amd64|x86_64) tar_arch=x86_64; stage_arch=amd64 ;;
  *) echo "Unsupported tarball architecture: $raw_arch" >&2; exit 2 ;;
esac

bundle_name="flotilla-rune-${version}-linux-${tar_arch}"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
stage="$work/$bundle_name"
mkdir -p "$stage"

"$repo/Scripts/package-rune-stage.sh" "$stage" "" "$stage_arch"
# Tarballs are typically extracted without root, so keep chrome-sandbox non-SUID;
# Rune detects that at runtime and launches Electron with --no-sandbox.
chmod 0755 "$stage/lib/flotilla-rune/monaco/runtime/chrome-sandbox"

cat > "$stage/README.txt" <<EOF
Flotilla ($version, linux-$tar_arch)

Run directly from this directory:
  ./bin/flotilla-rune

Or install into ~/.local (preserving the bin/ and lib/ layout):
  cp -a bin lib share ~/.local/

Runtime requirements:
  git >= 2.43, tmux >= 3.4, gio (glib2), Vulkan driver (e.g. mesa-vulkan-drivers),
  libxkbcommon, fontconfig, freetype, X11/Wayland client libraries, and GTK3/NSS/ALSA
  for the embedded Monaco editor.
EOF

mkdir -p "$output"
tar -C "$work" --owner=0 --group=0 -czf "$output/${bundle_name}.tar.gz" "$bundle_name"
