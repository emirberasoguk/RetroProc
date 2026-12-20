#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
PREBUILT_BIN=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin)
      PREBUILT_BIN="${2:-}"
      shift 2
      ;;
    --prefix)
      PREFIX="${2:-}"
      BIN_DIR="$PREFIX/bin"
      shift 2
      ;;
    -h|--help)
      echo "Usage: $0 [--bin <path-to-binary>] [--prefix <install-prefix>]"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

detect_hint() {
  if [[ "$(uname -s)" == "Darwin" ]]; then
    echo "brew install rustup && rustup-init -y"
    return
  fi

  if [[ -r /etc/os-release ]]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    case "${ID:-}" in
      fedora|rhel|centos|rocky|almalinux)
        echo "sudo dnf install -y rust cargo"
        ;;
      debian|ubuntu|linuxmint|pop)
        echo "sudo apt-get update && sudo apt-get install -y cargo rustc"
        ;;
      opensuse*|sles)
        echo "sudo zypper install -y cargo rust"
        ;;
      arch|cachyos|manjaro|endeavouros)
        echo "sudo pacman -S --needed rust"
        ;;
      *)
        echo "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
        ;;
    esac
  else
    echo "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
  fi
}

mkdir -p "$BIN_DIR"

if [[ -n "$PREBUILT_BIN" ]]; then
  if [[ ! -f "$PREBUILT_BIN" ]]; then
    echo "Binary not found: $PREBUILT_BIN" >&2
    exit 1
  fi
  install -m 755 "$PREBUILT_BIN" "$BIN_DIR/retroproc-lsp"
else
  if ! command -v cargo >/dev/null 2>&1; then
    echo "cargo not found. Install Rust first:" >&2
    echo "  $(detect_hint)" >&2
    exit 1
  fi

  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
  cargo build --manifest-path "$REPO_ROOT/Cargo.toml" -p retroproc-lsp --release
  install -m 755 "$REPO_ROOT/target/release/retroproc-lsp" "$BIN_DIR/retroproc-lsp"
fi

echo "Installed retroproc-lsp to $BIN_DIR/retroproc-lsp"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *)
    echo "Add $BIN_DIR to your PATH:"
    echo "  export PATH=\"$BIN_DIR:\$PATH\""
    ;;
esac
