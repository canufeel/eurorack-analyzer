#!/usr/bin/env bash
# Copy the cross-compiled binary + assets to the Pi and restart the kiosk
# service if it's installed.
#
# Usage: scripts/deploy.sh [user@host]   (target: see scripts/common.sh)
set -euo pipefail
. "$(dirname "$0")/common.sh"
resolve_pi "$@"
cd "$REPO_ROOT"

BIN="target/pi/armv7-unknown-linux-gnueabihf/release/eurorack-analyzer"

if [ ! -f "$BIN" ]; then
    echo "no Pi binary; run scripts/build-pi.sh first" >&2
    exit 1
fi

ssh "$PI" 'mkdir -p eurorack-analyzer/assets/fonts eurorack-analyzer/monitor eurorack-analyzer/diagnostics'
# Upload beside the live binary, then rename: overwriting a running
# executable fails with "text file busy", but a rename always works.
scp "$BIN" "$PI:eurorack-analyzer/.eurorack-analyzer.new"
scp assets/fonts/*.ttf "$PI:eurorack-analyzer/assets/fonts/"
# Keep the health monitor script fresh alongside the binary.
scp scripts/monitor/eurorack-monitor.py "$PI:eurorack-analyzer/monitor/"

ssh "$PI" 'mv eurorack-analyzer/.eurorack-analyzer.new eurorack-analyzer/eurorack-analyzer && \
    chmod +x eurorack-analyzer/eurorack-analyzer && \
    { sudo systemctl try-restart eurorack-analyzer 2>/dev/null \
        && echo "deployed + service restarted" \
        || echo "deployed to ~/eurorack-analyzer (kiosk service not running; starts on next boot or systemctl start)"; }'
