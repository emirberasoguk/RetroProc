#!/usr/bin/env bash
set -euo pipefail

# Universal Linux installer for emu8086-native:
# Supports Debian/Ubuntu/Mint (apt), Fedora/RHEL/Nobara (dnf),
# Arch/Manjaro/CachyOS/EndeavourOS (pacman), and openSUSE Tumbleweed/Leap (zypper).

VERSION="${EMU8086_VERSION:-latest}"
ARCH="$(uname -m)"
REPO="${EMU8086_REPO:-emirberasoguk/emu8086-native}"

if [ "$ARCH" != "x86_64" ] && [ "$ARCH" != "amd64" ]; then
  echo "[!] Prebuilt Linux packages currently target x86_64."
  echo "    On $ARCH, install gtk3 + cargo and run: cargo build --release -p emu8086-native"
  exit 1
fi

need_sudo() {
  if [ "$(id -u)" -eq 0 ]; then
    "$@"
  else
    sudo "$@"
  fi
}

dl_url() {
  local asset="$1"
  if [ "$VERSION" = "latest" ]; then
    echo "https://github.com/${REPO}/releases/latest/download/${asset}"
  else
    echo "https://github.com/${REPO}/releases/download/${VERSION}/${asset}"
  fi
}

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

if command -v apt-get >/dev/null 2>&1; then
  echo "[emu8086-native] Detected Debian/Ubuntu/Mint (apt)"
  need_sudo apt-get update
  PKG="$TMP_DIR/emu8086-native.deb"
  curl -fsSL "$(dl_url emu8086-native-linux-x86_64.deb)" -o "$PKG"
  need_sudo apt-get install -y "$PKG"
elif command -v dnf >/dev/null 2>&1; then
  echo "[emu8086-native] Detected Fedora/RHEL-based (dnf)"
  PKG="$TMP_DIR/emu8086-native.rpm"
  curl -fsSL "$(dl_url emu8086-native-linux-x86_64.rpm)" -o "$PKG"
  need_sudo dnf install -y "$PKG"
elif command -v zypper >/dev/null 2>&1; then
  echo "[emu8086-native] Detected openSUSE/SUSE-based (zypper)"
  PKG="$TMP_DIR/emu8086-native.rpm"
  curl -fsSL "$(dl_url emu8086-native-linux-x86_64.rpm)" -o "$PKG"
  need_sudo zypper --non-interactive install --allow-unsigned-rpm "$PKG"
elif command -v pacman >/dev/null 2>&1; then
  echo "[emu8086-native] Detected Arch-based (pacman)"
  need_sudo pacman -S --needed --noconfirm gtk3 cairo glib2
  TGZ="$TMP_DIR/emu8086-native.tar.gz"
  curl -fsSL "$(dl_url emu8086-native-linux-x86_64.tar.gz)" -o "$TGZ"
  tar -xzf "$TGZ" -C "$TMP_DIR"
  need_sudo install -Dm755 "$TMP_DIR/emu8086-native" /usr/local/bin/emu8086-native
  need_sudo install -Dm755 "$TMP_DIR/emu8086-lsp" /usr/local/bin/emu8086-lsp
  need_sudo install -Dm755 "$TMP_DIR/emu8086-dap" /usr/local/bin/emu8086-dap
else
  echo "[emu8086-native] Generic Linux tarball install -> ~/.local/bin"
  mkdir -p "$HOME/.local/bin"
  TGZ="$TMP_DIR/emu8086-native.tar.gz"
  curl -fsSL "$(dl_url emu8086-native-linux-x86_64.tar.gz)" -o "$TGZ"
  tar -xzf "$TGZ" -C "$HOME/.local/bin"
  chmod +x "$HOME/.local/bin/emu8086-native" "$HOME/.local/bin/emu8086-lsp" "$HOME/.local/bin/emu8086-dap"
  echo "Ensure ~/.local/bin is in PATH."
fi

echo "[OK] emu8086-native installed. Run: emu8086-native"
