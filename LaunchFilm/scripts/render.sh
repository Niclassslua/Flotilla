#!/usr/bin/env bash
# Renders the film end to end: cues → soundtrack → motion-blurred picture (ProRes) → H.264 + AAC master.
#   scripts/render.sh                 full 2160p60 (4K) master
#   scripts/render.sh --preview       half resolution, no motion blur, for a quick look
#   SCORE=tide scripts/render.sh      pick the score: phase (default), sonar, tide, signal, keys
set -euo pipefail
cd "$(dirname "$0")/.."

scale=2
out=out/flotilla-launch.mp4
blur=""
if [[ "${1:-}" == "--preview" ]]; then
  scale=0.5
  out=out/preview.mp4
  blur="--preview"
fi

mkdir -p out
if [[ ! -x .venv/bin/python ]]; then
  python3 -m venv .venv
  .venv/bin/pip install -q numpy scipy soundfile pyloudnorm
fi

swift build -c release
film=.build/release/film

"$film" cues out/cues.json
.venv/bin/python scripts/soundtrack.py out/cues.json out/soundtrack.wav "${SCORE:-phase}"
scripts/render-picture.sh out/picture.mov "$scale" $blur

ffmpeg -loglevel error -y -i out/picture.mov -i out/soundtrack.wav \
  -map 0:v -map 1:a \
  -c:v libx264 -preset slow -crf 15 -tune film -pix_fmt yuv420p -profile:v high -level 5.2 \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 \
  -c:a aac -b:a 320k -movflags +faststart -shortest "$out"
ffmpeg -loglevel error -y -ss 94.6 -i "$out" -frames:v 1 out/poster.jpg
rm -f out/picture.mov # 1.4 GB of ProRes; the MP4 is the master
echo "wrote $out ($(du -h "$out" | cut -f1))"
