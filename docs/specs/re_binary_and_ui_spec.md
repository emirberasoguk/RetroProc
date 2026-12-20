# emu8086 v4.08 Binary, Assembler, Disassembler & UI Reverse-Engineering Specification

This specification documents the exact binary architecture, assembler encoding choices, disassembler tables, MZ `.EXE` / `.COM` / `.BIN` image formats, initial CPU/memory state, and VB6 UI layout extracted from the real **emu8086 v4.08** installation (`$WINEPREFIX/drive_c/emu8086/`) and empirical probes against `emu8086_assemble_real` and `emu8086_run`.

---

## 1. PE Binary Inventory & Module Architecture

| Binary | Format / Base | Size / Scope | Role in emu8086 v4.08 |
| :--- | :--- | :--- | :--- |
| `emu8086.exe` | 32-bit x86 PE, VB6 native (`VB5!` at `0x1ac1c`), base `0x00400000` | 2,244,608 bytes; `ObjectTable` (`0x00435018`) has 87 objects (39 VB6 forms, 48 modules/classes); `GuiTable` (`0x00425f28`, stride `0x50`) | Main IDE (`frmMain`), 8086 assembler (`mInstructions`, `mDefinition`, `mBuild_Executable`, `mCompMacro`), CPU emulator & debugger (`frmEmulation`, `RAM`, `mStepBack`, `mTrapping`, `mHW_INT`, `mDOS_FILE`, `mDOS_MEMORY_BLOCKS`, `mFPU`), and embedded FASM 1.64 wrapper (`mFASM`, `frmAbout` credits Flat Assembler 1.64). |
| `diasm.dll` | 32-bit x86 PE DLL, base `0x10000000` | 284 strings; primary 256-entry opcode table at `0x1000d598` (stride `0x5f` = 95 bytes) | Instruction disassembler and analyser (`disassemble`, `analyse`, `yur_init_analyser`, `s_Last_analyse_ERROR`, `Copyright_emu8086`). |
| `MicroAsm.dll` | 32-bit x86 PE DLL | ~9 KB | x87 FPU opcode lookup tables (`MicroAsm_T`, `MicroAsm_FINIT`, `MicroAsm_D8_TAB` through `MicroAsm_DF_TAB`, `Copyright_emu8086`, `ShowErrorMessage`, `ShowLastError`). |
| `FASM.EXE` / `bin/` | External / bundled | `emu8086.ini` + `mFASM` | Optional Flat Assembler mode (`use Flat Assembler / Intel syntax`). |

### Key `emu8086.exe` Internal Routines & Data Locations
- **MZ EXE Header Builder**: `0x004c5a00..0x004c7e40` (strings `EXE HEADER - bytes from 0000 to ` at `0x00441954`, xref `0x004c5f9c`; checksum accumulator `0x004c5410` using globals `0x6215b0` checksum and `0x6215ac` high-byte toggle).
- **Executable / Image Loader (`loadFiletoEmULATE`)**: `0x004ea000..0x004ed9f0` (handles `.COM`, `.EXE`, `.BIN`, `.BOOT`, `.binf`; COM segment `0x700` at `0x004ea292`, COM/BIN register & PSP setup at `0x004ed850..0x004ed950`, EXE header parse & relocations at `0x004ec400..0x004ecaa0`).
- **`SCREEN_HOTKEYS` INI Handler**: `0x004cca80..0x004ccb75` (string at `0x00440a1c`, xref `0x004ccb0a`, defaults `SCREEN_HOTKEYS=false`).

---

## 2. Exact Assembler Encoding Specification (`emu8086_assemble_real` Parity)

The replica assembler must match emu8086 v4.08 byte-for-byte on opcode selection, direction bit (`d`), ModR/M ordering, immediate sign-extension, and branch rewrites.

