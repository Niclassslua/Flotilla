#!/usr/bin/env bash
# Stage the Linux release binary, Monaco runtime, licenses, and desktop entry into a prefix.
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
stage=${1:?usage: package-rune-stage.sh STAGE_DIR [PREFIX] [ARCH]}
prefix=${2-usr}
raw_arch=${3:-}
if [[ -z "$raw_arch" ]]; then
  if command -v dpkg >/dev/null 2>&1; then
    raw_arch=$(dpkg --print-architecture)
  else
    raw_arch=$(uname -m)
  fi
fi

case "$raw_arch" in
  arm64|aarch64) arch=arm64 ;;
  amd64|x86_64) arch=amd64 ;;
  *) echo "Unsupported package architecture: $raw_arch" >&2; exit 2 ;;
esac

target=${CARGO_TARGET_DIR:-"$repo/core/target"}
if [[ "${FLOTILLA_SKIP_CARGO_BUILD:-0}" != "1" ]]; then
  cargo build --manifest-path "$repo/core/Cargo.toml" --locked --release \
    --target-dir "$target" -p flotilla-rune-mvp
fi

if [[ -n "$prefix" ]]; then
  dest="$stage/${prefix#/}"
else
  dest="$stage"
fi

install -Dsm755 "$target/release/flotilla-rune-mvp" "$dest/bin/flotilla-rune"
"$repo/Scripts/prepare-rune-monaco.sh" "$dest/lib/flotilla-rune/monaco" "$arch"
install -d "$dest/share/doc/flotilla-rune"
install -m644 "$repo/core/flotilla-rune-mvp/assets/"*-OFL.txt "$dest/share/doc/flotilla-rune/"
install -m644 "$repo/core/flotilla-rune-mvp/assets/lucide/LICENSE" "$dest/share/doc/flotilla-rune/Lucide-LICENSE"
# Docks ask for small sizes and don't fall back to the 512 px one (COSMIC shows a blank icon).
for size in 16 24 32 48 64 128 256 512; do
  install -Dm644 "$repo/core/flotilla-rune-mvp/assets/icon/$size.png" "$dest/share/icons/hicolor/${size}x${size}/apps/flotilla-rune.png"
done
install -d "$dest/share/applications"
cat > "$dest/share/applications/flotilla-rune.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Flotilla
Exec=flotilla-rune
Icon=flotilla-rune
StartupWMClass=flotilla-rune
Categories=Development;
Terminal=false
DESKTOP
