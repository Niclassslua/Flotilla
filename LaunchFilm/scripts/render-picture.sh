#!/usr/bin/env bash
# Renders the picture in parallel: the frame range is cut into chunks, each rendered by its own
# `film render` process (SwiftUI's ImageRenderer is tied to one thread per process), then the
# chunks are joined losslessly. Every frame is a pure function of time, so the result is identical
# to a single-process render.
#   scripts/render-picture.sh <out.mov> <scale> [--variant NAME] [--preview]
#   JOBS=6 scripts/render-picture.sh …   processes at once (default: performance cores + half the rest)
set -euo pipefail
cd "$(dirname "$0")/.."
out="$1"; scale="$2"; shift 2
film=.build/release/film
total=$("$film" total "$@")
perf=$(sysctl -n hw.perflevel0.physicalcpu 2>/dev/null || sysctl -n hw.ncpu)
eff=$(sysctl -n hw.perflevel1.physicalcpu 2>/dev/null || echo 0)
jobs=${JOBS:-$((perf + eff / 2))}
# More chunks than processes, so a chunk landing on a slower core doesn't hold up the end.
chunks=$((jobs * 3))
size=$(((total + chunks - 1) / chunks))
dir=$(mktemp -d "${TMPDIR:-/tmp}/film-chunks.XXXXXX")
trap 'rm -rf "$dir"' EXIT
echo "rendering $total frames in $chunks chunks, $jobs at a time"
started=$(date +%s)
render_chunk() { # i from to
  "$film" render "$dir/$(printf %03d "$1").mov" --from "$2" --to "$3" --scale "$scale" ${extra[@]+"${extra[@]}"} > "$dir/$1.log" 2>&1 \
    || { echo "chunk $1 failed:"; cat "$dir/$1.log"; touch "$dir/failed"; return 1; }
  echo "  chunk $1 done (frames $2–$3)"
}
extra=("$@")
for ((i = 0; i < chunks; i++)); do
  from=$((i * size)); to=$(((i + 1) * size)); ((to > total)) && to=$total
  ((from >= to)) && continue
  # Keep at most $jobs chunks running (polling, since macOS's bash 3.2 has no `wait -n`).
  while (($(jobs -rp | wc -l) >= jobs)); do sleep 0.5; done
  render_chunk "$i" "$from" "$to" &
done
wait
[[ -e "$dir/failed" ]] && { echo "picture render failed"; exit 1; }
ls "$dir"/*.mov | sort | sed "s/^/file '/; s/$/'/" > "$dir/list.txt"
ffmpeg -loglevel error -y -f concat -safe 0 -i "$dir/list.txt" -c copy "$out"
echo "picture: $total frames in $(($(date +%s) - started))s → $out"
