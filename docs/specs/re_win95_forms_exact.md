# emu8086 v4.08 Exact Win95/VB6 Forms, PE Binaries & Multi-Window Specification

Authoritative reverse-engineering specification extracted directly from the real **emu8086 v4.08** installation (`$WINEPREFIX/drive_c/emu8086/`) via `rea` MCP (`inspect_pe_resources`, `inspect_pe_imports`, `inspect_native_exports`), VB6 `GuiTable` (`0x00425f28`) binary property stream parsing, and the shipped VB6 `.frm` sources (`DEVICES/DEVELOPER/sources/*.frm`).

---

## 1. PE Binary Inventory (SHA-256, Imports, Exports & Resources via `rea` MCP)

| Binary | Size (bytes) | SHA-256 | PE Type / Base | Key Imports / Exports / Resources (`rea` MCP) |
| :--- | ---: | :--- | :--- | :--- |
| `emu8086.exe` | 2,244,608 | `dba99f7c8795df28be4b153f8e979b0c572ef825d8b70fb779609f8303a055e9` | PE32 x86 (`VB5!` at `0x1ac1c`), base `0x00400000` | **Imports**: `MSVBVM60.DLL` (273 imports, imphash `6efdf4d4f9b24f2068d32b3d14c3cc61`). **Resources**: `RT_ICON` #30001 (32x32 24bpp, 3,240 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (lang 1033, 948 B). |
| `diasm.dll` | 98,304 | `f9bacea9a5c298767d2948d8ae41853af7a011a9d0ca3a0b8cd1165d3f899c22` | PE32 x86 DLL, base `0x10000000` | **Imports**: `KERNEL32.dll` (60 imports, imphash `f362cd953ebc8a8e802750b5b88f3687`). **Exports (5)**: `#1 analyse` (`0x10003280`), `#2 disassemble` (`0x10001070`), `#3 s_Last_analyse_ERROR` (`0x100028a0`), `#4 tfunc` (`0x10001000`), `#5 yur_init_analyser` (`0x10002eb0`). |
| `MicroAsm.dll` | 9,216 | `6424c0a2bae1526d3d1bcc2debfd6f3b3d05fee680b596c8244b7bb9b5f6266e` | PE32 x86 DLL, base `0x00400000` | **Imports**: `KERNEL32.DLL` (`GetLastError`, `FormatMessageA`, `LocalFree`), `USER32.DLL` (`MessageBoxA`) (imphash `fbeea5f767fc7565441ecfdbe059e072`). **Exports (13)**: `#1 ShowErrorMessage` (`0x4010d0`), `#2 ShowLastError` (`0x40110d`), `#3 Copyright_emu8086` (`0x401123`), `#4 MicroAsm_T` (`0x4011f0`), `#5 MicroAsm_FINIT` (`0x40122b`), `#6..#13 MicroAsm_D8_TAB`..`MicroAsm_DF_TAB` (`0x401267`..`0x4028d1`). |
| `DEVICES/LED_Display.exe` | 53,248 | `9351a96e8c9ce845741195b5da86cbf2b90bc50278dde2d1b7c7dd79f873f67e` | PE32 x86 VB6 | **Resources**: `RT_ICON` #30001 (32x32 24bpp, 3,240 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (576 B). |
| `DEVICES/Traffic_Lights.exe` | 53,248 | `583cc005f9981869d5e2f65ad68a4a5b263721829e79e5fb9c165bc86cac6411` | PE32 x86 VB6 | **Resources**: `RT_ICON` #30001 (16x16 24bpp, 872 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (712 B). |
| `DEVICES/Stepper_motor.exe` | 45,056 | `e90b4eba0e4363f3e1660c41d1270a9f174cf19d5a34f3bc2d6491601e2e7c08` | PE32 x86 VB6 | **Resources**: `RT_ICON` #30001 (16x16 24bpp, 872 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (716 B). |
| `DEVICES/Thermometer.exe` | 65,536 | `44b4f69339de48f0faea65b7c557a67e83b89ec9c787d0cb71fe8e000051134a` | PE32 x86 VB6 | **Resources**: Malformed `RT_GROUP_ICON` length mismatch (flagged by `rea` `inspect_pe_resources`). |
| `DEVICES/Robot.exe` | 69,632 | `a5e8a2b294dfc7fa87a51de81d02ac42c66ef9a3ca634a3657e2d5040024cfde` | PE32 x86 VB6 | **Resources**: `RT_ICON` #30001 (16x16 24bpp, 872 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (852 B). |
| `DEVICES/Printer.exe` | 32,768 | `d8cca26d037a384bc084c30a419a0b6bf1aa816171cb1101b40bd394d0bc4a9c` | PE32 x86 VB6 | **Resources**: Malformed `RT_GROUP_ICON` length mismatch (flagged by `rea` `inspect_pe_resources`). |
| `DEVICES/Simple.exe` | 36,864 | `2d87418ea7366c4d3b16f287e947982a88b6ddb1db71331c70f91a9e2cfb8722` | PE32 x86 VB6 | **Resources**: `RT_ICON` #30001 (32x32 24bpp, 3,240 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (552 B). |
| `DEVICES/VGA_STATE.exe` | 28,672 | `6f3644100e51835617d78f7b813067e49d77caecebc26cd75c65bb4736ea5071` | PE32 x86 VB6 | **Resources**: `RT_ICON` #30001 (32x32 24bpp, 3,240 B), `RT_GROUP_ICON` #1, `RT_VERSION` #1 (868 B). |