### 2.1 Output Mode Directives & Defaults
- `#MAKE_COM#` or `ORG 100h`: produces `.com` binary starting at `ORG 0x0100`.
- `#MAKE_EXE#`: produces MZ `.exe` binary (512-byte header + paragraph-aligned segment image).
  - `.MODEL SMALL` emits segments in exact order: **`.STACK`**, **`.DATA`**, **`.CODE`** (e.g., `STACK` at paragraph `0000h`, `DATA` at `0010h` for `.STACK 100h`, `CODE` after `DATA`).
  - Explicit `SEGMENT` / `ENDS` blocks preserve **source declaration order** (verified in `test_seg.exe_.symbol`: `DATA` at `00000`, `STACK` at `00001`, `CODE` at `00011`), each padded with `0x00` to a 16-byte paragraph boundary.
- `#MAKE_BIN#` / `#MAKE_BOOT#`: produces raw binary at specified `ORG` (or `default.binf` `0100:0000` / boot `0000:7C00`).
- **No `ORG` and no `#MAKE_*#` directive**: produces `.bin_` raw binary at offset `0000` (not `.com`).

### 2.2 Register-to-Register Direction Bit (`d`) & Accumulator Short Forms
- **Register-to-Register 2-byte instructions** (`ADD`, `OR`, `ADC`, `SBB`, `AND`, `SUB`, `XOR`, `CMP`, `MOV`, `XCHG`):
  - **emu8086 sets direction bit `d = 1` (`reg` is destination, `r/m` is source)** for `reg, reg` ALU and `MOV` instructions!
  - Verified example (`noname.com_.list`): `SUB AL, BL` encodes as `2A C3` (`0x2A` = `SUB r8, r/m8` with `d=1`, ModR/M `11 000 011` = `AL, BL`), rather than `28 D8` (`d=0`).
  - Same `d = 1` convention applies to `MOV reg, reg` (`8A` / `8B`), `ADD` (`02` / `03`), `OR` (`0A` / `0B`), `ADC` (`12` / `13`), `SBB` (`1A` / `1B`), `AND` (`22` / `23`), `XOR` (`32` / `33`), `CMP` (`3A` / `3B`).
- **Accumulator (`AL` / `AX`) with Immediate**:
  - Uses short accumulator opcodes for `AL`/`AX`:
    - `ADD`: `04 ib` / `05 iw`
    - `OR`: `0C ib` / `0D iw`
    - `ADC`: `14 ib` / `15 iw`
    - `SBB`: `1C ib` / `1D iw`
    - `AND`: `24 ib` / `25 iw`
    - `SUB`: `2C ib` / `2D iw`
    - `XOR`: `34 ib` / `35 iw`
    - `CMP`: `3C ib` / `3D iw`
    - `TEST`: `A8 ib` / `A9 iw`
  - **Note on `83 /reg ib` (sign-extended 8-bit immediate)**:
    - Non-`AX` 16-bit registers and memory operands use `83 /reg ib` when the signed immediate fits in `[-128, 127]` (`0xFF80..0x007F` or `-128..127`), and `81 /reg iw` otherwise.
    - 8-bit operands use `80 /reg ib`.
- **`MOV` Special Forms**:
  - `MOV r8, imm8`: `B0 + reg, ib`
  - `MOV r16, imm16`: `B8 + reg, iw`
  - `MOV AL/AX, [disp16]` and `MOV [disp16], AL/AX` (direct memory offset without base/index register): short forms `A0 iw`, `A1 iw`, `A2 iw`, `A3 iw` (with segment override prefix if non-`DS` segment specified).
  - `MOV mem, imm8/imm16`: `C6 /0 ib`, `C7 /0 iw`.
  - `MOV r/m16, Sreg` / `MOV Sreg, r/m16`: `8C /sreg`, `8E /sreg`.
- **`XCHG`**:
  - `XCHG AX, r16` / `XCHG r16, AX`: 1-byte `90 + reg` (`91..97`, with `XCHG AX, AX` = `90`).
  - `XCHG r8, r/m8` / `XCHG r16, r/m16`: `86` / `87`.
- **`INC` / `DEC`**:
  - `INC r16` / `DEC r16`: 1-byte `40 + reg` / `48 + reg`.
  - `INC r8` / `DEC r8` and memory operands: `FE /0`, `FE /1`, `FF /0`, `FF /1`.
- **`LEA`**:
  - `LEA r16, mem`: `8D /r` (ModR/M `reg = dst`, `r/m = mem`).

