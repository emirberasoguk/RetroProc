-- Neovim 0.11+ / 0.12+ configuration for emu8086-lsp & emu8086-dap
-- Build binaries first: cargo build --release --workspace

vim.filetype.add({
  extension = {
    asm = 'asm8086',
    inc = 'asm8086',
  },
})

-- 1. LSP (emu8086-lsp)
vim.lsp.config('emu8086_lsp', {
  cmd = { '/home/emir/Projects/emu8086-replica/target/release/emu8086-lsp', '--locale', 'tr' },
  filetypes = { 'asm8086' },
  root_markers = { '.git', 'emu8086.inc' },
})
vim.lsp.enable('emu8086_lsp')

-- 2. DAP (emu8086-dap) with nvim-dap
local ok, dap = pcall(require, 'dap')
if ok then
  dap.adapters.emu8086 = {
    type = 'executable',
    command = '/home/emir/Projects/emu8086-replica/target/release/emu8086-dap',
  }
  dap.configurations.asm8086 = {
    {
      type = 'emu8086',
      request = 'launch',
      name = 'Debug 8086 Program (emu8086-dap)',
      program = '${file}',
      stopOnEntry = true,
    },
  }
end
