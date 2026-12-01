#!/usr/bin/env bash
# Renders one of the alternate cuts: cues → its score → motion-blurred picture → MP4. The default scale
# makes a quick 720p test of a 16:9 cut; the 9:16 one is made for phones at 1080 × 1920 (scale 1).
#   scripts/render-variant.sh terminal|onetake|split|armada|pulse|hardcut [scale]
#   scripts/render-variant.sh vertical 1
set -euo pipefail
cd "$(dirname "$0")/.."
v="$1"
scale="${2:-0.6667}"
film=.build/release/film
mkdir -p out
if [[ ! -x .venv/bin/python ]]; then
  python3 -m venv .venv
  .venv/bin/pip install -q numpy scipy soundfile pyloudnorm
fi
size=$("$film" size --variant "$v"); w=${size%x*}; h=${size#*x}
w=$(printf '%.0f' "$(echo "$w * $scale" | bc -l)"); h=$(printf '%.0f' "$(echo "$h * $scale" | bc -l)")
if ((h > w)); then label="${w}x${h}"; else label="${h}p"; fi
out="out/variant-$v-$label.mp4"
"$film" cues "out/cues-$v.json" --variant "$v"
.venv/bin/python scripts/soundtrack.py "out/cues-$v.json" "out/score-v-$v.wav" "v-$v"
scripts/render-picture.sh "out/picture-$v.mov" "$scale" --variant "$v"
ffmpeg -loglevel error -y -i "out/picture-$v.mov" -i "out/score-v-$v.wav" -map 0:v -map 1:a \
  -c:v libx264 -preset medium -crf 18 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 \
  -c:a aac -b:a 256k -movflags +faststart -shortest "$out"
rm -f "out/picture-$v.mov"
echo "wrote $out ($(du -h "$out" | cut -f1))"
