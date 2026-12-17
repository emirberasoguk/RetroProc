#!/usr/bin/env bash
set -euo pipefail

# Build this checkout and install it as a separate "Emu8086 Native (Test)" app.
# It never replaces ~/.local/bin/emu8086-native and keeps its own settings,
# session and code history in ~/.config/emu8086-native-test.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
LIB_DIR="${HOME}/.local/lib/emu8086-native-test"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
CONF_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/emu8086-native-test"

cd "$REPO_ROOT"
echo "[emu8086-native-test] Building release binaries..."
RUSTFLAGS="--remap-path-prefix=${REPO_ROOT}=/src --remap-path-prefix=${HOME}=/h" \
  cargo build --release --locked -p emu8086-native -p emu8086-lsp

mkdir -p "$LIB_DIR" "$BIN_DIR" "$APP_DIR"
for bin in emu8086-native emu8086-lsp; do
  install -m 755 "target/release/$bin" "$LIB_DIR/$bin.tmp.$$"
  mv -f "$LIB_DIR/$bin.tmp.$$" "$LIB_DIR/$bin"
done

cat > "$BIN_DIR/emu8086-native-test.tmp.$$" <<WRAP
#!/bin/sh
export EMU8086_CONFIG_DIR="$CONF_DIR"
exec "$LIB_DIR/emu8086-native" "\$@"
WRAP
chmod 755 "$BIN_DIR/emu8086-native-test.tmp.$$"
mv -f "$BIN_DIR/emu8086-native-test.tmp.$$" "$BIN_DIR/emu8086-native-test"

BUILD="$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo '?') @ $(git rev-parse --short HEAD 2>/dev/null || echo '?')"
if ! git diff --quiet HEAD 2>/dev/null; then BUILD="$BUILD + uncommitted changes"; fi
cat > "$APP_DIR/emu8086-native-test.desktop.tmp.$$" <<DESK
[Desktop Entry]
Type=Application
Name=Emu8086 Native (Test)
Comment=Test build: ${BUILD}
Exec=env GDK_BACKEND=x11,wayland ${BIN_DIR}/emu8086-native-test
TryExec=${BIN_DIR}/emu8086-native-test
Icon=emu8086-native
Terminal=false
StartupNotify=false
Categories=Development;IDE;
DESK
mv -f "$APP_DIR/emu8086-native-test.desktop.tmp.$$" "$APP_DIR/emu8086-native-test.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true

echo "[OK] Test build ($BUILD) -> $BIN_DIR/emu8086-native-test (settings: $CONF_DIR)"
