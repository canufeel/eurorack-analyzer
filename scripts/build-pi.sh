#!/usr/bin/env bash
# Cross-compile a release binary for the Pi 3B (armv7, Raspbian Stretch).
# Output: target/pi/armv7-unknown-linux-gnueabihf/release/eurorack-analyzer
#
# Usage: scripts/build-pi.sh [user@host]
# The target is only needed on the first run, when the sysroot is synced from
# the Pi; after that the build is fully local (Docker).
set -euo pipefail
cd "$(dirname "$0")/.."

IMAGE=eurorack-analyzer-builder
TARGET=armv7-unknown-linux-gnueabihf
BIN="target/pi/$TARGET/release/eurorack-analyzer"

if [ ! -d sysroot/usr/lib/arm-linux-gnueabihf ]; then
    scripts/sync-sysroot.sh "$@"
fi

docker build --platform linux/amd64 -t "$IMAGE" -f docker/Dockerfile.pi docker

docker run --rm --platform linux/amd64 \
    -v "$PWD":/work \
    -v "$PWD/sysroot":/sysroot:ro \
    -v eurorack-cargo-registry:/usr/local/cargo/registry \
    -e CARGO_TARGET_DIR=/work/target/pi \
    "$IMAGE" cargo build --release --target "$TARGET"

# Guard against accidentally linking symbols newer than the Pi's glibc 2.24.
MAX_GLIBC=$(docker run --rm --platform linux/amd64 -v "$PWD":/work "$IMAGE" \
    bash -c "arm-linux-gnueabihf-objdump -T '/work/$BIN' | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1")
echo "highest glibc symbol: ${MAX_GLIBC:-none}"
case "$MAX_GLIBC" in
    GLIBC_2.2[5-9]*|GLIBC_2.[3-9]*)
        echo "ERROR: binary requires $MAX_GLIBC but the Pi has glibc 2.24" >&2
        exit 1
        ;;
esac

echo "built: $BIN"