### 2.3 Shifts, Rotates, `PUSH`/`POP`, and 186/286 Extensions
- **Immediate Shifts/Rotates (`ROL`, `ROR`, `RCL`, `RCR`, `SHL`/`SAL`, `SHR`, `SAR`)**:
  - Count `1`: `D0 /op` (8-bit) or `D1 /op` (16-bit).
  - Count `CL`: `D2 /op` (8-bit) or `D3 /op` (16-bit).
  - Immediate count `n > 1` (186+): supported via `C0 /op ib` / `C1 /op ib` (confirm against 8086 strict mode: emu8086 supports 186 instructions including `C0/C1`, `60 PUSHA`, `61 POPA`, `68 PUSH iw`, `6A PUSH ib`, `69/6B IMUL`, `6C..6F INS/OUTS`, `C8/C9 ENTER/LEAVE`).
- **`PUSH` / `POP`**:
  - `PUSH r16` / `POP r16`: `50 + reg` / `58 + reg`.
  - `PUSH Sreg` / `POP Sreg` (`ES/CS/SS/DS`): `06/07`, `0E`, `16/17`, `1E/1F`.
  - `PUSH mem` / `POP mem`: `FF /6` / `8F /0`.
  - `PUSH imm`: uses `6A ib` if signed value fits in `-128..127`, else `68 iw`.
  - **`PUSH OFFSET label` quirk**: when `OFFSET label` evaluates to `>= 0x0080` (e.g., `.COM` address `0x0100+`), emu8086 treats `OFFSET` as a 16-bit value (`68 iw`); if the resolved offset is `< 0x80` (e.g., `0x0000..0x007F`), check `0x6A` vs `0x68` (notably `0x80` itself is positive 128 -> requires `68 80 00`, because `6A 80` would sign-extend to `0xFF80`).
- **Control Flow & Branch Rewrites**:
  - `CALL rel16`: `E8 cw`; `CALL ptr16:16`: `9A cd`; `CALL r/m16`: `FF /2`.
  - `RET` / `RET imm16`: `C3` / `C2 iw`; `RETF` / `RETF imm16`: `CB` / `CA iw`.
  - `INT 3`: `CC` (1-byte) vs `INT imm8`: `CD ib`.
  - `JMP rel8` (`EB cb`) vs `JMP rel16` (`E9 cw`): short `EB` when signed displacement fits in `[-128, 127]`, otherwise near `E9`.
  - **Out-of-range conditional jumps (`Jcc`)**: 8086 has no `0F 8x` near conditional jumps. When a `Jcc` target is outside `[-128, +127]`, emu8086 automatically rewrites it into a **5-byte sequence**:
    - `<inverted_Jcc> +3` (`7x^1, 03`) followed by `JMP near target` (`E9, rel16`).
    - Covers all 16 condition codes (`70..7F`: `JO/JNO`, `JB/JNB`, `JZ/JNE`, `JBE/JNBE`, `JS/JNS`, `JPE/JPO`, `JL/JNL`, `JLE/JNLE`).
  - `LOOP` (`E2`), `LOOPE`/`LOOPZ` (`E1`), `LOOPNE`/`LOOPNZ` (`E0`), `JCXZ` (`E3`): short `rel8` only (`-128..+127`).
- **BCD / Prefix / Sync Instructions**:
  - `AAM` / `AAD`: `D4 0A` / `D5 0A` (or `D4 ib` / `D5 ib` if base operand given).
  - `LOCK` (`F0`), `WAIT` / `FWAIT` (`9B`), `REP`/`REPE`/`REPZ` (`F3`), `REPNE`/`REPNZ` (`F2`).

---

## 3. Exact MZ `.EXE` Header, Relocation, Checksum & `.COM` Format

Verified directly against `emu8086.exe` (`0x004c5ed0..0x004c7e40`) and `MyBuild/test_seg.exe_` (`800` bytes).

### 3.1 MZ `.EXE` Layout (512-byte Fixed Header + Paragraph-Aligned Image)
Header is always `0x20` paragraphs = **512 bytes** (`0x0000..0x01FF`):

