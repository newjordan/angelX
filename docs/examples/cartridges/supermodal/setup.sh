#!/usr/bin/env bash
set -euo pipefail

CARTRIDGE_DIR="${1:-${ANGEL_CARTRIDGE_DIR:-$(cd "$(dirname "$0")" && pwd)}}"
echo "[supermodal setup] Checking environment in $CARTRIDGE_DIR"

# 1. Verify Python 3.11+
python3 - <<'PY'
import sys
assert sys.version_info >= (3, 11), f"Python 3.11+ required, got {sys.version}"
print(f"  python3: {sys.version.split()[0]} OK")
PY

# 2. Locate Modal Python runtime (prefer uv-installed modal tool or active python)
MODAL_PY=""
if [ -x "$HOME/.local/share/uv/tools/modal/bin/python" ]; then
  MODAL_PY="$HOME/.local/share/uv/tools/modal/bin/python"
elif command -v modal >/dev/null 2>&1; then
  FIRST_LINE="$(head -n 1 "$(command -v modal)" || true)"
  CAND="${FIRST_LINE#\#!}"
  if [ -n "$CAND" ] && [ -x "$CAND" ]; then
    MODAL_PY="$CAND"
  fi
fi

if [ -n "$MODAL_PY" ]; then
  "$MODAL_PY" -c "import modal; print('  modal SDK:', modal.__version__)"
else
  echo "  ! modal CLI/SDK not found. Install with: uv tool install modal && modal setup" >&2
fi

# 3. Ensure all bin/* entrypoints are executable
chmod +x "$CARTRIDGE_DIR"/bin/supermodal-*

echo "[supermodal setup] Ready."
