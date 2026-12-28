# The oldest system that is still supported: what is built on it runs on the newer ones, and on a Steam Deck.
FROM ubuntu:22.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    build-essential curl ca-certificates file patchelf xdg-utils desktop-file-utils libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev \
    kmod udev libinput-tools evtest xvfb dbus-x11 xdotool imagemagick fonts-dejavu-core > /dev/null
RUN curl -fsSL https://nodejs.org/dist/v22.12.0/node-v22.12.0-linux-x64.tar.gz | tar xz -C /usr/local --strip-components=1
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal > /dev/null 2>&1
ENV PATH=/root/.cargo/bin:$PATH APPIMAGE_EXTRACT_AND_RUN=1
WORKDIR /work
