# emu8086 Assembly for VS Code

Diagnostics, completion, hover, rename, formatting and debugging for emu8086 sources.
The work is done by `emu8086-lsp` and `emu8086-dap`; both come with the emu8086-native packages.
Put them in `PATH`, or set `emu8086.lspPath` and `emu8086.dapPath`.

## Install

```bash
cd packaging/emu8086-vscode
npm install
npx vsce package
code --install-extension emu8086-vscode-*.vsix
```

## Debug

Open an `.asm` file and press `F5`. Conditional breakpoints take expressions such as `CX == 0` or `[SI] > 5`,
log points take text such as `ax={AX}`.

To attach, start `emu8086-dap --port 4711 program.asm` and use a configuration with `"request": "attach"`
and `"port": 4711`. To continue from a state file saved by the emulator window, leave the port out and set `"state"` and `"program"`.

`emu8086.locale` switches the help texts and messages between `en` and `tr`.
