#!/usr/bin/env bash
# Pull a full diagnostics bundle off the Pi into ./diagnostics/<timestamp>/.
# Run this the next time overheating/throttling is observed (or any time) —
# it gathers everything needed to tell whether our code or the environment
# is the cause.
#
# Usage: scripts/collect-diagnostics.sh [user@host]   (target: see common.sh)
set -euo pipefail
. "$(dirname "$0")/common.sh"
resolve_pi "$@"
cd "$REPO_ROOT"

STAMP=$(date +%Y%m%d-%H%M%S)
OUT="diagnostics/$STAMP"
mkdir -p "$OUT"
echo "collecting into $OUT ..."

# Historical sampler logs (the timeline across the incident).
scp "$PI:eurorack-analyzer/diagnostics/monitor.log"   "$OUT/" 2>/dev/null || echo "  (no monitor.log yet)"
scp "$PI:eurorack-analyzer/diagnostics/monitor.log.1" "$OUT/" 2>/dev/null || true
scp "$PI:eurorack-analyzer/metrics.log"               "$OUT/" 2>/dev/null || echo "  (no app metrics.log yet)"

# Live snapshot at collection time.
ssh "$PI" '
    echo "=== date ==="; date
    echo "=== uptime ==="; uptime
    echo "=== vcgencmd ==="; vcgencmd measure_temp; vcgencmd get_throttled; vcgencmd measure_volts core
    # Match the process NAME (comm, truncated to 15 chars), not -f: the
    # monitor and this script both carry "eurorack-analyzer" in their paths.
    echo "=== per-thread CPU (analyzer) ==="; top -H -b -n2 -d1 -p "$(pgrep -x eurorack-analyz | head -1)" 2>/dev/null | tail -20
    echo "=== dmesg tail (usb/audio/voltage) ==="; dmesg | grep -iE "usb 1-1|under-voltage|snd|xrun" | tail -30
    echo "=== service status ==="; systemctl status eurorack-analyzer --no-pager -n 5 2>/dev/null
' > "$OUT/snapshot.txt" 2>&1

echo "done: $OUT"
ls -la "$OUT"
