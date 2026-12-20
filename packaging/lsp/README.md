# retroproc-lsp Packaging & Editor Setup

`retroproc-lsp` is a Language Server Protocol server for 8086 / emu8086 assembly.

## Installation

### Prebuilt Binaries (All Platforms)
Download the archive for your platform from GitHub Releases:
- **Windows:** `x86_64-pc-windows-msvc.zip` / `aarch64-pc-windows-msvc.zip`
- **macOS:** `x86_64-apple-darwin.tar.gz` / `aarch64-apple-darwin.tar.gz`
- **Linux (static musl, any distro):** `x86_64-unknown-linux-musl.tar.gz` / `aarch64-unknown-linux-musl.tar.gz`

### Linux & macOS (Build from Repo)
```bash
./packaging/lsp/install.sh
# Or install a downloaded binary:
./packaging/lsp/install.sh --bin /path/to/retroproc-lsp
```

### Windows (PowerShell)
```powershell
.\packaging\retroproc-lsp\install.ps1 -AddToPath
```

### Distro Packages
- **Arch / CachyOS / Manjaro:**
  ```bash
  cd packaging/lsp/arch && makepkg -si
  ```
- **Debian / Ubuntu / Mint:**
  ```bash
  ./packaging/lsp/deb/build-deb.sh
  sudo apt install ./retroproc-lsp_*.deb
  ```
- **Fedora / RHEL / openSUSE:**
  Use `packaging/lsp/rpm/retroproc-lsp.spec` with `rpmbuild -ba`.

---

## Editor Integration

### VS Code
See [`packaging/vscode`](../retroproc-vscode/README.md).

### Neovim (0.11+ & `nvim-lspconfig`)
Copy `packaging/lsp/nvim/retroproc_lsp.lua` to `~/.config/nvim/plugin/retroproc_lsp.lua`.

### Helix (`~/.config/helix/languages.toml`)
```toml
[language-server.retroproc-lsp]
command = "retroproc-lsp"
args = ["--stdio"]

[[language]]
name = "emu8086"
scope = "source.asm"
file-types = ["asm", "inc"]
language-servers = ["retroproc-lsp"]
```

### Zed (`~/.config/zed/settings.json`)
```json
{
  "lsp": {
    "retroproc-lsp": {
      "binary": {
        "path": "retroproc-lsp",
        "arguments": ["--stdio"]
      }
    }
  }
}
```

### VS Code
Configure any generic LSP client extension to launch `retroproc-lsp --stdio` for `.asm` and `.inc` files.
