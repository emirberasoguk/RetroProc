#!/usr/bin/env bash
set -euo pipefail

# Checks GitHub Releases for a newer emu8086-native release (via gh CLI for private
# repos, falling back to public HTTPS), verifies SHA256SUMS-native.txt, and atomically
# updates ~/.local/bin/.

REPO="${EMU8086_REPO:-emirberasoguk/emu8086-native}"
BIN_DIR="${HOME}/.local/bin"
ARCH="$(uname -m)"
FORCE=0

if [ "${1:-}" = "--force" ]; then
  FORCE=1
fi

if [ "$ARCH" != "x86_64" ] && [ "$ARCH" != "amd64" ]; then
  exit 0
fi

USE_GH=0
TAG=""
if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  USE_GH=1
  TAG="$(gh release view --repo "$REPO" --json tagName -q .tagName 2>/dev/null || true)"
else
  LATEST_URL="$(curl -fsSLI --max-time 10 -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest" 2>/dev/null || true)"
  TAG="${LATEST_URL##*/}"
fi

if [[ ! "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  exit 0
fi

REMOTE_VER="${TAG#v}"
LOCAL_VER="0.0.0"
if [ -x "${BIN_DIR}/emu8086-native" ]; then
  LOCAL_RAW="$("${BIN_DIR}/emu8086-native" --version 2>/dev/null || true)"
  if [[ "$LOCAL_RAW" =~ v([0-9]+\.[0-9]+\.[0-9]+) ]]; then
    LOCAL_VER="${BASH_REMATCH[1]}"
  fi
fi

if [ "$FORCE" -eq 0 ]; then
  if [ "$REMOTE_VER" = "$LOCAL_VER" ]; then
    exit 0
  fi
  NEWER="$(printf '%s\n%s\n' "$LOCAL_VER" "$REMOTE_VER" | sort -V | tail -n1)"
  if [ "$NEWER" != "$REMOTE_VER" ]; then
    exit 0
  fi
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

TARBALL="emu8086-native-linux-x86_64.tar.gz"
if [ "$USE_GH" -eq 1 ]; then
  gh release download "$TAG" --repo "$REPO" \
    --pattern "$TARBALL" --pattern "SHA256SUMS-native.txt" --dir "$TMP_DIR"
else
  BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
  curl -fsSL --max-time 60 "${BASE_URL}/${TARBALL}" -o "${TMP_DIR}/${TARBALL}"
  curl -fsSL --max-time 15 "${BASE_URL}/SHA256SUMS-native.txt" -o "${TMP_DIR}/SHA256SUMS-native.txt"
fi

(
  cd "$TMP_DIR"
  grep "  ${TARBALL}\$" SHA256SUMS-native.txt | sha256sum -c - >/dev/null
)

tar -xzf "${TMP_DIR}/${TARBALL}" -C "$TMP_DIR"
mkdir -p "$BIN_DIR"

for bin in emu8086-native emu8086-lsp emu8086-dap; do
  if [ -f "${TMP_DIR}/${bin}" ]; then
    install -m 755 "${TMP_DIR}/${bin}" "${BIN_DIR}/${bin}.tmp.$$"
    mv -f "${BIN_DIR}/${bin}.tmp.$$" "${BIN_DIR}/${bin}"
  fi
done

echo "[OK] Updated emu8086-native ${LOCAL_VER} -> ${REMOTE_VER} (${TAG})"
