#!/usr/bin/env bash
# Build all supported Linux packages (.deb, .rpm, .tar.gz) from a single release compile.
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
output=${1:-"$repo/build/linux"}
target=${CARGO_TARGET_DIR:-"$repo/core/target"}

cargo build --manifest-path "$repo/core/Cargo.toml" --locked --release \
  --target-dir "$target" -p flotilla-rune-mvp

export FLOTILLA_SKIP_CARGO_BUILD=1
"$repo/Scripts/package-rune-deb.sh" "$output"
"$repo/Scripts/package-rune-rpm.sh" "$output"
"$repo/Scripts/package-rune-tarball.sh" "$output"
ls -lh "$output"
