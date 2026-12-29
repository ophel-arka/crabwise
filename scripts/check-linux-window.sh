#!/usr/bin/env bash
# Exercise real GPUI windows on a private X server. Openbox supplies focus and resize events.
set -euo pipefail
cd "$(dirname "$0")/.."
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
export LP_NUM_THREADS=5
runtime=$(mktemp -d)
export XDG_RUNTIME_DIR="$runtime"
trap 'rmdir "$runtime" 2>/dev/null || true' EXIT
timeout 240s dbus-run-session -- xvfb-run -a -s '-screen 0 1600x1000x24' bash -ec '
    openbox >/dev/null 2>&1 &
    wm=$!
    for _ in {1..100}; do
        kill -0 "$wm"
        if xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"; then
            exec cargo test --release --manifest-path crates/crabwise-gui/Cargo.toml --locked --offline \
                --bin crabwise -- --ignored --test-threads=1 --no-capture
        fi
        sleep 0.1
    done
    echo "The X11 window manager did not start" >&2
    exit 1
'
