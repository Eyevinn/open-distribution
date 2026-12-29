#!/bin/sh
# Block entrypoint. Never prints environment values: secrets must not reach the logs.
set -eu

die() { echo "entrypoint: $*" >&2; exit 2; }

# A literal {{secrets.NAME}} means the platform did not find the secret.
for v in $(env | sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)=.*{{ *secrets\..*/\1/p'); do
  die "$v still contains an unresolved {{secrets.*}} reference"
done

case "${1:-}" in
  --version|gpu-check) exec /usr/local/bin/open-distribution "$@" ;;
esac

# CEF needs an X server even when rendering off screen. Restart it if it dies; the service restarts
# the renderer by itself and shows clean video meanwhile.
if [ "${GRAPHICS_SOURCE:-cef}" = cef ]; then
  export DISPLAY=:99
  # A scrubbed environment: this shell outlives the exec below and must not keep the secrets.
  env -i PATH="$PATH" sh -c '
    while true; do
      rm -f /tmp/.X99-lock /tmp/.X11-unix/X99
      Xvfb :99 -screen 0 64x64x24 -nolisten tcp >/dev/null 2>&1 || true
      echo "entrypoint: Xvfb exited, restarting" >&2
      sleep 1
    done
  ' &
fi

exec /usr/local/bin/open-distribution
