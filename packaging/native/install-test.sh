#!/usr/bin/env bash
set -euo pipefail

# Build this checkout and install it as a separate "RetroProc (Test)" app.
# It never replaces ~/.local/bin/retroproc and keeps its own settings,
# session and code history in ~/.config/retroproc-test.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
LIB_DIR="${HOME}/.local/lib/retroproc-test"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
CONF_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/retroproc-test"

cd "$REPO_ROOT"
echo "[retroproc-test] Building release binaries..."
RUSTFLAGS="--remap-path-prefix=${REPO_ROOT}=/src --remap-path-prefix=${HOME}=/h" \
  cargo build --release --locked -p retroproc -p retroproc-lsp

mkdir -p "$LIB_DIR" "$BIN_DIR" "$APP_DIR"
for bin in retroproc retroproc-lsp; do
  install -m 755 "target/release/$bin" "$LIB_DIR/$bin.tmp.$$"
  mv -f "$LIB_DIR/$bin.tmp.$$" "$LIB_DIR/$bin"
done

cat > "$BIN_DIR/retroproc-test.tmp.$$" <<WRAP
#!/bin/sh
export RETROPROC_CONFIG_DIR="$CONF_DIR"
exec "$LIB_DIR/retroproc" "\$@"
WRAP
chmod 755 "$BIN_DIR/retroproc-test.tmp.$$"
mv -f "$BIN_DIR/retroproc-test.tmp.$$" "$BIN_DIR/retroproc-test"

BUILD="$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo '?') @ $(git rev-parse --short HEAD 2>/dev/null || echo '?')"
if ! git diff --quiet HEAD 2>/dev/null; then BUILD="$BUILD + uncommitted changes"; fi
cat > "$APP_DIR/retroproc-test.desktop.tmp.$$" <<DESK
[Desktop Entry]
Type=Application
Name=RetroProc (Test)
Comment=Test build: ${BUILD}
Exec=env GDK_BACKEND=x11,wayland ${BIN_DIR}/retroproc-test
TryExec=${BIN_DIR}/retroproc-test
Icon=retroproc
Terminal=false
StartupNotify=false
Categories=Development;IDE;
DESK
mv -f "$APP_DIR/retroproc-test.desktop.tmp.$$" "$APP_DIR/retroproc-test.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true

echo "[OK] Test build ($BUILD) -> $BIN_DIR/retroproc-test (settings: $CONF_DIR)"
