#!/usr/bin/env bash
# Keep packaged applications and window-close events on a disposable X server.
set -euo pipefail
cd "$(dirname "$0")/.."
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d)
trap 'rmdir "$XDG_RUNTIME_DIR" 2>/dev/null || true' EXIT
timeout 240s dbus-run-session -- xvfb-run -a -s '-screen 0 1600x1000x24' bash -ec '
    openbox >/dev/null 2>&1 &
    wm=$!
    for _ in {1..100}; do
        kill -0 "$wm"
        if xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"; then
            exec /usr/bin/python3 -B scripts/check_release.py --window "$@"
        fi
        sleep 0.1
    done
    exit 1
' _ "$@"
