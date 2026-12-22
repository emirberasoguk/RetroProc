#!/usr/bin/env bash
set -euo pipefail

# Universal Linux installer for retroproc:
# Supports Debian/Ubuntu/Mint (apt), Fedora/RHEL/Nobara (dnf),
# Arch/Manjaro/CachyOS/EndeavourOS (pacman), and openSUSE Tumbleweed/Leap (zypper).

VERSION="${EMU8086_VERSION:-latest}"
ARCH="$(uname -m)"
REPO="${EMU8086_REPO:-emirberasoguk/retroproc}"

if [ "$ARCH" != "x86_64" ] && [ "$ARCH" != "amd64" ]; then
  echo "[!] Prebuilt Linux packages currently target x86_64."
  echo "    On $ARCH, install gtk3 + cargo and run: cargo build --release -p retroproc"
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
  echo "[retroproc] Detected Debian/Ubuntu/Mint (apt)"
  need_sudo apt-get update
  PKG="$TMP_DIR/retroproc.deb"
  curl -fsSL "$(dl_url retroproc-linux-x86_64.deb)" -o "$PKG"
  need_sudo apt-get install -y "$PKG"
elif command -v dnf >/dev/null 2>&1; then
  echo "[retroproc] Detected Fedora/RHEL-based (dnf)"
  PKG="$TMP_DIR/retroproc.rpm"
  curl -fsSL "$(dl_url retroproc-linux-x86_64.rpm)" -o "$PKG"
  need_sudo dnf install -y "$PKG"
elif command -v zypper >/dev/null 2>&1; then
  echo "[retroproc] Detected openSUSE/SUSE-based (zypper)"
  PKG="$TMP_DIR/retroproc.rpm"
  curl -fsSL "$(dl_url retroproc-linux-x86_64.rpm)" -o "$PKG"
  need_sudo zypper --non-interactive install --allow-unsigned-rpm "$PKG"
elif command -v pacman >/dev/null 2>&1; then
  echo "[retroproc] Detected Arch-based (pacman)"
  need_sudo pacman -S --needed --noconfirm gtk3 cairo glib2
  TGZ="$TMP_DIR/retroproc.tar.gz"
  curl -fsSL "$(dl_url retroproc-linux-x86_64.tar.gz)" -o "$TGZ"
  tar -xzf "$TGZ" -C "$TMP_DIR"
  need_sudo install -Dm755 "$TMP_DIR/retroproc" /usr/local/bin/retroproc
  need_sudo install -Dm755 "$TMP_DIR/retroproc-lsp" /usr/local/bin/retroproc-lsp
  need_sudo install -Dm755 "$TMP_DIR/retroproc-dap" /usr/local/bin/retroproc-dap
  # The .tar.gz ships only the binaries (the .deb/.rpm carry the launcher and
  # icon), so add the application-menu entry here or Arch gets no shortcut.
  need_sudo tee /usr/share/applications/retroproc.desktop >/dev/null <<'DESKTOP'
[Desktop Entry]
Name=RetroProc
Comment=Retro microprocessor assembler, emulator and IDE (8086, emu8086 v4.08 compatible)
Exec=retroproc
Icon=retroproc
Terminal=false
Type=Application
Categories=Development;IDE;
Keywords=retroproc;8086;assembly;emulator;microprocessor;emu8086;
DESKTOP
  if curl -fsSL "https://raw.githubusercontent.com/${REPO}/main/packaging/native/retroproc.svg" -o "$TMP_DIR/retroproc.svg"; then
    need_sudo install -Dm644 "$TMP_DIR/retroproc.svg" /usr/share/icons/hicolor/scalable/apps/retroproc.svg
  fi
  command -v update-desktop-database >/dev/null 2>&1 && need_sudo update-desktop-database /usr/share/applications || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && need_sudo gtk-update-icon-cache -qtf /usr/share/icons/hicolor || true
else
  echo "[retroproc] Generic Linux tarball install -> ~/.local/bin"
  mkdir -p "$HOME/.local/bin"
  TGZ="$TMP_DIR/retroproc.tar.gz"
  curl -fsSL "$(dl_url retroproc-linux-x86_64.tar.gz)" -o "$TGZ"
  tar -xzf "$TGZ" -C "$HOME/.local/bin"
  chmod +x "$HOME/.local/bin/retroproc" "$HOME/.local/bin/retroproc-lsp" "$HOME/.local/bin/retroproc-dap"
  echo "Ensure ~/.local/bin is in PATH."
fi

echo "[OK] retroproc installed. Run: retroproc"