| Offset | Size | Field | emu8086 v4.08 Exact Value / Formula |
| :--- | :--- | :--- | :--- |
| `0x00` | 2 | `e_magic` | `0x5A4D` (`"MZ"`) |
| `0x02` | 2 | `e_cblp` | `(512 + image_size) mod 512` = `image_size mod 512` (verified `0x0120` for 288-byte image = 800 total) |
| `0x04` | 2 | `e_cp` | `1 + ceil(image_size / 512)` (verified `0x0002` for 800-byte file) |
| `0x06` | 2 | `e_crlc` | Number of relocation entries (e.g. `0x0001` for `MOV AX, DATA`) |
| `0x08` | 2 | `e_cparhdr` | `0x0020` (32 paragraphs = 512 bytes) |
| `0x0A` | 2 | `e_minalloc` | `0x0000` (hardcoded `00 00` in `emu8086.exe` at `0x4c6796`, `0x4c67e4`) |
| `0x0C` | 2 | `e_maxalloc` | `0xFFFF` (hardcoded `FF FF` in `emu8086.exe` at `0x4c6832`, `0x4c6892`) |
| `0x0E` | 2 | `e_ss` | Initial `SS` relative to load segment (paragraph offset of `STACK` segment) |
| `0x10` | 2 | `e_sp` | Initial `SP` (size in bytes of `STACK` segment, e.g., `0x0100` for `STACK 100h` / `DW 128 DUP(?)`) |
| `0x12` | 2 | `e_csum` | Checksum (see Section 3.2) |
| `0x14` | 2 | `e_ip` | Initial `IP` (offset of `END <entry>` label within `CODE` segment, typically `0x0000`) |
| `0x16` | 2 | `e_cs` | Initial `CS` relative to load segment (paragraph offset of `CODE` segment) |
| `0x18` | 2 | `e_lfarlc` | `0x001E` (30) |
| `0x1A` | 2 | `e_ovno` | `0x0000` |
| `0x1C` | 2 | Signature | `0x0001` (labeled `signature` in listing) |
| `0x1E` | `4 * e_crlc` | Relocations | Each entry: `uint16 offset_in_segment`, `uint16 segment_paragraph_anchor` (e.g. `0x0001, 0x0011` for `MOV AX, DATA` at `CODE:0000`) |
| `0x1E + 4*e_crlc .. 0x1FF` | var | Reserved padding | All `0x00` bytes up to `0x01FF` |

### 3.2 Exact MZ `.EXE` Checksum Formula (`e_csum`)
Extracted from `0x004c5410` and `0x004c5ed4..0x004c7ad9` and verified to match `test_seg.exe_` (`0x221D`):
1. Initialize `acc = 0xFFFF`, `highbyte = False`.
2. Feed every byte of `image` (`exe[512:]`); if `len(image)` is odd, feed one trailing `0x00` byte.
3. Feed header bytes `0x00..0x11` (skipping `0x0A..0x0B` `e_minalloc` which is `0x0000` anyway, and `0x12..0x13` `e_csum`) and `0x14..(0x1E + 4 * e_crlc - 1)` (the `0x00` padding from `0x1E + 4*e_crlc` to `0x1FF` is not fed, which adds 0).
4. Each byte toggles `highbyte`: even byte subtracts `b`, odd byte subtracts `b * 256`, masked to 16-bit (`& 0xFFFF`).
5. Equivalent closed form:
   $$\text{e\_csum} = (0x\text{FFFF} - \sum \text{uint16\_le}(\text{image}_{\text{even\_padded}}) - \sum \text{uint16\_le}(\text{header}[0..0x11, 0x14..0x1E+4\cdot e\_crlc-1])) \bmod 65536$$

### 3.3 Compiler Auxiliary Artifacts (`.list`, `.symbol`, `.debug`)
- **`.list`**: Header banner `EMU8086 GENERATED LISTING. MACHINE CODE <- SOURCE.`, `<filename> -- emu8086 assembler version: 4.08`, timestamp `[ MM/DD/YYYY -- H:MM:SS AM/PM ]`, columns `[LINE]     LOC: MACHINE CODE                          SOURCE`, plus `EXE HEADER - bytes from 0000 to 01FF inclusive.` for `.exe`.
- **`.symbol`**: Header `< THE SYMBOL TABLE >  <filename>  --  emu8086 assembler version: 4.08`, tab-separated columns `Name`, `Offset`, `Size`, `Type`, `Segment` (`SEGMENT` has `Size=-5, Segment=(ITSELF)`, `LABEL` has `Size=-1`, `VAR` has byte element size `1/2/...`).
- **`.debug`**: Binary array of 24-byte (`6 x int32`) records, one per source line: `(src_char_offset, src_char_len, line_idx, line_idx, bin_offset_or_-1, byte_count)`.

