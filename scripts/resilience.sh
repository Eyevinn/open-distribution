#!/usr/bin/env bash
# Failure cases on one host: input lost and regained, one output with nobody listening, and a
# crashing graphics renderer. The healthy output must stay continuous through all of it.
set -euo pipefail
OUT=$1; shift
[ $# -gt 0 ] || set -- target/debug/open-distribution
mkdir -p "$OUT"; rm -f "$OUT"/*
PIDS=()
cleanup() { for p in "${PIDS[@]:-}"; do kill "$p" 2>/dev/null || true; done; wait 2>/dev/null || true; }
trap cleanup EXIT
SENDER=
send() { # an SRT listener source the service calls
  gst-launch-1.0 -q videotestsrc is-live=true pattern=ball ! video/x-raw,width=1280,height=720,framerate=25/1 \
    ! x264enc tune=zerolatency key-int-max=25 bitrate=2000 ! h264parse ! mux. \
    audiotestsrc is-live=true ! audio/x-raw,rate=48000,channels=2 ! avenc_aac ! aacparse ! mux. \
    mpegtsmux name=mux alignment=7 ! srtsink uri="srt://127.0.0.1:19000?mode=listener" wait-for-connection=false \
    >>"$OUT/sender.log" 2>&1 &
  SENDER=$!; PIDS+=($!)
}
gst-launch-1.0 -q -e srtsrc uri="srt://127.0.0.1:19001?mode=listener" ! filesink location="$OUT/out1.ts" >"$OUT/rx.log" 2>&1 &
PIDS+=($!)
send
env INPUT_URL=srt://127.0.0.1:19000 VIDEO_BACKEND=cpu VIDEO_FORMAT=1280x720@25 \
  OUTPUT1_URL=srt://127.0.0.1:19001 OUTPUT2_URL=srt://127.0.0.1:19999 \
  GRAPHICS_SOURCE=test CONTROL_API_TOKEN=smoke-token HTTP_PORT=18080 RENDERER_PORT=18090 \
  "$@" >"$OUT/service.log" 2>&1 &
SERVICE=$!; PIDS+=($!)
status() { curl -fsS -H "Authorization: Bearer smoke-token" http://127.0.0.1:18080/status; echo; }
sleep 10; echo "t=10 input up";        status | tee "$OUT/s1.json"
kill $SENDER; sleep 8;                 echo "t=18 input gone";   status | tee "$OUT/s2.json"
send; sleep 10;                        echo "t=28 input back";   status | tee "$OUT/s3.json"
pkill -9 -P $SERVICE -f graphics-host; sleep 1; echo "t=29 renderer killed"; status
sleep 8;                               echo "t=37 renderer back"; status
