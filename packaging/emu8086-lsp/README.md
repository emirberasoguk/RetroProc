# emu8086-lsp Packaging & Editor Setup

`emu8086-lsp` is a Language Server Protocol server for 8086 / emu8086 assembly.

## Installation

### Prebuilt Binaries (All Platforms)
Download the archive for your platform from GitHub Releases:
- **Windows:** `x86_64-pc-windows-msvc.zip` / `aarch64-pc-windows-msvc.zip`
- **macOS:** `x86_64-apple-darwin.tar.gz` / `aarch64-apple-darwin.tar.gz`
- **Linux (static musl, any distro):** `x86_64-unknown-linux-musl.tar.gz` / `aarch64-unknown-linux-musl.tar.gz`

### Linux & macOS (Build from Repo)
```bash
./packaging/emu8086-lsp/install.sh
# Or install a downloaded binary:
./packaging/emu8086-lsp/install.sh --bin /path/to/emu8086-lsp
```

### Windows (PowerShell)
```powershell
.\packaging\emu8086-lsp\install.ps1 -AddToPath
```

### Distro Packages
- **Arch / CachyOS / Manjaro:**
  ```bash
  cd packaging/emu8086-lsp/arch && makepkg -si
  ```
- **Debian / Ubuntu / Mint:**
  ```bash
  ./packaging/emu8086-lsp/deb/build-deb.sh
  sudo apt install ./emu8086-lsp_*.deb
  ```
- **Fedora / RHEL / openSUSE:**
  Use `packaging/emu8086-lsp/rpm/emu8086-lsp.spec` with `rpmbuild -ba`.

---

## Editor Integration

### VS Code
See [`packaging/emu8086-vscode`](../emu8086-vscode/README.md).

### Neovim (0.11+ & `nvim-lspconfig`)
Copy `packaging/emu8086-lsp/nvim/emu8086_lsp.lua` to `~/.config/nvim/plugin/emu8086_lsp.lua`.

### Helix (`~/.config/helix/languages.toml`)
```toml
[language-server.emu8086-lsp]
command = "emu8086-lsp"
args = ["--stdio"]

[[language]]
name = "emu8086"
scope = "source.asm"
file-types = ["asm", "inc"]
language-servers = ["emu8086-lsp"]
```

### Zed (`~/.config/zed/settings.json`)
```json
{
  "lsp": {
    "emu8086-lsp": {
      "binary": {
        "path": "emu8086-lsp",
        "arguments": ["--stdio"]
      }
    }
  }
}
```

### VS Code
Configure any generic LSP client extension to launch `emu8086-lsp --stdio` for `.asm` and `.inc` files.
