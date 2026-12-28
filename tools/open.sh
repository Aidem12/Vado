#!/usr/bin/env bash
# Opens Vado, not its installer, from the AppImage on a screen that nobody sees and takes a picture of it: open.sh FILE.AppImage PICTURE.png [wayland]
# Needs dbus and Xvfb, xdotool and ImageMagick; or Weston for Wayland.
set -euo pipefail
app="$(realpath "$1")" picture="$(realpath -m "$2")"
HOME="$(mktemp -d)" XDG_RUNTIME_DIR="$(mktemp -d)"
export HOME XDG_RUNTIME_DIR LIBGL_ALWAYS_SOFTWARE=1 APPIMAGE_EXTRACT_AND_RUN=1
chmod 700 "$XDG_RUNTIME_DIR"
if [ "${3:-}" = wayland ]; then
    unset DISPLAY
    export WAYLAND_DISPLAY=vado-test
    weston --backend=headless --renderer=gl --width=1000 --height=900 --socket=vado-test --debug --idle-time=0 > "$HOME/weston.txt" 2>&1 &
else
    export DISPLAY=:77 WAYLAND_DISPLAY=''
    Xvfb :77 -screen 0 1000x900x24 > /dev/null 2>&1 &
fi
screen=$!
trap 'kill $screen' EXIT
sleep 2
APP="$app" PICTURE="$picture" dbus-run-session -- bash -ec '
    "$APP" --portable > "$HOME/said.txt" 2>&1 &
    app=$!
    sleep 14
    kill -0 $app || { cat "$HOME/said.txt"; exit 1; }
    if [ -n "$WAYLAND_DISPLAY" ]; then
        cd "$HOME"; weston-screenshooter; mv wayland-screenshot*.png "$PICTURE"
    else
        xdotool search --name "^Vado$" > /dev/null
        import -window root "$PICTURE"
    fi
    # Opening it again only shows the window of the first one.
    timeout 20 "$APP" --portable
    cat "$HOME/said.txt"
    kill $app
'
folder="$HOME/.local/share/io.github.aidem12.vado/vado"
[ "$(stat -c %a "$folder")" = 700 ] && [ -s "$folder/device.key" ]
echo "It opened, on $(. /etc/os-release && echo "$PRETTY_NAME")"
