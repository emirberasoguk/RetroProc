# RetroProc 8086 Assembly for VS Code

Diagnostics, completion, hover, rename, formatting and debugging for emu8086 sources.
The work is done by `retroproc-lsp` and `retroproc-dap`; both come with the retroproc packages.
Put them in `PATH`, or set `retroproc.lspPath` and `retroproc.dapPath`.

## Install

```bash
cd packaging/vscode
npm install
npx vsce package
code --install-extension retroproc-vscode-*.vsix
```

## Debug

Open an `.asm` file and press `F5`. Conditional breakpoints take expressions such as `CX == 0` or `[SI] > 5`,
log points take text such as `ax={AX}`.

To attach, start `retroproc-dap --port 4711 program.asm` and use a configuration with `"request": "attach"`
and `"port": 4711`. To continue from a state file saved by the emulator window, leave the port out and set `"state"` and `"program"`.

`retroproc.locale` switches the help texts and messages between `en` and `tr`.
