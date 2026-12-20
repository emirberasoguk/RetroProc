#!/usr/bin/env bash
set -euo pipefail

# Build (unless --no-build) and atomically sync emu8086-native + emu8086-lsp + emu8086-dap
# into ~/.local/bin and ~/.local/share/applications on this machine.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/128x128/apps"

NO_BUILD=0
if [ "${1:-}" = "--no-build" ]; then
  NO_BUILD=1
fi

cd "$REPO_ROOT"

if [ "$NO_BUILD" -eq 0 ]; then
  echo "[emu8086-native] Building release binaries..."
  RUSTFLAGS="--remap-path-prefix=${REPO_ROOT}=/src --remap-path-prefix=${HOME}=/h" \
    cargo build --release --locked -p emu8086-native -p emu8086-lsp -p emu8086-dap
fi

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"

atomic_install() {
  local src="$1"
  local dst="$2"
  local mode="$3"
  local tmp="${dst}.tmp.$$"
  install -m "$mode" "$src" "$tmp"
  mv -f "$tmp" "$dst"
}

atomic_install "$REPO_ROOT/target/release/emu8086-native" "$BIN_DIR/emu8086-native" 755
atomic_install "$REPO_ROOT/target/release/emu8086-lsp" "$BIN_DIR/emu8086-lsp" 755
atomic_install "$REPO_ROOT/target/release/emu8086-dap" "$BIN_DIR/emu8086-dap" 755
atomic_install "$SCRIPT_DIR/update-local.sh" "$BIN_DIR/emu8086-native-update" 755
if [ -f "$REPO_ROOT/packaging/native/emu8086-native.png" ]; then
  atomic_install "$REPO_ROOT/packaging/native/emu8086-native.png" "$ICON_DIR/emu8086-native.png" 644
fi

APP_VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$REPO_ROOT/app/Cargo.toml" | head -n1)"
cat > "${APP_DIR}/emu8086-native.desktop.tmp.$$" <<EOF
[Desktop Entry]
Type=Application
Name=Emu8086 Native
GenericName=8086 Microprocessor Emulator & Assembler
Comment=Native Rust 8086 Assembler, Disassembler, Debugger and Virtual Devices (v${APP_VERSION})
Exec=env GDK_BACKEND=x11,wayland ${BIN_DIR}/emu8086-native
TryExec=${BIN_DIR}/emu8086-native
Icon=emu8086-native
Terminal=false
StartupNotify=false
Categories=Development;IDE;Debugger;Electronics;
Keywords=8086;assembly;asm;emulator;microprocessor;debugger;emu8086;
EOF
mv -f "${APP_DIR}/emu8086-native.desktop.tmp.$$" "${APP_DIR}/emu8086-native.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "[OK] Synced emu8086-native v${APP_VERSION} -> ${BIN_DIR}/emu8086-native"
