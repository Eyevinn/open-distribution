# Spike image: upstream gstcefsrc + CEF, nothing else. Not the block image.
ARG GSTCEFSRC_REF=f98d445d0393115c2663cf228dd887b86880d5b8

FROM ubuntu:26.04 AS build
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
# CMake downloads the CEF version upstream pins (cef-builds.spotifycdn.com).
RUN cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -S . -B build && cmake --build build
RUN strip --strip-unneeded build/Release/*.so*

FROM ubuntu:26.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    gstreamer1.0-tools gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
    xvfb xauth ca-certificates fonts-dejavu-core \
    libgtk-3-0t64 libnss3 libnspr4 libasound2t64 libgbm1 libxkbcommon0 \
    libatk-bridge2.0-0t64 libcups2t64 libxcomposite1 libxdamage1 libxrandr2
COPY --from=build /src/build/Release /opt/gstcef
ENV GST_PLUGIN_PATH=/opt/gstcef
