# Shared helpers for the device-facing scripts. Not executable on its own —
# source it: `. "$(dirname "$0")/common.sh"`.
#
# Resolves the Pi connection target into $PI with this precedence:
#   1. first script argument            scripts/deploy.sh user@host
#   2. PI environment variable          PI=user@host scripts/deploy.sh
#   3. .env at the repo root            PI_USER / PI_HOST (see .env.example)

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [ -f "$REPO_ROOT/.env" ]; then
    set -a
    # shellcheck disable=SC1091
    . "$REPO_ROOT/.env"
    set +a
fi

# Usage: resolve_pi "$@"  (sets $PI or exits with instructions)
resolve_pi() {
    if [ -n "${1:-}" ]; then
        PI="$1"
    elif [ -n "${PI:-}" ]; then
        :
    elif [ -n "${PI_HOST:-}" ]; then
        PI="${PI_USER:-pi}@${PI_HOST}"
    else
        {
            echo "error: no Pi target configured. Provide one of:"
            echo "  $(basename "$0") user@host"
            echo "  PI=user@host $(basename "$0")"
            echo "  cp .env.example .env   # then edit PI_USER / PI_HOST"
        } >&2
        exit 1
    fi
}