---

## 2. Exact VB6 Forms in `emu8086.exe` (`GuiTable` at `0x00425f28`, 39 Forms)

All dimensions are extracted directly from the VB6 binary property stream (tag `0x35` 16-byte `ClientRect` in twips, converted at standard Windows 96 DPI: `15 twips = 1 px`). Default Win95/VB6 `BackColor` when omitted is `&H8000000F&` (`#C0C0C0` — `COLOR_BTNFACE`).

| # | Form Name | Exact Caption | ClientSize (twips) | ClientSize (px) | BorderStyle | MaxBtn | MinBtn | Taskbar | BackColor |
| ---: | :--- | :--- | :--- | :--- | :--- | :---: | :---: | :---: | :--- |
| 0 | `frmMain` | `emu8086 - assembler and microprocessor emulator` | `10335 x 10830` | **689 x 722** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 4 | `frmEmulation` | `8086 microprocessor emulator` | `8475 x 5760` | **565 x 384** | `2-Sizable` | True | True | False | `&H8000000F&` (`#C0C0C0`) |
| 6 | `frmScreen` | `emulator screen` | `7350 x 5025` | **490 x 335** | `2-Sizable` | True | True | False | `&H00808080&` (`#808080`) |
| 7 | `frmFLAGS` | `flags` | `1365 x 3855` | **91 x 257** | `4-FixedToolWin` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 21 | `frmFlagAnalyzer` | `lexical flag analyser` | `4215 x 3840` | **281 x 256** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 5 | `ALU` | `ALU - arithmetic & logic unit` | `6435 x 1545` | **429 x 103** | `1-FixedSingle` | False | True | False | `&H00FFFFFF&` (`#FFFFFF`) |
| 38 | `frmFPU` | `FPU` | `2805 x 1680` | **187 x 112** | `2-Sizable` | False | True | True | `&H00FFFFFF&` (`#FFFFFF`) |
| 13 | `frmStack` | `stack` | `2415 x 4020` | **161 x 268** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 17 | `frmVars` | `variables` | `3585 x 3015` | **239 x 201** | `2-Sizable` | True | True | False | `&H8000000F&` (`#C0C0C0`) |
| 20 | `frmEditVariable` | ` edit variable or buffer` | `9645 x 1095` | **643 x 73** | `2-Sizable` | False | False | True | `&H8000000F&` (`#C0C0C0`) |
| 24 | `frmMemory` | `Random Access Memory` | `8115 x 2400` | **541 x 160** | `2-Sizable` | True | True | False | `&H00FFFFFF&` (`#FFFFFF`) |
| 18 | `frmExtendedViewer` | `extended value viewer` | `3855 x 4980` | **257 x 332** | `4-FixedToolWin` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 11 | `frmOrigCode` | `original source code` | `4095 x 3735` | **273 x 249** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 34 | `frmSymbolTableViewer` | `symbol table` | `6330 x 5385` | **422 x 359** | `5-SizableToolWin` | False | False | True | `&H8000000F&` (`#C0C0C0`) |
| 15 | `frmDebugLog` | `debug log - debug.exe emulation` | `10155 x 3135` | **677 x 209** | `2-Sizable` | True | False | False | `&H8000000F&` (`#C0C0C0`) |
| 32 | `frmStopOnCondition` | `stop on condition` | `6300 x 1245` | **420 x 83** | `2-Sizable` | False | True | True | `&H8000000F&` (`#C0C0C0`) |
| 14 | `frmEvaluator` | `calculator - expression evaluator` | `4545 x 3120` | **303 x 208** | `2-Sizable` | True | True | False | `&H8000000F&` (`#C0C0C0`) |
| 28 | `frmEvaluatorHelper` | `calculator help` | `4470 x 2985` | **298 x 199** | `5-SizableToolWin` | False | False | True | `&H00FFFFFF&` (`#FFFFFF`) |
| 12 | `frmBaseConvertor` | `base convertor` | `3690 x 3360` | **246 x 224** | `1-FixedSingle` | False | True | False | `&H8000000F&` (`#C0C0C0`) |
| 30 | `frmASCII_CHARS` | `ascii codes` | `3540 x 2265` | **236 x 151** | `2-Sizable` | False | True | True | `&H00FFFFFF&` (`#FFFFFF`) |
| 31 | `frmScreen_ASCII_CHARMAP` | `256 ascii chars. 8x8 each.` | `2130 x 2265` | **142 x 151** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 8 | `frmOptions` | `options` | `7530 x 4560` | **502 x 304** | `3-FixedDialog` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 10 | `frmAbout` | `about emu8086` | `6405 x 4455` | **427 x 297** | `3-FixedDialog` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 19 | `frmChooseTemplate` | `choose code template` | `6255 x 3930` | **417 x 262** | `3-FixedDialog` | False | False | True | `&H8000000F&` (`#C0C0C0`) |
| 2 | `frmInfo` | `assembler status` | `5955 x 5370` | **397 x 358** | `5-SizableToolWin` | True | True | False | `&H8000000F&` (`#C0C0C0`) |
| 16 | `frmWriteBinToFloppy` | `write .bin file to virtual floppy drive` | `5865 x 3585` | **391 x 239** | `4-FixedToolWin` | False | False | True | `&H8000000F&` (`#C0C0C0`) |
| 23 | `frmSetOutputDir` | `set output directory` | `4440 x 1605` | **296 x 107** | `3-FixedDialog` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 33 | `frmExportHTML` | `export to HTML` | `7515 x 3435` | **501 x 229** | `2-Sizable` | False | True | False | `&H8000000F&` (`#C0C0C0`) |
| 35 | `frmDOS_FILE` | `DTA settings` | `5850 x 6870` | **390 x 458** | `1-FixedSingle` | False | False | True | `&H8000000F&` (`#C0C0C0`) |
| 1 | `frmDat` | `8086 emulator` | `5715 x 1680` | **381 x 112** | `1-FixedSingle` | False | False | True | `&H8000000F&` (`#C0C0C0`) |
| 3 | `frmMacro` | `frmMacro` | `7485 x 4950` | **499 x 330** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 9 | `frm_mBox` | `message` | `5115 x 2460` | **341 x 164** | `2-Sizable` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 22 | `frm16Color_DIALOG` | `select color` | `5580 x 1830` | **372 x 122** | `3-FixedDialog` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 25 | `frmStartUp` | `launching...` | `9120 x 2475` | **608 x 165** | `4-FixedToolWin` | True | True | False | `&H8000000F&` (`#C0C0C0`) |
| 26 | `frmRegister` | ` Registration` | `8175 x 1530` | **545 x 102** | `3-FixedDialog` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 27 | `frmSORRY_2_INTERRUPT` | ` demo version....` | `10500 x 2760` | **700 x 184** | `2-Sizable` | False | False | True | `&H00FFFFFF&` (`#FFFFFF`) |
| 29 | `frmUpdate` | `check for an update` | `8925 x 2625` | **595 x 175** | `3-FixedDialog` | False | False | False | `&H8000000F&` (`#C0C0C0`) |
| 36 | `frmAssemble_ALL_IN_DIR` | `Assemble All Files in Dir` | `3420 x 5175` | **228 x 345** | `2-Sizable` | True | True | True | `&H8000000F&` (`#C0C0C0`) |
| 37 | `frmBatchStatus` | `Form1` | `3435 x 1110` | **229 x 74** | `0-None` | True | True | True | `&H00FFFFFF&` (`#FFFFFF`) |

