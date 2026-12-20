-- Neovim LSP setup for retroproc-lsp
-- Drop into ~/.config/nvim/plugin/retroproc_lsp.lua (or require from init.lua)

vim.filetype.add({
  extension = {
    asm = "emu8086",
    inc = "emu8086",
  },
})

local config = {
  cmd = { "retroproc-lsp", "--stdio" },
  filetypes = { "emu8086", "asm" },
  root_markers = { ".git", "retroproc.toml" },
}

if vim.lsp and vim.lsp.config and vim.lsp.enable then
  -- Neovim 0.11+ native LSP API
  vim.lsp.config("retroproc_lsp", config)
  vim.lsp.enable("retroproc_lsp")
else
  -- Fallback for older Neovim + nvim-lspconfig
  local ok_lsp, lspconfig = pcall(require, "lspconfig")
  local ok_cfg, configs = pcall(require, "lspconfig.configs")
  if ok_lsp and ok_cfg then
    if not configs.retroproc_lsp then
      configs.retroproc_lsp = {
        default_config = {
          cmd = config.cmd,
          filetypes = config.filetypes,
          root_dir = lspconfig.util.root_pattern(".git", "retroproc.toml"),
        },
      }
    end
    lspconfig.retroproc_lsp.setup({})
  end
end
