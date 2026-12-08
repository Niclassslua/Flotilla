#!/usr/bin/env bash
# Assemble the pinned offline Monaco editor and Electron offscreen host.
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
destination=${1:?usage: prepare-rune-monaco.sh DESTINATION}
if [[ -n "${2:-}" ]]; then
  arch=$2
elif command -v dpkg >/dev/null 2>&1; then
  arch=$(dpkg --print-architecture)
else
  arch=$(uname -m)
fi
version=45.2.3
monaco_version=0.45.0
case "$arch" in
  arm64|aarch64) electron_arch=arm64; electron_sha=397c060fd9da99ab72b78787d65545b432fcadf13ef6c96658e4f525692aae0f ;;
  amd64|x86_64) electron_arch=x64; electron_sha=a87fe741f6d121285117e574da6c9a2e65210d410123bbc04713b099add0263b ;;
  *) echo "Unsupported Monaco package architecture: $arch" >&2; exit 2 ;;
esac
mkdir -p "$(dirname -- "$destination")"
cache=${FLOTILLA_MONACO_CACHE:-"${XDG_CACHE_HOME:-$HOME/.cache}/flotilla-rune/monaco"}
mkdir -p "$cache" "$destination/app" "$destination/runtime"

electron_zip="$cache/electron-v$version-linux-$electron_arch.zip"
if [[ ! -f "$electron_zip" ]] || [[ $(sha256sum "$electron_zip" | cut -d' ' -f1) != "$electron_sha" ]]; then
  curl --fail --location --retry 3 "https://github.com/electron/electron/releases/download/v$version/electron-v$version-linux-$electron_arch.zip" -o "$electron_zip"
fi
actual_digest=$(sha256sum "$electron_zip" | cut -d' ' -f1)
[[ "$actual_digest" == "$electron_sha" ]] || { echo "Electron archive SHA-256 mismatch" >&2; exit 1; }

monaco_tgz="$cache/monaco-editor-$monaco_version.tgz"
monaco_sha=1aa02fd4319545377de0ae10faab957f75ae0060dcc7c09915950613f232c4ab
if [[ ! -f "$monaco_tgz" ]] || [[ $(sha256sum "$monaco_tgz" | cut -d' ' -f1) != "$monaco_sha" ]]; then
  curl --fail --location --retry 3 "https://registry.npmjs.org/monaco-editor/-/monaco-editor-$monaco_version.tgz" -o "$monaco_tgz"
fi
actual_digest=$(sha256sum "$monaco_tgz" | cut -d' ' -f1)
[[ "$actual_digest" == "$monaco_sha" ]] || { echo "Monaco archive SHA-256 mismatch" >&2; exit 1; }

stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/runtime"
python3 -m zipfile -e "$electron_zip" "$stage/runtime"
mkdir -p "$destination/runtime"
cp -a "$stage/runtime/." "$destination/runtime/"
# Keep only the English locale; Chromium otherwise adds more than 50 MiB.
find "$destination/runtime/locales" -type f ! -name en-US.pak -delete
chmod 755 "$destination/runtime/electron"
chmod 4755 "$destination/runtime/chrome-sandbox"
tar -xzf "$monaco_tgz" -C "$stage"
cp -a "$stage/package/min/vs" "$destination/app/vs"
cp "$repo/core/flotilla-rune-mvp/monaco/"{editor.html,editor.js,host.cjs,preload.cjs} "$destination/app/"
install -m 644 "$stage/package/LICENSE" "$destination/MONACO-LICENSE"
install -m 644 "$stage/runtime/LICENSE" "$destination/ELECTRON-LICENSE"