---

## 3. Exact VB6 Device Forms (`DEVICES/DEVELOPER/sources/*.frm`)

All 8 external virtual devices are standalone Win32 VB6 executables communicating with `emu8086.exe` over shared port I/O (`io.bas` / `C:\emu8086.io`).

| Form / EXE | Exact Caption | ClientSize (twips -> px) | BorderStyle | Max/Min/TB | BackColor | Key Controls (px: `Left, Top, Width x Height`) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `frmLed` (`LED_Display.exe`) | `LED display` | `2475 x 1080` (**165 x 72 px**) | `1-FixedSingle` | Max=False, Min=True, TB=True | `&H00000000&` (`#000000`) | `imgMINUS` (21,8 12x17), 5x `d(0..4)` 7-seg digits (39..134,8 12x17), `Label1` `"port 199 (2 bytes)"` (Verdana 8.25, `#C0C0C0`, 36,41 104x13). |
| `frmTrafficLights` (`Traffic_Lights.exe`) | `Traffic Lights` | `3375 x 3840` (**225 x 256 px**) | `1-FixedSingle` | Max=False, Min=True, TB=True | `&H00000000&` (`#000000`) | `picTL` intersection canvas (3,4 218x194, `#000000`), 4 car sprites (`picCarPic_T_B/L_R/B_T/R_L`), `picStatus` (20,199 184x39, `#FFFFFF`), `lblPort4` `" port 4 (word - 16 bits)"` (Verdana 8.25, `#FFFFFF`, 9,239 205x13). |
| `frmStepperMotor` (`Stepper_motor.exe`) | `stepper-motor on port 7` | `3465 x 2850` (**231 x 190 px**) | `1-FixedSingle` | Max=False, Min=True, TB=True | `&H00FFFFFF&` (`#FFFFFF`) | `picTL` rotor canvas (71,11 88x128), `picStatus` (23,144 184x39), `lblStatus` `"busy"` (Verdana 8.25, 5,100 50x13), `Label7` `"7"` (24,115 8x15). |
| `frmThermometer` (`Thermometer.exe`) | `thermometer & heater - io device` | `4935 x 7995` (**329 x 533 px**) | `1-FixedSingle` | Max=False, Min=True, TB=True | `&H00FFFFFF&` (`#FFFFFF`) | `Column` mercury bar (`#FF0000`, 43,81 7x315), `imgFire`/`FlameCover` (21,433 53x53), `lblTemperature` `"20 °"` (`#FF0000`, 148,79 28x16), `lblPort125` (224,78 65x15 Fixedsys), `txtAirTemperature` (187,271 86x24 Fixedsys), `lblPort127` (222,389 65x15 Fixedsys), `cmdOnOff` `"On"` (236,440 37x20 Tahoma 8.25). |
| `frmRobot` (`Robot.exe`) | `robot on port 9         (3 bytes)` | `4470 x 4005` (**298 x 267 px**) | `1-FixedSingle` | Max=False, Min=True, TB=True | `&H00FFFFFF&` (`#FFFFFF`) | `picTL` 10x8 map grid (4,3 290x194), 3x `picTools` (3/38/72,230 32x32), `picStatus` (110,199 184x65), `lblMessage` (`#FF0000`, 4,200 98x15), context menu `popMapUpMenu` (`Switch Off All Lamps` / `Switch On All Lamps`). |
| `frmPrinter` (`Printer.exe`) | `printer emulation` | `4005 x 5100` (**267 x 340 px**) | `2-Sizable` | Max=False, Min=True, TB=True | `&H8000000F&` (`#C0C0C0`) | `cmdNewPage` `"new page"` (MS Sans Serif 9.75, 4,5 81x25), `Label1` `"printer data port: 130d"` (Verdana 8.25, 99,12 149x13), `picPaper` (Courier 9.75, `#FFFFFF`, 2,39 225x289). |
| `frmSimple` (`Simple.exe`) | `simple io test` | `4050 x 2475` (**270 x 165 px**) | `1-FixedSingle` | Max=False, Min=True, TB=True | `&H8000000F&` (`#C0C0C0`) | `Label7` `"for hexadecimal digits add h suffix"` (26,2 198x13), `txtOUT_B110` (193,22 71x22), `txtOUT_W112` (193,54 71x22), `Label5` `" updating input ports every 100 milliseconds "` (11,85 210x15), `txtIN_B115` (176,110 88x22), `txtIN_W117` (176,138 88x22). |
| `frmVGA_STATE` (`VGA_STATE.exe`) | `VGA STATE` | `1605 x 195` (**107 x 13 px**) | `5-SizableToolWin` | Max=False, Min=False, TB=False | `&H8000000F&` (`#C0C0C0`) | `Label1` `"EMULATION"` (Small Fonts 6.75, 4,0 55x11). |

