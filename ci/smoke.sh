#!/usr/bin/env bash
# Smoke test for the ci/session.sh environment: the X11 display has an EWMH
# window manager, headless Sway exposes the Wayland globals Sift's overlay
# backends use and applies fractional scales, and wgpu finds the lavapipe adapter.
set -euo pipefail

fail() {
    echo "smoke: $*" >&2
    exit 1
}

wm_check="$(xprop -root _NET_SUPPORTING_WM_CHECK)"
[[ $wm_check == *"window id # "* ]] || fail "no EWMH window manager on $DISPLAY"
wm_name="$(xprop -id "${wm_check##* }" _NET_WM_NAME)"
echo "smoke: X11 $DISPLAY managed by ${wm_name#*= }"

globals="$(wayland-info)"
for global in zwlr_layer_shell_v1 zwlr_foreign_toplevel_manager_v1 \
    zwlr_data_control_manager_v1 zwp_virtual_keyboard_manager_v1 wp_fractional_scale_manager_v1; do
    grep -q "'$global'" <<<"$globals" || fail "Sway does not expose $global"
done
swaymsg --quiet output HEADLESS-1 scale 1.5
swaymsg --raw --type get_outputs | grep -q '"scale": 1.5' || fail "Sway did not apply output scale 1.5"
swaymsg --quiet output HEADLESS-1 scale 1
echo "smoke: Wayland $WAYLAND_DISPLAY on Sway $(swaymsg --raw --type get_version | grep -o '"human_readable": "[^"]*"' | cut -d'"' -f4)"

just test --test lavapipe --run-ignored only
echo "smoke: wgpu sees lavapipe"
