#!/usr/bin/env bash
# Verifies that the test-l3 OGraf graphic is burned into a received stream: an opaque red box at
# (100,100 200x100) and nothing but picture above it. Needs ffmpeg.
set -euo pipefail
pixel() { # file x y -> "r g b"
  ffmpeg -v error -ss 8 -i "$1" -frames:v 1 -vf "crop=2:2:$2:$3,format=rgb24" -f rawvideo - | head -c 3 | od -An -tu1 | xargs
}
read -r r g b <<<"$(pixel "$1" 200 150)"
echo "box pixel: $r $g $b"
[ "$r" -gt 220 ] && [ "$g" -lt 40 ] && [ "$b" -lt 40 ]
read -r r g b <<<"$(pixel "$1" 640 40)"
echo "background pixel: $r $g $b"
! { [ "$r" -gt 220 ] && [ "$g" -lt 40 ] && [ "$b" -lt 40 ]; }