---

## 4. Exact Multi-Window Spawn & Titlebar (`_` / `□` / `X`) Behavior

In original `emu8086.exe`, every tool window is an **independent top-level Win32 window** (never docked inside a single tab bar):

### 4.1 Spawn Mapping (Toolbar & Menu -> Independent Window)
- **`frmMain` Toolbar**:
  - `cmdNew` -> opens `frmChooseTemplate` (modal FixedDialog).
  - `cmdEmulate` / `cmdCompile_and_Emulate` (`F5`) -> compiles (if needed) and shows `frmEmulation` + `frmOrigCode` (and `frmScreen` automatically on first `INT 10h` / `INT 21h` console output).
  - `cmdOptions` -> opens `frmOptions` (modal FixedDialog).
  - `cmdAbout` -> opens `frmAbout` (modal FixedDialog).
  - `mnuMath`: `multi base calculator` -> `frmEvaluator`; `base converter` -> `frmBaseConvertor`; `ascii codes` -> `frmASCII_CHARS`.
- **`frmEmulation` Aux Quick-Launch Bar & Menus**:
  - `cmdLog` (`debug`, `F11`) -> `frmDebugLog`
  - `cmdVars` (`vars`) -> `frmVars` (double-click variable -> `frmEditVariable`)
  - `cmdStack` (`stack`) -> `frmStack`
  - `cmdShowActualSource` (`source`) -> `frmOrigCode`
  - `cmdFlags` (`flags`) -> `frmFLAGS` (`analyse` button -> `frmFlagAnalyzer`)
  - `cmdALU` (`aux` menu) -> `frmMemory`, `ALU`, `frmFPU`, `frmStopOnCondition`, `frmSymbolTableViewer`, listing
  - `cmdDOS` (`screen`) -> `frmScreen`
  - `mnuView -> extended value viewer` -> `frmExtendedViewer`
  - `mnuVirtualDevices` -> spawns standalone `DEVICES/*.exe` windows (`LED_Display`, `Traffic_Lights`, `Stepper_motor`, `Thermometer`, `Robot`, `Printer`, `Simple`, `VGA_STATE`).

