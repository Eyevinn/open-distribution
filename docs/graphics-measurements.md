# Cost of rendering OGraf in CEF

Measured 2026-12-29: gstcefsrc f98d445, CEF 158, Ubuntu 26.04 arm64 in Docker on Apple Silicon,
**software rendering, no GPU**. `cefsrc` into `fakesink` only, so no upload or blending is included.
CPU is the whole container over 10 s. Graphics at 1920x1080, at most 50 frames per second.

| Graphic | Frames/s | CPU cores, straight alpha | CPU cores, premultiplied |
|---|---|---|---|
| Static | 0 (2 frames at start) | 0.00 | 0.00 |
| Small spinner, 120 px | 50 | 0.32 | 0.26 |
| Translucent full frame fade | 50 | 0.38 | 0.38 |

- A static graphic produces no frames, so the layer is uploaded once and kept.
- Every emitted frame is the full 8.3 MB, even when only a small part moves: about 415 MB/s at
  50 frames per second if uploaded whole. The upload cost is not measured.
- `cefsrc` emits straight alpha by default (`unpremultiply=true`), which both compositors expect.
