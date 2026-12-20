#!/usr/bin/env bash
set -euo pipefail

VERSION="${VERSION:-0.1.0}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"

case "$(uname -m)" in
  x86_64)  ARCH="amd64" ;;
  aarch64) ARCH="arm64" ;;
  *)
    echo "Unsupported architecture: $(uname -m)" >&2
    exit 1
    ;;
esac

cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release -p retroproc-lsp

PKG_DIR="$(mktemp -d)"
trap 'rm -rf "$PKG_DIR"' EXIT

mkdir -p "$PKG_DIR/DEBIAN" "$PKG_DIR/usr/bin"
install -m 755 "$REPO_ROOT/target/release/retroproc-lsp" "$PKG_DIR/usr/bin/retroproc-lsp"

cat > "$PKG_DIR/DEBIAN/control" <<EOF
Package: retroproc-lsp
Version: $VERSION
Section: devel
Priority: optional
Architecture: $ARCH
Maintainer: Emir Bera Soguk <emir@localhost>
Description: Language Server Protocol server for 8086 / emu8086 assembly
EOF

OUT_DEB="$REPO_ROOT/retroproc-lsp_${VERSION}_${ARCH}.deb"
dpkg-deb --build "$PKG_DIR" "$OUT_DEB"
echo "Built $OUT_DEB"
