#!/usr/bin/env bash
# Turn the Pi into a boot-to-analyzer kiosk. Reversible with
# scripts/uninstall-on-pi.sh. Run from the dev machine; deploy.sh must have
# run at least once.
#
# What it does on the Pi:
#   - installs + enables the eurorack-analyzer systemd service
#   - disables the tty1 login prompt at boot (getty@tty1) — this alone also
#     keeps RetroPie's EmulationStation from starting, since RetroPie only
#     launches it from a tty1 login shell; no RetroPie files are modified
#   - configures getty@tty1 for autologin as pi, so quitting the analyzer
#     (F4) drops to a logged-in console (which then launches RetroPie)
#   - disables console blanking
#   - starts the analyzer immediately
#
# Usage: scripts/install-on-pi.sh [user@host]   (target: see scripts/common.sh)
set -euo pipefail
. "$(dirname "$0")/common.sh"
resolve_pi "$@"
cd "$REPO_ROOT"

scp systemd/eurorack-analyzer.service "$PI:/tmp/eurorack-analyzer.service"
ssh "$PI" '
    set -e
    sudo mv /tmp/eurorack-analyzer.service /etc/systemd/system/eurorack-analyzer.service
    sudo mkdir -p /etc/systemd/system/getty@tty1.service.d
    printf "[Service]\nExecStart=\nExecStart=-/sbin/agetty --autologin pi --noclear %%I \$TERM\n" \
        | sudo tee /etc/systemd/system/getty@tty1.service.d/99-eurorack-autologin.conf > /dev/null
    sudo systemctl daemon-reload
    sudo systemctl enable eurorack-analyzer
    sudo systemctl disable getty@tty1
    if ! grep -q consoleblank /boot/cmdline.txt; then
        sudo sed -i "s/\$/ consoleblank=0/" /boot/cmdline.txt
        echo "console blanking disabled (takes effect after reboot)"
    fi
    sudo systemctl start eurorack-analyzer
    sleep 2
    systemctl is-active eurorack-analyzer
    echo "kiosk installed — the analyzer now starts on every boot."
    echo "SSH stays available; undo everything with scripts/uninstall-on-pi.sh"
'
