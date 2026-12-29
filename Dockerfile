# Open Distribution as a Liivo/OSC block. One image, non-root, no secrets baked in.
# The NVIDIA driver libraries (CUDA, NVDEC, NVENC) are not in the image: the container runtime on a
# GPU node provides them.
ARG GSTCEFSRC_REF=f98d445d0393115c2663cf228dd887b86880d5b8

FROM ubuntu:26.04 AS cef
ARG GSTCEFSRC_REF
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential cmake ninja-build pkg-config git ca-certificates curl bzip2 \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libglib2.0-dev \
    libgtk-3-dev libnss3-dev libnspr4-dev libasound2-dev libdbus-1-dev libcups2-dev libgbm-dev \
    libdrm-dev libxkbcommon-dev libatk1.0-dev libatk-bridge2.0-dev libatspi2.0-dev libxcomposite-dev \
    libxdamage-dev libxrandr-dev libxfixes-dev libexpat1-dev libpango1.0-dev libcairo2-dev libudev-dev
WORKDIR /src
RUN git init . && git fetch --depth 1 https://github.com/centricular/gstcefsrc.git "$GSTCEFSRC_REF" \
    && git checkout FETCH_HEAD
# CMake downloads the CEF version upstream pins. Keep only the stripped result in the layer.
RUN cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -S . -B build && cmake --build build \
    && strip --strip-unneeded build/Release/*.so* && mv build/Release /out && rm -rf /src/build /src/third_party

FROM ubuntu:26.04 AS build
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential pkg-config ca-certificates cargo rustc \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM ubuntu:26.04
ENV DEBIAN_FRONTEND=noninteractive
# multiverse: NVRTC, which GStreamer uses to compile its CUDA kernels at run time.
RUN sed -i 's/^Components:.*/Components: main universe multiverse restricted/' /etc/apt/sources.list.d/ubuntu.sources \
    && apt-get update && apt-get install -y --no-install-recommends \
    gstreamer1.0-tools gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
    gstreamer1.0-plugins-ugly gstreamer1.0-libav libsrt1.5-openssl libnvrtc12 \
    xvfb xauth ca-certificates curl tini fonts-dejavu-core \
    libgtk-3-0t64 libnss3 libnspr4 libasound2t64 libgbm1 libxkbcommon0 \
    libatk-bridge2.0-0t64 libcups2t64 libxcomposite1 libxdamage1 libxrandr2 \
    && rm -rf /var/lib/apt/lists/* \
    # GStreamer loads the unversioned library name.
    && nvrtc=$(find /usr/lib -name 'libnvrtc.so.*' | head -1) && test -n "$nvrtc" \
    && ln -sf "$nvrtc" "$(dirname "$nvrtc")/libnvrtc.so" \
    && useradd --uid 10001 --create-home --home-dir /home/od --shell /usr/sbin/nologin od \
    && install -d -m 1777 /tmp/.X11-unix
COPY --from=cef /out /opt/gstcef
COPY --from=build /src/target/release/open-distribution /usr/local/bin/open-distribution
COPY web /usr/share/open-distribution/web
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh

ENV GST_PLUGIN_PATH=/opt/gstcef \
    GST_REGISTRY=/tmp/gstreamer-registry.bin \
    HOME=/home/od \
    WEB_DIR=/usr/share/open-distribution/web \
    HTTP_PORT=8080 \
    RUST_LOG=info \
    GST_CEF_LOG_SEVERITY=error \
    GST_CEF_CHROME_EXTRA_FLAGS=no-sandbox,disable-gpu,disable-gpu-compositing,use-gl=disabled,disable-dev-shm-usage,use-fake-device-for-media-stream \
    NVIDIA_DRIVER_CAPABILITIES=compute,video,utility \
    LD_LIBRARY_PATH=/usr/local/nvidia/lib64

USER 10001:10001
# One HTTP port. SRT is caller mode (outbound) when used with srt-splice, so no UDP is published.
EXPOSE 8080
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=15s --timeout=3s --start-period=30s --retries=3 \
  CMD curl -fsS "http://127.0.0.1:${HTTP_PORT}/ready" >/dev/null || exit 1
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/entrypoint.sh"]