### 3.4 Initial CPU & Memory State on Load (Verified from `emu8086.exe` `0x4ea26a..0x4ed950`)
- **`.COM` File**:
  - Loaded at `0700:0100` (`CS = DS = ES = SS = 0700h`, `IP = 0100h`).
  - PSP initialized at `0700:0000`: `[0700:0000] = CD 20` (`INT 20h`, written at `0x4ed888..0x4ed8f2`).
  - `SP = FFFEh` (`0x4ed8f7: movw $0xFFFE, 0xd2(%esi)`), with `[0700:FFFE] = 0000h` so `RET` jumps to `0700:0000` (`INT 20h`). *(Note: `emu8086_run` Python MCP wrapper sets `SP=FFFCh`; real `emu8086.exe` sets `SP=FFFEh`.)*
- **`.EXE` File**:
  - Load segment `load_seg = 0710h` (`0x4ea26a`).
  - PSP at `0700:0000..00FF` (`DS = ES = load_seg - 10h = 0700h` at `0x4ec9b5..0x4ec9c8`).
  - `SS = 0710h + e_ss`, `SP = e_sp`, `CS = 0710h + e_cs`, `IP = e_ip`.
  - Each relocation `(off, seg)` adds `0710h` to the 16-bit word at `(0710h + seg):off`.
- **`.BIN` / `.BOOT` File**:
  - `.BIN` defaults to `default.binf`: `CS:IP = 0100:0000`, `SP = FFFEh` (or custom `.binf` values).
  - `.BOOT` loads 512 bytes at `0000:7C00` (`0x4ea8f..0x4eaac9` pushes `0x200` and `0x7C00`), `CS = 0000h`, `IP = 7C00h`.

---

## 4. `diasm.dll` & `MicroAsm.dll` Disassembler Specification

### 4.1 `diasm.dll` Table Layout
- **Primary 256-entry Opcode Table** at `0x1000d598`: 256 records of `0x5F` (95) bytes each.
  - Key fields per entry: `case` (dispatch kind: `0` = group/FPU ModR/M `reg` decode, `8` = `MOV` Sreg, `10` = ModR/M `r/m, reg` or `reg, r/m`, `11` = `rel8` jump/loop, `12` = `imm8` / `AL, imm8` / `r8, imm8`, `13` = `imm16` / `AX, imm16` / `r16, imm16`, `14` = `far ptr16:16`, `15` = `rel16`, `16` = 1-byte / implicit operand, `17` = `AAM`/`AAD` base byte, `18` = `A0..A3` `AL/AX <-> [disp16]`, `21` = `0F` ext op), `b1` (group table / imm sub-selector), `d` (`0` or `1` or `255`), `w` (`1` = byte, `0` = word), and ASCII mnemonic string.
- **Group Sub-Mnemonic Tables** (8 entries x 10 bytes for ModR/M `reg` 0..7):
  - `80/81/83`: `ADD`, `OR`, `ADC`, `SBB`, `AND`, `SUB`, `XOR`, `CMP`
  - `8F`: `/0 = POP`
  - `C0/C1/D0/D1/D2/D3`: `ROL`, `ROR`, `RCL`, `RCR`, `SHL`, `SHR`, `(invalid)`, `SAR`
  - `C6/C7`: `/0 = MOV`
  - `F6/F7`: `TEST`, `(invalid)`, `NOT`, `NEG`, `MUL`, `IMUL`, `DIV`, `IDIV`
  - `FE`: `INC`, `DEC`
  - `FF`: `INC`, `DEC`, `CALL`, `CALL FAR`, `JMP`, `JMP FAR`, `PUSH`
