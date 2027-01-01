#!/bin/sh
# Always creates its own virtual desktop and a fresh profile; never uses the user's display.
set -eu
test "$#" -eq 3 || { echo 'Usage: test-linux-portable.sh <archive> <compiled-binary> <output-dir>' >&2; exit 2; }
repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=$(mktemp -d)
trap 'rm -f -- "$runtime/openbox.log" "$runtime/ready"; rmdir "$runtime" 2>/dev/null || true' EXIT
chmod 700 "$runtime"
export XDG_RUNTIME_DIR="$runtime" LAUNCHER_ISOLATED_VIRTUAL_DESKTOP=1 PYTHONDONTWRITEBYTECODE=1
# Without Wayland it uses X11. Mesa's software Vulkan driver draws, since Xvfb has no GPU.
unset WAYLAND_DISPLAY
dbus-run-session -- xvfb-run -a -s '-screen 0 1600x900x24' sh -c '
  # While it starts, Openbox loses the request of a new window to be shown.
  openbox --startup "touch $XDG_RUNTIME_DIR/ready" >"$XDG_RUNTIME_DIR/openbox.log" 2>&1 &
  tries=0
  until test -e "$XDG_RUNTIME_DIR/ready"; do
    tries=$((tries + 1)); test "$tries" -le 300 || { echo "Openbox did not start" >&2; exit 1; }
    sleep 0.1
  done
  exec python3 "$1/scripts/linux-portable-smoke.py" "$2" "$3" "$4"
' sh "$repo" "$1" "$2" "$3"
