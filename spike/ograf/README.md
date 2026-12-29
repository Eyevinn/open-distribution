# Spike: OGraf rendering with alpha

Question: can an OGraf template be rendered to an alpha layer cheaply enough to burn in on the GPU?

## Run the host page
    cd spike/ograf/web
    python3 -m http.server 8765 --bind 127.0.0.1
    # http://127.0.0.1:8765/host.html?manifest=templates/test-l3/test-l3.ograf.json&data={"animate":true}

## Measure in gstcefsrc
    docker build -t od-spike-cef .
    mkdir -p out && python3 -m http.server 8765 --bind 127.0.0.1 --directory web &
    docker run --rm -v "$PWD/out:/out" -v "$PWD/measure.sh:/measure.sh:ro" od-spike-cef \
        /measure.sh static '' false          # <name> <extra query> <unpremultiply>
    python3 check_alpha.py out/static.raw

## Results (2026-12-29)
gstcefsrc f98d445, CEF 158, Ubuntu 26.04 arm64 in Docker on Apple Silicon, **software rendering,
no GPU**. cefsrc -> fakesink only: no upload, no blending. CPU is the whole container over 10 s.

| Graphic (1920x1080, max 50 fps) | Frames/s | CPU cores, straight | CPU cores, premultiplied |
|---|---|---|---|
| Static | 0 (2 frames at start) | 0.00 | 0.00 |
| Small spinner, 120 px | 50 | 0.32 | 0.26 |
| Translucent full-frame fade | 50 | 0.38 | 0.38 |

Alpha, 50% red over transparent: straight BGRA (0,0,255,128), premultiplied (0,0,128,128).
Transparent areas are (0,0,0,0), opaque red (0,0,255,255).

- A static graphic produces no frames: keep the last layer and upload it once.
- cefsrc advertises `framerate=0/1`; the compositor must not wait for a new layer per video frame.
- Each emitted frame is the full 8.3 MB, even when only the spinner moves: about 415 MB/s at 50 fps
  if uploaded whole. Upload cost is not measured.
- `unpremultiply` defaults to **true**. Set it to false if the GPU blend takes premultiplied alpha.
- `max-video-framerate` defaults to 30/1.
- D-Bus errors in the log are harmless here. The CEF sandbox is off; templates are untrusted, so
  isolation must be solved before production.

Not verified: GPU rendering, upload and blending on an NVIDIA node, amd64, complex templates
(GSAP, video, web fonts), update latency, long runs.

## Lessons from Strom (read from Eyevinn/strom, not reproduced here)
- cefsrc emits **premultiplied** alpha (test `cefsrc_emits_premultiplied_alpha`); the compositor must
  blend it as such.
- CEF needs an X server (Xvfb) even windowless (`docker/strom-full/cef-env.sh`).
- Software rendering needs `disable-gpu` **and** `use-gl=disabled`; the GPU mode is ANGLE over Vulkan.
- libcef can SIGILL when its arena passes 2 GiB; Strom preloads a mallinfo shim.
- Strom has an open issue (#2059): Xvfb crashes on NVIDIA L4 nodes.
- Newer gstcefsrc (commit c89c2ce) advertises `framerate=0/1`; a fixed-rate chain needs rate conversion.
- Chromium logs page console output at INFO; lower the log level or a looping page fills the disk.
- cefsrc grants camera/microphone requests; use fake devices for untrusted templates.
