#!/usr/bin/env bash
# Pull the Pi's headers and libraries into ./sysroot so the cross build links
# against exactly what the device runs (glibc 2.24, SDL2 2.0.8+1rpi, ALSA 1.1.3).
# Re-run after installing new -dev packages on the Pi.
#
# Usage: scripts/sync-sysroot.sh [user@host]   (target: see scripts/common.sh)
set -euo pipefail
. "$(dirname "$0")/common.sh"
resolve_pi "$@"
cd "$REPO_ROOT"

RSYNC=(rsync -az --delete --copy-unsafe-links)

mkdir -p sysroot/usr/lib sysroot/usr/share sysroot/lib sysroot/opt

echo "syncing sysroot from $PI ..."
"${RSYNC[@]}" "$PI:/usr/include"                 sysroot/usr/
"${RSYNC[@]}" "$PI:/usr/lib/arm-linux-gnueabihf" sysroot/usr/lib/
"${RSYNC[@]}" "$PI:/usr/share/pkgconfig"         sysroot/usr/share/
"${RSYNC[@]}" "$PI:/lib/arm-linux-gnueabihf"     sysroot/lib/
"${RSYNC[@]}" "$PI:/lib/ld-linux-armhf.so.3"     sysroot/lib/
"${RSYNC[@]}" "$PI:/opt/vc/lib"                  sysroot/opt/vc/

echo "sysroot ready: $(du -sh sysroot | cut -f1)"
