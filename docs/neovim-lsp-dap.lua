-- Neovim 0.11+ / 0.12+ configuration for retroproc-lsp & retroproc-dap
-- Build the binaries first: cargo build --release --workspace
-- Then copy target/release/retroproc-lsp and target/release/retroproc-dap to a directory in PATH.

vim.filetype.add({
  extension = {
    asm = 'asm8086',
    inc = 'asm8086',
  },
})

-- 1. LSP (retroproc-lsp)
vim.lsp.config('retroproc_lsp', {
  cmd = { 'retroproc-lsp', '--locale', 'tr' },
  filetypes = { 'asm8086' },
  root_markers = { '.git', 'emu8086.inc' },
})
vim.lsp.enable('retroproc_lsp')

-- 2. DAP (retroproc-dap) with nvim-dap
local ok, dap = pcall(require, 'dap')
if ok then
  dap.adapters.emu8086 = function(callback, config)
    if config.request == 'attach' then
      -- Start it first: retroproc-dap --port 4711 program.asm
      callback({ type = 'server', host = '127.0.0.1', port = config.port or 4711 })
    else
      callback({ type = 'executable', command = 'retroproc-dap' })
    end
  end
  dap.configurations.asm8086 = {
    {
      type = 'emu8086',
      request = 'launch',
      name = 'Debug 8086 program',
      program = '${file}',
      stopOnEntry = true,
      -- args = 'command line of the program',
      -- input = 'keys typed into the program\n',
    },
    {
      type = 'emu8086',
      request = 'attach',
      name = 'Attach to retroproc-dap on port 4711',
      port = 4711,
    },
  }
  -- Useful calls: dap.toggle_breakpoint(), dap.set_breakpoint('CX == 0'),
  -- dap.set_breakpoint(nil, '3'), dap.set_breakpoint(nil, nil, 'ax={AX}'),
  -- dap.continue(), dap.pause(), dap.step_over(), dap.step_into(), dap.step_out(),
  -- dap.step_back(), dap.restart(), dap.terminate().
end