- **Register & Effective Address Formatting Tables** (`0x1000d144..0x1000d298`):
  - Segment registers: `'ES'`, `'CS'`, `'SS'`, `'DS'`
  - 8-bit registers: `'AL'`, `'CL'`, `'DL'`, `'BL'`, `'AH'`, `'CH'`, `'DH'`, `'BH'`
  - 16-bit registers: `'AX'`, `'CX'`, `'DX'`, `'BX'`, `'SP'`, `'BP'`, `'SI'`, `'DI'`
  - EA strings (`mod=00`, no disp): `'[BX + SI]'`, `'[BX + DI]'`, `'[BP + SI]'`, `'[BP + DI]'`, `'[SI]'`, `'[DI]'`, `''` (direct disp16 for `r/m=6`), `'[BX]'`
  - EA strings (`mod=01` / `mod=10`, with disp): `'[BX + SI] + '`, `'[BX + DI] + '`, `'[BP + SI] + '`, `'[BP + DI] + '`, `'[SI] + '`, `'[DI] + '`, `'[BP] + '`, `'[BX] + '` (note spaces around `+`).
- **Undefined / Unassigned Opcodes**: `0x62`, `0x63`, `0x64..0x67` (`DB 64h..DB 67h`), `0xD6` (`DB `), `0xF1` (`DB `).

### 4.2 `MicroAsm.dll` FPU Tables
- Exports `MicroAsm_D8_TAB`..`MicroAsm_DF_TAB`, `MicroAsm_T`, `MicroAsm_FINIT`.
- `diasm.dll` maps primary opcodes `0xD8..0xDF` (`case=0`, defaults `'FADD d'`, `'FLD d'`, `'FIADD d'`, `'FILD d'`, `'FADD q'`, `'FLD q'`, `'FIADD '`, `'FILD '`) and delegates ModR/M x87 decoding to `MicroAsm.dll` tables.

---

## 5. Complete UI Specification (Forms, Menus, Toolbars & Shortcuts)

Extracted directly from `ObjectTable` (87 objects), `GuiTable` (39 forms), `frmMain` (`0x778bc..0x81862`), and `frmEmulation` (`0x6e4d8..0x72bfe`).

### 5.1 Main IDE Window (`frmMain`: `"emu8086 - assembler and microprocessor emulator"`)
- **Editor Control**: `txtInput` (`CodeMaxCtl.CodeMax`), `StatusBar1`, `frameLoading` (`Loading...`), `Combo_output_type` (`make COM`, `make EXE`, `make BIN`, `make BOOT`), `lst_Source`, `lst_Precompiled`, `lst_Segment_Sizes`, `lst_Relocation_Table`, `lst_EQU`.
- **Toolbar Buttons**:
  - `cmdNew` ("New" / "New Source Code")
  - `cmdLoad` ("Open" / "Open Source Code")
  - `cmdSave` ("Save" / "Save Source Code")
  - `cmdCompile` ("Compile" / "Compile the Source Code and build an executable")
  - `cmdEmulate` ("Emulator")
  - `cmdCompile_and_Emulate` ("Compile and Emulate")
  - `cmdOptions` ("Options" / "Font and other Settings")
  - `cmdHelp` ("Documentation and Tutorials")
  - `cmdAbout` ("About" / "About Box & Home page URL")
