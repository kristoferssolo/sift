#!/usr/bin/env bash
# Starts an Xvfb display managed by openbox and a headless Sway session, exports
# DISPLAY, WAYLAND_DISPLAY, SWAYSOCK and XDG_RUNTIME_DIR, then runs the given
# command (bash when none is given). Runs inside the ci/Containerfile image.
set -euo pipefail

XDG_RUNTIME_DIR="$(mktemp -d)"
export XDG_RUNTIME_DIR
logs="$XDG_RUNTIME_DIR/logs"
mkdir "$logs"

# wait_for NAME COMMAND...: polls COMMAND for up to 10 s, then fails with NAME's log
wait_for() {
    local name="$1"
    shift
    for _ in $(seq 100); do
        if "$@" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.1
    done
    echo "session: $name did not start" >&2
    cat "$logs/$name.log" >&2
    exit 1
}

export DISPLAY=:99
Xvfb "$DISPLAY" -screen 0 1920x1080x24 -nolisten tcp >"$logs/xvfb.log" 2>&1 &
wait_for xvfb xprop -root
openbox >"$logs/openbox.log" 2>&1 &
wait_for openbox bash -c 'xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"'

WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    sway --config /dev/null >"$logs/sway.log" 2>&1 &
wait_for sway bash -c 'compgen -G "$XDG_RUNTIME_DIR/sway-ipc.*.sock" && compgen -G "$XDG_RUNTIME_DIR/wayland-*.lock"'
SWAYSOCK="$(compgen -G "$XDG_RUNTIME_DIR/sway-ipc.*.sock")"
WAYLAND_DISPLAY="$(basename "$(compgen -G "$XDG_RUNTIME_DIR/wayland-*.lock")" .lock)"
export SWAYSOCK WAYLAND_DISPLAY

echo "session: X11 on $DISPLAY, Wayland on $WAYLAND_DISPLAY, logs in $logs" >&2
if [[ $# -eq 0 ]]; then
    set -- bash
fi
exec "$@"
