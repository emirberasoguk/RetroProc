-- Neovim LSP setup for emu8086-lsp
-- Drop into ~/.config/nvim/plugin/emu8086_lsp.lua (or require from init.lua)

vim.filetype.add({
  extension = {
    asm = "emu8086",
    inc = "emu8086",
  },
})

local config = {
  cmd = { "emu8086-lsp", "--stdio" },
  filetypes = { "emu8086", "asm" },
  root_markers = { ".git", "emu8086.toml" },
}

if vim.lsp and vim.lsp.config and vim.lsp.enable then
  -- Neovim 0.11+ native LSP API
  vim.lsp.config("emu8086_lsp", config)
  vim.lsp.enable("emu8086_lsp")
else
  -- Fallback for older Neovim + nvim-lspconfig
  local ok_lsp, lspconfig = pcall(require, "lspconfig")
  local ok_cfg, configs = pcall(require, "lspconfig.configs")
  if ok_lsp and ok_cfg then
    if not configs.emu8086_lsp then
      configs.emu8086_lsp = {
        default_config = {
          cmd = config.cmd,
          filetypes = config.filetypes,
          root_dir = lspconfig.util.root_pattern(".git", "emu8086.toml"),
        },
      }
    end
    lspconfig.emu8086_lsp.setup({})
  end
end