- **Menu Tree & Exact Shortcuts**:
  - **file** (`mnuFile`):
    - `new` -> `com template`, `exe template`, `bin template`, `boot template`, `empty`
    - `examples` -> `Hello, world`, `add / subtract`, `calculate sum`, `compare numbers`, `binary, hex and octal values`, `traffic lights`, `palindrome`, `LED display test`, `stepper motor`, `simple i/o`, `more examples...`
    - `open...`, `save`, `save as...`, `print...`, `export to HTML...`, Recent 1..4, `exit`
  - **edit** (`mnuEdit`):
    - `undo`, `redo`, `cut`, `copy`, `paste`, `select all`
    - `find...` (`Ctrl+F`), `find next` (`F3`), `replace...` (`Ctrl+H`), `go to line...` (`Ctrl+G`)
    - `indent` (`Tab`), `outdent` (`Shift+Tab`), `comment block` (`Ctrl+Q`), `uncomment block` (`Ctrl+W`)
    - `advanced editor macros` -> `Play Macro 1..10`, `Repeat Next Command...` (`Ctrl+R`), `Record new Keystroke Macro`
    - `advanced` -> `show line numbers`, `tabify selection`, `untabify selection`, `lowercase selection` (`Ctrl+L`), `uppercase selection` (`Ctrl+U`), `display whitespace`
    - `bookmarks` -> `toggle bookmark` (`Ctrl+F2`), `previous bookmark` (`Shift+F2`), `next bookmark` (`F2`), `jump to first`, `jump to last`, `clear all bookmarks`
  - **assembler** (`popCompile`):
    - `compile`, `compile and load in the emulator` (`F5`), `fasm`, `set output directory...`
  - **emulator** (`popEmulator`):
    - `show emulator`, `assemble and load in the emulator`
  - **math** (`mnuMath`):
    - `multi base calculator`, `base converter`, `ascii codes`
  - **help** (`mnuHelp`):
    - `documentation and tutorials` (`F1`), `check for an update...`, `about...`

### 5.2 Emulator Window (`frmEmulation`: `"8086 microprocessor emulator"`)
- **Primary Layout Panes & Controls**:
  - **Toolbar**: `cmdLoad` ("Load"), `cmdReload` ("reload"), `cmdBack` ("step back"), `cmdStep` ("single step"), `chkAutoStep` ("run"), `sliderSTEPDELAY` (`step delay ms: 0`), `cmdReset` ("reset").
  - **Aux Quick-Launch Bar**: `cmdLog` ("debug"), `cmdVars` ("vars"), `cmdStack` ("stack"), `cmdShowActualSource` ("source"), `cmdFlags` ("flags"), `cmdALU` ("aux"), `cmdDOS` ("screen").
  - **Registers Panel (`fraRegisters`)**: editable hex fields `txtAL`/`txtAH`, `txtBL`/`txtBH`, `txtCL`/`txtCH`, `txtDL`/`txtDH`, `txtCS`, `txtIP`, `txtSS`, `txtSP`, `txtBP`, `txtSI`, `txtDI`, `txtDS`, `txtES`.
  - **Disassembly Pane**: `txtDisAddr` (`0000:0000`), `picDisList` + `scrollDis` (highlights current `CS:IP` instruction and breakpoints).
  - **Integrated Memory Pane**: `txtIntegratedMemoryAddr` (`0000:0000`), `picMemList` + `scrollMem`, `lblHW_INTERRUPT` (`hardware interrupt: NN`), `picWaitingForInput` (`waiting for input` + `cmdStopInput` "stop").
- **Menu Tree & Exact Shortcuts**:
  - **file** (`popLoad`): `load executable...`, `reload` (`F4`), `examples`, `reset emulator and ram`, `set command line parameters`, `save the emulator's state`, `load from previous state`, Recent 1..4, `close the emulator`
  - **math** (`mnuMath`): `multi base calculator`, `base converter`
  - **debug** (`mnuDebug`):
    - `single step` (`F8`)
    - `step over` (`Shift+F8`)
    - `step back` (`F6`)
    - `stop on condition...`
    - `run until (...)` (`Ctrl+F8`)
    - `run` (`F9`)
    - `stop`
    - `set break point (...)`, `clear break point`, `show current break point`
    - `show current instruction (at CS:IP)` (`F7`)
    - `set CS:IP to selected position (????:????)` (`Ctrl+Shift+F7`)
  - **view** (`mnuView`): `log and debug.exe emulation` (`F11`), `extended value viewer`, `stack`, `variables`, `memory`, `symbol table`, `listing`, `original source code`
  - **options** (`mnuOptions`): `arithmetic && logical unit`, `flags`, `lexical flag analyzer`, `ascii codes`, `emulator screen`
  - **external** (`mnuExternal`): `start debug.exe (external)` (`F12`), `command prompt (external)`, `run (external)`
  - **virtual devices** (`mnuVirtualDevices`): external devices, `virtual drive` (`boot from virtual floppy` FLOPPY_0..3, `write 512 bytes at 0000:7c00 to boot sector`, `write '.bin' file to floppy...`, `create new floppy drive`)
  - **aux** (`mnuAUX`): `memory`, `ALU`, `FPU`, `stop on condition`, `symbol table`, `listing`
  - **help** (`mnuHelp`): `documentation and tutorials` (`F1`), `check for an update...`, `about...`

