#!/bin/bash
# Runs inside od-spike-cef. Usage: measure.sh <name> <query-suffix> <unpremultiply>
set -u
NAME=$1 QUERY=$2 UNPRE=$3
export GST_CEF_CHROME_EXTRA_FLAGS="no-sandbox,disable-gpu,disable-gpu-compositing,use-gl=disabled,disable-dev-shm-usage"
export GST_CEF_LOG_SEVERITY=warning
Xvfb :99 -screen 0 1920x1080x24 >/dev/null 2>&1 & export DISPLAY=:99; sleep 2
URL="http://host.docker.internal:8765/host.html?manifest=templates/test-l3/test-l3.ograf.json$QUERY"
SRC=(cefsrc url="$URL" max-video-framerate=50/1 unpremultiply="$UNPRE" do-timestamp=true !
     video/x-raw,format=BGRA,width=1920,height=1080,framerate=0/1)

# Pass 1: keep the latest frame, for the pixel check.
timeout -s INT 12 gst-launch-1.0 -q "${SRC[@]}" ! multifilesink location=/out/$NAME.raw >/out/$NAME.err 2>&1

# Pass 2: count frames and CPU time over 10 s, after 10 s of warm-up.
stdbuf -oL gst-launch-1.0 -v "${SRC[@]}" ! fakesink silent=false sync=false >/tmp/frames.log 2>&1 &
PID=$!
sleep 10
f0=$(grep -c 'chain' /tmp/frames.log); c0=$(awk '/usage_usec/{print $2}' /sys/fs/cgroup/cpu.stat)
sleep 10
f1=$(grep -c 'chain' /tmp/frames.log); c1=$(awk '/usage_usec/{print $2}' /sys/fs/cgroup/cpu.stat)
alive=no; kill -0 $PID 2>/dev/null && alive=yes
echo "$NAME: $f1 frames since start, pipeline alive: $alive, CPU usec in window: $((c1-c0))"
kill -INT $PID; wait $PID 2>/dev/null
awk -v n="$NAME" -v f=$((f1-f0)) -v c=$((c1-c0)) 'BEGIN{printf "%s: %.1f frames/s, %.2f CPU cores\n", n, f/10, c/1e7}'