### 4.2 Window Chrome (`_` Minimize, `□` Maximize, `X` Close) Lifecycle
- **`frmMain` (Root IDE Window)**:
  - `_` Minimize: minimizes `frmMain` to taskbar.
  - `□` Maximize: maximizes `frmMain` (resizing `txtInput` editor client area).
  - `X` Close: prompts to save unsaved source, unloads all open child forms (`frmEmulation`, `frmScreen`, `frmFLAGS`, etc.), and **terminates the application**.
- **`frmEmulation` (Emulator Main Window)**:
  - `_` / `□`: standard Win32 minimize/maximize (`BorderStyle = 2-Sizable`, `ShowInTaskbar = False` owned by `frmMain`).
  - `X` Close (or `file -> close the emulator`): stops auto-run timer, hides/closes emulator child tool windows (`frmScreen`, `frmFLAGS`, `frmStack`, `frmVars`, `frmMemory`, `ALU`, `frmFPU`, `frmOrigCode`, `frmDebugLog`), and **hides/unloads `frmEmulation` without exiting `frmMain`**.
- **Auxiliary Tool Windows (`frmScreen`, `frmFLAGS`, `frmFlagAnalyzer`, `ALU`, `frmFPU`, `frmStack`, `frmVars`, `frmMemory`, `frmExtendedViewer`, `frmOrigCode`, `frmSymbolTableViewer`, `frmDebugLog`, `frmStopOnCondition`, `frmEvaluator`, `frmBaseConvertor`, `frmASCII_CHARS`)**:
  - Forms with `MaxButton = False` (`frmFLAGS`, `ALU`, `frmFPU`, `frmExtendedViewer`, `frmSymbolTableViewer`, `frmStopOnCondition`, `frmBaseConvertor`, `frmASCII_CHARS`) have no active maximize button.
  - Forms with `BorderStyle = 4-FixedToolWin` (`frmFLAGS`, `frmExtendedViewer`) or `3-FixedDialog` (`frmOptions`, `frmAbout`) show only the `X` close button.
  - `X` Close on any auxiliary tool window **hides the window** (`Me.Hide` / `Cancel = 1` or re-creatable unload) while preserving emulator state so it can be re-opened immediately from `frmEmulation`.
- **External `DEVICES/*.exe` Windows**:
  - Each device runs as an independent process with `Form_Unload` saving window position (`mWinState.bas`) and exiting only that device process; closing a device never closes `frmMain` or `frmEmulation`.