### 5.3 Complete Catalog of 39 VB6 Forms / Auxiliary Dialogs
1. `frmMain`: Main IDE & CodeMax editor
2. `frmEmulation`: 8086 Microprocessor Emulator main window
3. `frmScreen`: `"emulator screen"` (virtual VGA/CGA text/graphics display, `cmdChangeFont`, `SCREEN_HOTKEYS` notice banner)
4. `frmFLAGS`: `"flags"` (`CF`, `ZF`, `SF`, `OF`, `PF`, `AF`, `IF`, `DF`, `TF` checkboxes + `analyse` button)
5. `frmFlagAnalyzer`: `"lexical flag analyser"` (evaluates unsigned/signed branch conditions from current flags)
6. `ALU`: `"ALU - arithmetic & logic unit"` (internal execution step breakdown)
7. `frmFPU`: `"FPU"` (x87 stack & status/control registers)
8. `frmVars`: `"variables"` (`listVars`, `txtElements`, `comboSize`: `byte`/`word`/`dword`)
9. `frmEditVariable`: `" edit variable or buffer"`
10. `frmStack`: `"stack"` (`lstStack`, memory at `SS:SP` bottom-to-top)
11. `frmMemory`: `"Random Access Memory"` (`optList`/`optTable`, `txtMicroEdit`)
12. `frmExtendedViewer`: `"extended value viewer"`
13. `frmOrigCode`: `"original source code"` (`CodeMaxCtl.CodeMax`, context copy/copy all)
14. `frmSymbolTableViewer`: `"symbol table"` (`lstTable`)
15. `frmDat`: `"8086 emulator"` (instruction reference/opcode browser `lst_opNames`)
16. `frmMacro`: `"Form1"` (macro expansion inspector: `lstMacros`, `lstParameters`, `lstVal`)
17. `frmDebugLog`: `"debug log - debug.exe emulation"` (`txtLog`, `comboConcole`, `cmdSaveToFile`, `cmdClear`)
18. `frmStopOnCondition`: `"stop on condition"` (`txtMemoryAddr`, `comboCondition` `=`, `<`, `<=`, etc.)
19. `frmOptions`: `"options"` (editor font, colors, syntax, behavior settings)
20. `frmChooseTemplate`: `"choose code template"` (`COM`/`EXE`/`BIN`/`BOOT`/empty + `chkUseFASM`)
21. `frmSetOutputDir`: `"set output directory"`
22. `frmExportHTML`: `"export to HTML"`
23. `frmEvaluator`: `"calculator - expression evaluator"` (supports `~`, `*`, `/`, `%`, `+`, `-`, `<<`, `>>`, signed/unsigned byte/word)
24. `frmEvaluatorHelper`: `"calculator help"`
25. `frmBaseConvertor`: `"base convertor"`
26. `frmASCII_CHARS`: `"ascii codes"`
27. `frmScreen_ASCII_CHARMAP`: `"256 ascii chars. 8x8 each."` (8x8 bitmap font preview)
28. `frm16Color_DIALOG`: `"select color"`
29. `frmWriteBinToFloppy`: `"write .bin file to virtual floppy drive"`
30. `frmDOS_FILE`: `"DTA settings"` (DOS file handles / Disk Transfer Area inspection)
31. `frmAssemble_ALL_IN_DIR`: `"Assemble All Files in Dir"` (`*.asm`)
32. `frmBatchStatus`: batch compile progress dialog
33. `frmInfo`: `"assembler status"`
34. `frm_mBox`: `"message"`
35. `frmStartUp`: `"launching..."` (splash / quick-start with `code examples`)
36. `frmAbout`: `"about emu8086"`
37. `frmRegister`: `" Registration"`
38. `frmSORRY_2_INTERRUPT`: `" demo version...."`
39. `frmUpdate`: `"check for an update"`
