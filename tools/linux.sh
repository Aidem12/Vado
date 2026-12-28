#!/bin/bash
# Inside the container of linux.Dockerfile, with the repository in /source (it is only read) and what is made in /out.
#   linux.sh test    the tests
#   linux.sh hands   the ones with real devices: privileged, with uinput and evdev loaded
#   linux.sh build   the AppImage
set -eo pipefail
tar -C /source --exclude=node_modules --exclude=target --exclude=dist --exclude=out --exclude=.git -cf - . | tar -C /work -xf -
cd /work/src-tauri
export CARGO_TARGET_DIR=/target CARGO_BUILD_JOBS=${JOBS:-6}
case $1 in
  test) mkdir -p ../dist; cargo test --lib --bins --test border --test devices --no-run --message-format short; cargo test --lib --test border --test devices ;;
  hands)
    /lib/systemd/systemd-udevd --daemon
    [ -e /dev/uinput ] || mknod /dev/uinput c 10 223
    mkdir -p ../dist; cargo test --test hands -- --ignored --nocapture --test-threads 1 ;;
  build)
    cd ..; npm ci --silent; npx tauri build
    # It opens the installer: see src-tauri/src/start/installer.rs.
    version=$(node -p 'require("./package.json").version')
    cp "/target/release/bundle/appimage/Vado_${version}_amd64.AppImage" "/out/Vado_${version}_Linux-Installer.AppImage" ;;
esac
