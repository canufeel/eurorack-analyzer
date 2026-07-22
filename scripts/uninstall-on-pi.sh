#!/usr/bin/env bash
# Undo scripts/install-on-pi.sh: remove the kiosk service and restore the
# tty1 login prompt (and with it RetroPie's normal boot-to-EmulationStation
# behavior). The app itself stays in ~/eurorack-analyzer for manual runs.
#
# Usage: scripts/uninstall-on-pi.sh [user@host]   (target: see scripts/common.sh)
set -euo pipefail
. "$(dirname "$0")/common.sh"
resolve_pi "$@"

ssh "$PI" '
    set -e
    sudo systemctl stop eurorack-analyzer eurorack-monitor 2>/dev/null || true
    sudo systemctl disable eurorack-analyzer eurorack-monitor 2>/dev/null || true
    sudo rm -f /etc/systemd/system/eurorack-analyzer.service
    sudo rm -f /etc/systemd/system/eurorack-monitor.service
    sudo rm -f /etc/systemd/system/getty@tty1.service.d/99-eurorack-autologin.conf
    sudo systemctl daemon-reload
    sudo systemctl enable getty@tty1
    sudo systemctl start getty@tty1 || true
    sudo sed -i "s/ consoleblank=0//" /boot/cmdline.txt
    echo "kiosk removed — login prompt (and RetroPie on login) restored."
    echo "the app binary remains in ~/eurorack-analyzer"
'
